//! The binary's run (`crates/app/README.md`, "What `lactose-app-client` wires", steps 1 to
//! 8; `crates/platform/README.md`, "A client binary, by thread" and "Shutdown"). The main
//! thread makes the window and pumps its events; a driver thread of the binary's own, never a
//! worker, makes the rest, runs the frames and shuts down in order. The paced mode runs its
//! frames from a root task on a frame-critical worker; the fixed-frame mode of decision 5.1
//! steps them from the driver thread, each joined and its point waited for.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use lactose_app::{
    CookedWorld, HostProbe, JOIN_MARGIN, PresentLane, PresentSide, RenderSide, Rendered,
    SHED_DEPTH, Server, Shown, ShownError, ShownKept, Start, Stopped, TICK_PERIOD, Workers,
    build_shown, show_again, start_executor,
};
use lactose_asset::{Store, pack_set};
use lactose_asset_api::{
    AssetCatalog, AssetResidency, Budgets, ErasedLoader, LoadPriority, Readiness,
};
use lactose_bundle::RegionLayout;
use lactose_core::{Error, ErrorKind, Result, ThreadClass, Tick};
use lactose_ecs::RegionId;
use lactose_input_host::{LatestSample, RawSample};
use lactose_io::{Io, IoConfig};
use lactose_platform::{
    ClientPlatform, MainThread, PixelSize, PresentThread, WindowDesc, WindowReports, event_pump,
    present_thread,
};
use lactose_presentation::{RenderClipLoader, RenderRigs, RenderSkeletonLoader};
use lactose_renderer::{MaterialLoader, MeshLoader, StaticBlockLoader, TextureLoader};
use lactose_rhi_api::{
    Device, DeviceRequest, Extent, HEAP_SLOTS_DEFAULT, Message, MessageSink, SAMPLERS_DEFAULT,
    Swapchain, SwapchainDesc,
};
use lactose_rhi_vulkan::VulkanDevice;
use lactose_sim::{RegionControl, TimeScale};
use lactose_task::{Executor, Lane, LaneCall, Platform, ThreadSpec, WorkerClass};
use lactose_terrain::{HeightTileLoader, Terrain};

use crate::game::{Frames, Play, WALK_SCHEDULE};
use crate::present::ClientPresent;
use crate::reference::walk::Walk;
use crate::reference::{self, Counts};
use crate::render::{ClientRender, LastFrame};
use crate::rigs;
use crate::scene::ClientScene;
use crate::shaders::{CookedShaders, PipelineCache};
use crate::stamps::{self, FrameStamp, Stamp};

/// The log target of the binary's run.
pub const LOG_TARGET: &str = "lactose_app_client";

/// The fixed-frame mode's extent: the window's and the target's.
pub const FIXED_EXTENT: Extent = Extent { width: 512, height: 384 };

/// The fixed-frame mode's extent over the walk. Its reference compares no pixel within a quarter
/// of a pixel of an edge, and a walker's facets are about a pixel wide at the boom's end at
/// this extent, and a quarter of that at [`FIXED_EXTENT`], where next to none is left
/// (`README.md`, "The walk's picture").
pub const WALK_EXTENT: Extent = Extent { width: 2048, height: 1536 };

/// The fixed-frame mode's fraction: from the second step on, a frame's pair is the last two
/// ticks stepped, so any fixed fraction is reproducible.
pub const FIXED_FRACTION: f32 = 0.5;

/// The fixed-frame mode's sample: the camera turned to no side and looking down at 0.5
/// radians, so that the scene's circle is seen from above its plane.
pub const FIXED_SAMPLE: RawSample = RawSample { yaw: 0.0, pitch: -0.5, ..RawSample::IDLE };

/// The bound of each wait for a frame's point in the fixed-frame mode, of the render side's
/// drop (step 4 of "Shutdown"), and of the root's wait after the pump stopped with an error.
const BOUND: Duration = Duration::from_secs(10);

/// How the binary runs its frames.
#[derive(Clone, Debug)]
pub enum Mode {
    /// Paced by the tick's deadlines, until the window is closed or, with `Some`, that many
    /// seconds have passed.
    Paced {
        /// The run's length, or `None` to run until the window is closed.
        seconds: Option<u32>,
        /// The world's time scale from the first frame, or `None` for real time. A frame
        /// starts at each tick's deadline, so the scale sets the frames' rate too:
        /// `frame-pace`'s floor run slows them below half the display's rate.
        scale: Option<TimeScale>,
        /// Whether the window is minimised before the first frame
        /// (`MainThread::set_minimised`).
        minimised: bool,
        /// Where `frame-pace`'s stamps are written once the frames end, or `None` to take
        /// none (`README.md`, "Stamps").
        stamps: Option<PathBuf>,
    },
    /// Decision 5.1's fixed-frame mode: `frames` steps at [`FIXED_EXTENT`], or at
    /// [`WALK_EXTENT`] over the walk, each drawn, then the last frame dumped into `dump` and
    /// held to the CPU reference. Over packs the steps are counted once the region joined, and
    /// every other region loaded with it, is admitted to the scene, so that what the last frame
    /// draws does not hang on how long the store took; the steps before those draw too. Over the
    /// walk they are counted from the join, which waits for the regions
    /// ([`Play::walk_fixed`]).
    Fixed {
        /// How many steps.
        frames: u32,
        /// Where the dump is written.
        dump: PathBuf,
    },
}

/// The graphics backend the binary's device is made on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// `lactose-rhi-metal`, on macOS alone.
    Metal,
    /// `lactose-rhi-vulkan`.
    Vulkan,
}

impl Backend {
    /// The backend a run takes where none is named: Metal on macOS, Vulkan elsewhere.
    pub const DEFAULT: Self = if cfg!(target_os = "macos") { Self::Metal } else { Self::Vulkan };

    /// The extension of the cooked shaders the backend's pipelines are made from: `msl`,
    /// Metal compiling it at run time, or `spirv`.
    #[must_use]
    pub const fn shader_extension(self) -> &'static str {
        match self {
            Self::Metal => "msl",
            Self::Vulkan => "spirv",
        }
    }

    /// The pipeline cache file in the working directory where none is named, one for each
    /// backend: a cache sealed by one backend's device starts the other's empty.
    #[must_use]
    pub const fn default_cache(self) -> &'static str {
        match self {
            Self::Metal => "pipeline-cache-metal.bin",
            Self::Vulkan => "pipeline-cache-vulkan.bin",
        }
    }
}

/// What the binary is given.
#[derive(Clone, Debug)]
pub struct Options {
    /// The backend the device is made on. Metal off macOS is refused `Unsupported` before
    /// the window is made.
    pub backend: Backend,
    /// The cooked shaders' directory, read for the backend's extension
    /// ([`Backend::shader_extension`]).
    pub shaders: PathBuf,
    /// The cooked packs the run streams its world from, or `None` for the sketch.
    pub packs: Option<Packs>,
    /// The pipeline cache file.
    pub cache: PathBuf,
    /// The adapter the device is made on, by a part of its name (`DeviceRequest::adapter`),
    /// or `None` for the loader's first. A name no adapter's contains fails the run with the
    /// backend's `NotFound`; an empty one, a part of every adapter's, with `InvalidData`
    /// before the window is made.
    pub adapter: Option<String>,
    /// How the frames run.
    pub mode: Mode,
    /// The passes each present adds over its image, each loading and storing the whole
    /// image behind a barrier and drawing it again unchanged: GPU work that makes each
    /// present's read later, so that reads are pending as later present calls begin. A test
    /// and measurement knob (`README.md`, "Usage"), zero in the binary as shipped.
    pub extra_present_passes: u32,
    /// How the streaming driver reads host memory: the binary's function over its own
    /// allocator, which a library cannot name. `None` applies no region's share of a tag.
    pub probe: Option<HostProbe>,
}

/// The cooked packs of a run, and where in their world it starts.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Packs {
    /// The pack set's directory, mounted at start.
    pub directory: PathBuf,
    /// The region the player joins. One the packs' layout does not name fails the run with
    /// `NotFound` before the device is made.
    pub region: RegionId,
    /// Whether the run's game is the walk's ([`WALK_GAME`](crate::WALK_GAME)), its characters
    /// posed from the rigs of [`rigs::WALKER`](crate::rigs::WALKER), in place of
    /// [`PACKS_GAME`](crate::PACKS_GAME).
    pub walk: bool,
}

/// What a run did. The four counts of frames that drew are the present side's, in both
/// modes: each such frame is queued, held, shed or dropped.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// The packs mounted.
    pub packs: usize,
    /// The frames run.
    pub frames: u64,
    /// The frames that drew and were queued to be shown.
    pub drew: u64,
    /// Frames that drew and were held behind a present call on a shared queue, so dropped.
    pub held: u64,
    /// Frames that drew and were shed.
    pub shed: u64,
    /// Frames that drew and were dropped, neither queued, held nor shed: behind a present
    /// call in flight on a present queue of its own.
    pub dropped: u64,
    /// Frames that ran their ticks alone, the frame before still on the render side.
    pub busy: u64,
    /// Over the walk in the fixed-frame mode, the tick of the join the frames compared are
    /// counted from, within the crowd's schedule, so from 1 to [`WALK_SCHEDULE`]: which of the
    /// twenty pictures the last frame is, [`WALK_JOIN`](crate::WALK_JOIN)'s own unless the regions
    /// took more steps than that to load.
    pub joined: Option<u32>,
    /// The fixed-frame mode's comparison of the last frame with the reference.
    pub counts: Option<Counts>,
    /// The fixed-frame mode's pixels surely drawn of each instance: over the sketch, in each
    /// of the seven slots' colours; over packs, of each static instance of the regions on the
    /// device ([`Reference::surely`](crate::reference::scene::Reference::surely)).
    pub surely: Option<Vec<usize>>,
    /// The fixed-frame mode's two comparisons over the walk, criterion 5(b).
    pub walk: Option<Walk>,
    /// Messages the device's validators sent, every device's of the run.
    pub messages: usize,
    /// The recoveries the run made after a lost device ([`DeviceMaker::recoveries`]).
    pub recoveries: u32,
}

/// Counts and logs every message a validator sends. Criterion 1 is met only where none is
/// sent.
#[derive(Default)]
struct Messages {
    count: AtomicUsize,
}

impl MessageSink for Messages {
    fn message(&self, message: &Message<'_>) {
        self.count.fetch_add(1, Ordering::Relaxed);
        tracing::warn!(
            target: LOG_TARGET,
            "{:?} {:?} {}: {}",
            message.source,
            message.severity,
            message.id,
            message.text
        );
    }
}

/// Queues the pump's `exit` when dropped, an unwind included. It is not awaited.
struct ExitOnDrop(Lane<MainThread>);

impl Drop for ExitOnDrop {
    fn drop(&mut self) {
        exit(&self.0);
    }
}

/// Queues the pump's `exit`, step 1 of "Shutdown", as the frames end: from here on the pump
/// warns of a stall in the steps after it. It is not awaited; a second call does nothing.
fn exit(main: &Lane<MainThread>) {
    drop(main.run(MainThread::exit));
}

/// Drops `value` on a thread of its own, made through `platform`, and waits within `bound`
/// for the drop to end: step 4 of "Shutdown", since the drop may block and no worker may.
/// Returns whether it ended. Past the bound the thread is left with `value`, which is never
/// freed. If the platform makes no thread, `value` is dropped on the calling thread, where
/// the drop may block.
fn drop_within<T: Send + 'static>(platform: &dyn Platform, value: T, bound: Duration) -> bool {
    let (dropped, ended) = mpsc::channel();
    let spec = ThreadSpec {
        name: "render-drop".to_owned(),
        class: ThreadClass::Background,
        index_in_class: 0,
    };
    let body = Box::new(move || {
        drop(value);
        let _ = dropped.send(());
    });
    // A platform that makes no thread drops the body, and `value` with it, before it
    // returns: the sender is gone, and the wait below ends at once.
    drop(platform.spawn_thread(spec, body));
    !matches!(ended.recv_timeout(bound), Err(mpsc::RecvTimeoutError::Timeout))
}

/// The extent a fixed-frame run of `options` draws at.
fn fixed_extent(options: &Options) -> Extent {
    let walk = options.packs.as_ref().is_some_and(|packs| packs.walk);
    if walk { WALK_EXTENT } else { FIXED_EXTENT }
}

/// The window's size as it is made: the fixed-frame mode's extent, or 1280 by 720.
fn window_size(options: &Options) -> PixelSize {
    match options.mode {
        Mode::Fixed { .. } => {
            let Extent { width, height } = fixed_extent(options);
            PixelSize { width, height }
        }
        Mode::Paced { .. } => PixelSize { width: 1280, height: 720 },
    }
}

fn extent_of(size: PixelSize) -> Option<Extent> {
    (size.width > 0 && size.height > 0).then_some(Extent { width: size.width, height: size.height })
}

/// Refuses what no run of `options` could mean: an empty adapter's name, which is a part of
/// every adapter's and so would choose the loader's first; and Metal off macOS.
fn checked(options: &Options) -> Result<()> {
    if options.adapter.as_deref() == Some("") {
        return Err(Error::new(ErrorKind::InvalidData, "`Options::adapter` names no adapter"));
    }
    if options.backend == Backend::Metal && !cfg!(target_os = "macos") {
        return Err(Error::new(ErrorKind::Unsupported, "the Metal backend runs on macOS alone"));
    }
    Ok(())
}

/// The device of `backend` that `request` asks for, made in the main-lane call that lends
/// the window's handles.
fn make_device(backend: Backend, request: DeviceRequest) -> Result<Arc<dyn Device>> {
    match backend {
        #[cfg(target_os = "macos")]
        Backend::Metal => Ok(Arc::new(lactose_rhi_metal::MetalDevice::new(request)?)),
        // `checked` refused it before the window was made.
        #[cfg(not(target_os = "macos"))]
        Backend::Metal => {
            drop(request);
            Err(Error::new(ErrorKind::Unsupported, "the Metal backend runs on macOS alone"))
        }
        Backend::Vulkan => Ok(Arc::new(VulkanDevice::new(request)?)),
    }
}

/// Runs the binary on the main thread, which `main` calls it on: winit needs the main thread
/// for the window and its events (decision 5.1).
///
/// # Errors
///
/// The window's, the device's, the frame's and the comparison's; `Cancelled` where the
/// driver thread did not end within its bound after the pump stopped with an error;
/// `InvalidData` for an empty [`Options::adapter`]; `Unsupported` for [`Backend::Metal`] off
/// macOS; and [`CookedShaders::read`]'s: the last three before the window is made.
pub fn run(options: Options) -> Result<Outcome> {
    checked(&options)?;
    let shaders = CookedShaders::read(&options.shaders, options.backend, options.packs.is_some())?;
    crate::present::set_extra_passes(options.extra_present_passes);
    let size = window_size(&options);
    let (main, pump) = event_pump(WindowDesc { title: "LACTOSE".to_owned(), size })?;
    let platform: Arc<dyn Platform> = Arc::new(ClientPlatform::new());
    let executor =
        start_executor(Workers { platform: Some(Arc::clone(&platform)), ..Workers::default() })?;
    let (sender, receiver) = mpsc::channel();
    let driver = {
        let executor = executor.clone();
        let main = main.clone();
        std::thread::Builder::new()
            .name("driver".to_owned())
            .spawn(move || {
                let outcome = drive(&executor, main, &platform, &options, &shaders);
                let _ = sender.send(outcome);
            })
            .map_err(|error| Error::new(ErrorKind::Io, format!("the driver thread: {error}")))?
    };
    drop(main);
    let pumped = pump.run();
    // After an error from `run` the steps' main-lane calls resolve as cancelled, and the
    // driver ends within its own bounds, a frame's wait and step 4's each `BOUND`, a step's
    // and `Shown::stop`'s each the present side's: past this one `main` returns without it.
    let outcome = match receiver.recv_timeout(3 * BOUND) {
        Ok(outcome) => {
            let _ = driver.join();
            outcome
        }
        Err(_) => Err(Error::new(ErrorKind::Cancelled, "the driver thread outlived its bound")),
    };
    executor.shutdown();
    both(pumped, outcome)
}

/// `second`, or the error of `first`; where each is an error, one that says both, of `first`'s
/// kind, so that neither the shutdown nor the comparison hides what the other found.
fn both<T>(first: Result<()>, second: Result<T>) -> Result<T> {
    match (first, second) {
        (Ok(()), second) => second,
        (Err(first), Ok(_)) => Err(first),
        (Err(first), Err(second)) => {
            Err(Error::new(first.kind(), format!("{}; and then {second}", first.message())))
        }
    }
}

/// What a run of frames leaves for the shutdown: the render side and the world if it
/// survived, and the error that ended it.
struct Ended {
    server: Option<Server>,
    render: Option<Box<dyn RenderSide>>,
    error: Option<Error>,
}

/// What a failed frame leaves: a `ShownError` does not convert into a plain error, so it is
/// matched on what it kept and the render side is never dropped on a worker.
async fn ended(failure: ShownError) -> Result<Ended> {
    let ShownError { error, kept } = failure;
    match kept {
        ShownKept::Shown(kept) => {
            let Stopped { server, render } = kept.stop().await?;
            Ok(Ended { server: Some(server), render: Some(render), error: Some(error) })
        }
        ShownKept::Render(render) => {
            Ok(Ended { server: None, render: Some(render), error: Some(error) })
        }
        ShownKept::Nothing => Err(error),
    }
}

/// The shown world over a device, and what its shutdown needs (`crates/app/README.md`, "What
/// `lactose-app-client` wires", steps 4 to 6).
pub struct Wired {
    /// The shown world, the render side and the present lane installed.
    pub shown: Shown,
    /// The present thread, which the shutdown stops after `Shown::stop`.
    pub present: PresentThread<Box<dyn PresentSide>>,
    /// The game's input, tick by tick.
    pub frames: Frames,
    /// What the frame's latch reads, which the binary publishes.
    pub input: Arc<LatestSample>,
    /// A barrier behind the present calls, which the shutdown does not need.
    pub barrier: PresentBarrier,
}

/// The present lane, held to await what has been queued on it and nothing else.
pub struct PresentBarrier(Lane<Box<dyn PresentSide>>);

impl PresentBarrier {
    /// A no-op queued on the present lane, which runs once every call queued there before it
    /// has run and been replied to: what a test awaits before it names a step. It resolves
    /// `Cancelled` once the present thread has stopped.
    pub fn passed(&self) -> LaneCall<()> {
        self.0.run(|_| ())
    }
}

/// Wires `play` onto `device`: the render side, with `scene` if any, the present side over
/// `swapchain` on a present thread `platform` makes, and `build_shown` with a fresh start.
/// With `readback`, each frame at that extent is also copied for
/// [`ClientRender::last_frame`]. Called off the workers: a failure stops the present
/// thread, which blocks.
///
/// # Errors
///
/// The render side's, the present side's, the present thread's and `build_shown`'s.
#[expect(clippy::too_many_arguments, reason = "the run's parts, each made by its caller")]
pub fn wire(
    executor: &Executor,
    platform: &dyn Platform,
    device: &Arc<dyn Device>,
    swapchain: Box<dyn Swapchain>,
    shaders: &CookedShaders,
    scene: Option<&ClientScene<'_>>,
    play: Play,
    readback: Option<Extent>,
) -> Result<Wired> {
    let input = Arc::new(LatestSample::new());
    let Sides { render, lane, thread, barrier } =
        sides(platform, device, swapchain, shaders, scene, &input, readback)?;
    let Play { game, world, cooked, frames } = play;
    match build_shown(executor, game, world, Start::Fresh, cooked, render, lane) {
        Ok(shown) => Ok(Wired { shown, present: thread, frames, input, barrier }),
        Err(error) => {
            // The lane's calls are gone with the failed build, and the present side's
            // `close` was never called: its state comes back and drops here.
            drop(executor.block_on(thread.stop()));
            Err(error)
        }
    }
}

/// The render side and the present side on a device, the present side on its present
/// thread: steps 4 and 5 of "What `lactose-app-client` wires", which [`wire`] and [`recover`]
/// share.
struct Sides {
    render: Box<dyn RenderSide>,
    lane: PresentLane,
    thread: PresentThread<Box<dyn PresentSide>>,
    barrier: PresentBarrier,
}

/// [`Sides`] on `device`, the present side over `swapchain` on a present thread `platform`
/// makes, and the render side's latch reading `input`.
fn sides(
    platform: &dyn Platform,
    device: &Arc<dyn Device>,
    swapchain: Box<dyn Swapchain>,
    shaders: &CookedShaders,
    scene: Option<&ClientScene<'_>>,
    input: &Arc<LatestSample>,
    readback: Option<Extent>,
) -> Result<Sides> {
    let render = match scene {
        Some(scene) => {
            ClientRender::with_scene(device, shaders, scene, Arc::clone(input), readback)?
        }
        None => ClientRender::new(device, shaders, Arc::clone(input), readback)?,
    };
    let present = ClientPresent::new(Arc::clone(device), swapchain, shaders)?;
    let (lane, thread) = present_thread(platform, Box::new(present) as Box<dyn PresentSide>)?;
    let barrier = PresentBarrier(lane.clone());
    Ok(Sides { render: Box::new(render), lane, thread, barrier })
}

/// The most recoveries a run makes after a lost device: a count for the run, with no clock
/// (D183). A device lost again after the last ends the run with that loss's error.
pub const RECOVERIES: u32 = 3;

/// A device and its swapchain, as a [`DeviceMaker`]'s closure makes them.
type Made = (Arc<dyn Device>, Box<dyn Swapchain>);

/// What makes a device and its swapchain, given the lost device's last reference or `None`.
type Make<'a> = dyn FnMut(Option<Arc<dyn Device>>) -> Result<Made> + 'a;

/// The run's device maker: one closure, called for the first device and at each recovery,
/// and the count of recoveries it has served (`README.md`, "Recovery"). A closure and no
/// trait, while the one caller that makes a device names its backend (D158, D183).
pub struct DeviceMaker<'a> {
    make: Box<Make<'a>>,
    recoveries: u32,
}

impl<'a> DeviceMaker<'a> {
    /// A maker over `make`. Given `Some`, `make` drops that reference, the lost device's
    /// last, before it makes the next device; where it fails it returns holding no device.
    pub fn new(make: impl FnMut(Option<Arc<dyn Device>>) -> Result<Made> + 'a) -> Self {
        Self { make: Box::new(make), recoveries: 0 }
    }

    /// The run's first device and its swapchain: the closure called with `None`.
    ///
    /// # Errors
    ///
    /// The closure's.
    pub fn first(&mut self) -> Result<Made> {
        (self.make)(None)
    }

    /// The recoveries [`recover`] has made through this maker.
    #[must_use]
    pub fn recoveries(&self) -> u32 {
        self.recoveries
    }
}

/// What a paced frame that lost its device leaves for [`recover`]: the loss, the shown
/// world unstopped, and the rest of the [`Wired`] it ran over, with the device.
pub struct Lost {
    /// The frame's error, of `ErrorKind::DeviceLost`.
    pub error: Error,
    /// The shown world `ShownKept::Shown` kept, not stopped.
    pub shown: Box<Shown>,
    /// The present thread the world's present lane runs on.
    pub present: PresentThread<Box<dyn PresentSide>>,
    /// The game's input, tick by tick, which the recovered run goes on with.
    pub frames: Frames,
    /// What the frame's latch reads, which the new render side reads.
    pub input: Arc<LatestSample>,
    /// The lost device: by the maker's call, its last reference.
    pub device: Arc<dyn Device>,
}

/// A recovery that did not happen, and what the shutdown still owes for it
/// (`crates/platform/README.md`, "Shutdown"). [`recover`] leaves no thread it was given
/// running, but where `stuck` says so.
pub struct Unrecovered {
    /// What ended the recovery: the loss's error where the bound or the render side's drop
    /// did, else the error of the call that failed.
    pub error: Error,
    /// The world, for `Server::shutdown`: `None` where `Shown::stop` or `show_again` failed,
    /// which dropped it.
    pub server: Option<Server>,
    /// A device whose last reference this is, for a main-lane drop: the lost device where
    /// the maker was not called, the new one where a later step failed, and none where the
    /// maker failed.
    pub device: Option<Arc<dyn Device>>,
    /// Whether the render side's drop outlived its bound: its thread holds the device and
    /// the window, and the caller ends the process.
    pub stuck: bool,
}

/// Recovers a run whose paced frame lost its device, in `README.md`'s order ("Recovery"):
/// `lost.shown` stopped, which takes the world's outputs out; `lost.present` stopped and
/// the present side it hands back dropped; the render side dropped on a thread `platform`
/// makes, within the shutdown's bound; then, below [`RECOVERIES`], `devices`' closure given
/// the lost device's last reference; the render side, with `scene` if any, and the present
/// side made on the new device, with the kept `LatestSample`, on a new present thread; and
/// `show_again` over the kept `Server`. Called off the workers; queues no `exit`. Resolves
/// with the [`Wired`] over the new device, which holds the kept `Frames`, and the device,
/// whose pipeline cache the caller writes. `scene` and `readback` are those [`wire`] was
/// given. Each recovery is counted, and logged at `warn` on [`LOG_TARGET`] with its error,
/// the world's tick and its time.
///
/// # Errors
///
/// [`Unrecovered`], with what the shutdown still owes.
#[expect(
    clippy::result_large_err,
    reason = "`Unrecovered` holds the world by value, as block C2 gives it, once a recovery"
)]
pub fn recover(
    executor: &Executor,
    platform: &dyn Platform,
    lost: Lost,
    devices: &mut DeviceMaker<'_>,
    shaders: &CookedShaders,
    scene: Option<&ClientScene<'_>>,
    readback: Option<Extent>,
) -> core::result::Result<(Wired, Arc<dyn Device>), Unrecovered> {
    let started = Instant::now();
    let Lost { error, shown, present, frames, input, device } = lost;
    let tick = shown.server().tick();
    let unrecovered = |error, server, device, stuck| Unrecovered { error, server, device, stuck };
    // Steps 2 and 3 of "Shutdown": the present thread is stopped on every path.
    let stopped = executor.block_on(shown.stop());
    drop(executor.block_on(present.stop()));
    let Stopped { server, render } = match stopped {
        Ok(stopped) => stopped,
        Err(failed) => return Err(unrecovered(failed, None, Some(device), false)),
    };
    // Step 4: on a lost device every wait of the drop ends at once.
    if !drop_within(platform, render, BOUND) {
        return Err(unrecovered(error, Some(server), Some(device), true));
    }
    if devices.recoveries >= RECOVERIES {
        return Err(unrecovered(error, Some(server), Some(device), false));
    }
    // Step 5: the lost device's last reference goes to the closure, which drops it first.
    let (made, swapchain) = match (devices.make)(Some(device)) {
        Ok(made) => made,
        Err(failed) => return Err(unrecovered(failed, Some(server), None, false)),
    };
    let Sides { render, lane, thread, barrier } =
        match sides(platform, &made, swapchain, shaders, scene, &input, readback) {
            Ok(sides) => sides,
            Err(failed) => return Err(unrecovered(failed, Some(server), Some(made), false)),
        };
    let shown = match show_again(server, render, lane) {
        Ok(shown) => shown,
        Err(failed) => {
            // As `wire`'s failed build: the present side comes back and drops here.
            drop(executor.block_on(thread.stop()));
            return Err(unrecovered(failed, None, Some(made), false));
        }
    };
    devices.recoveries += 1;
    tracing::warn!(
        target: LOG_TARGET,
        %error,
        tick = tick.0,
        took = ?started.elapsed(),
        recovery = devices.recoveries,
        "the device was lost and made again"
    );
    Ok((Wired { shown, present: thread, frames, input, barrier }, made))
}

/// The loaders of a client's store: [`lactose_app::simulation_loaders`], then the
/// renderer's mesh, material, texture and static block loaders and the terrain's height
/// tile loader, so that a region's set loads whole for the simulation and for the scene; and
/// the presentation's two, of the assets [`rigs`](crate::rigs) asks for.
#[must_use]
pub fn client_loaders() -> Vec<ErasedLoader> {
    let mut loaders = lactose_app::simulation_loaders();
    loaders.extend([
        ErasedLoader::new(MeshLoader),
        ErasedLoader::new(MaterialLoader),
        ErasedLoader::new(TextureLoader),
        ErasedLoader::new(StaticBlockLoader),
        ErasedLoader::new(HeightTileLoader),
        ErasedLoader::new(RenderSkeletonLoader),
        ErasedLoader::new(RenderClipLoader),
    ]);
    loaders
}

/// The packs of `directory`, in the order they are mounted. An error names the directory.
fn listed(executor: &Executor, io: &Io, directory: &Path) -> Result<Vec<PathBuf>> {
    executor.block_on(pack_set(io, directory)).map_err(|error| {
        Error::new(error.kind(), format!("the packs of {}: {error}", directory.display()))
    })
}

/// The store of a run, `budgets` set before it is asked for anything, with every pack of
/// `directory` mounted, and how many there are.
fn mounted(
    executor: &Executor,
    io: &Io,
    directory: &Path,
    budgets: Budgets,
) -> Result<(Arc<Store>, usize)> {
    let store = Store::new(executor.clone(), io.clone(), client_loaders())?;
    store.set_budgets(budgets);
    let packs = listed(executor, io, directory)?;
    let count = packs.len();
    for pack in packs {
        executor.block_on(store.mount(pack))?;
    }
    Ok((Arc::new(store), count))
}

/// `play` under the budgets of a binary (`WorldConfig::budgeted`), its world held to those of
/// the store it streams from, [`Budgets::STREAMED`]: a `Lockstep` world is refused
/// `InvalidData`, as `Headless::start` refuses one.
fn budgeted(mut play: Play, probe: Option<HostProbe>) -> Result<Play> {
    play.world = play.world.budgeted(probe);
    play.world.stream.check_store(Budgets::STREAMED)?;
    Ok(play)
}

/// The cooked world of the packs mounted in `store`: the store and the layout they publish,
/// waited for on the calling thread, off the workers.
fn cooked_world(executor: &Executor, store: Arc<Store>) -> Result<CookedWorld> {
    store.request_newest(RegionLayout::ID, LoadPriority(u8::MAX));
    executor.block_on(store.settled());
    let layout = match store.newest(RegionLayout::ID) {
        Readiness::Ready(handle) => handle.downcast::<RegionLayout>(),
        Readiness::Failed(failure) => Err(failure),
        Readiness::Pending => {
            return Err(Error::new(ErrorKind::NotFound, "no pack publishes the region layout"));
        }
    }
    .map_err(|failure| {
        Error::new(failure.kind, format!("the region layout cannot be loaded: {failure:?}"))
    })?;
    Ok(CookedWorld { store: store as Arc<dyn AssetResidency>, layout })
}

/// What a run is fed from ([`fed`]).
struct Fed {
    play: Play,
    /// The rigs of the walk's characters, which no other run has.
    rigs: Option<RenderRigs>,
    /// The packs mounted.
    packs: usize,
}

/// The world of a run and what feeds it: over the cooked pack set (D136), every pack mounted
/// before the store is asked for anything, the store and the world under the binary's budgets
/// and the options' probe; or the sketch, which has no store and none of them.
fn fed(executor: &Executor, io: &Io, options: &Options) -> Result<Fed> {
    let Some(packs) = &options.packs else {
        return Ok(Fed { play: Play::sketch()?, rigs: None, packs: 0 });
    };
    let (store, count) = mounted(executor, io, &packs.directory, Budgets::STREAMED)?;
    let (play, rigs) = if packs.walk {
        let rigs = rigs::load(executor, &store, &[rigs::WALKER])?;
        let fixed = matches!(options.mode, Mode::Fixed { .. });
        let play = if fixed { Play::walk_fixed } else { Play::walk };
        (play(cooked_world(executor, store)?, packs.region)?, Some(rigs))
    } else {
        (Play::over_packs(cooked_world(executor, store)?, packs.region)?, None)
    };
    Ok(Fed { play: budgeted(play, options.probe)?, rigs, packs: count })
}

/// The driver thread: everything but the pump, in `main`'s order, then the shutdown's.
fn drive(
    executor: &Executor,
    main: Lane<MainThread>,
    platform: &Arc<dyn Platform>,
    options: &Options,
    shaders: &CookedShaders,
) -> Result<Outcome> {
    let exit_on_drop = ExitOnDrop(main.clone());
    let mut outcome = Outcome::default();
    let io = Io::start(&**platform, IoConfig::for_platform(&**platform))?;
    let ran = fed(executor, &io, options).and_then(|Fed { play, rigs, packs }| {
        let messages = Arc::new(Messages::default());
        let cache = PipelineCache::at(&options.cache);
        // A window reported empty at its making is swapchained at the size it was asked
        // for, and the first frame's extent resizes it.
        let asked = window_size(options);
        let fallback = Extent { width: asked.width, height: asked.height };
        let backend = options.backend;
        let first_reports = Cell::new(None);
        // The run's devices, each made with its swapchain in one main-lane call: the window
        // lends its handles on the main thread alone, and there the lost device's last
        // reference is dropped, its surface with it, before the next is made on the same
        // window ("Shutdown", step 5). The request is built anew each time: the lost
        // device's cache is not read, and every device sends to the run's one sink.
        let mut devices = DeviceMaker::new(|lost: Option<Arc<dyn Device>>| {
            let request = DeviceRequest {
                adapter: options.adapter.clone(),
                surface: None,
                // The capacities the cooked shaders' heap arrays are compiled for
                // (`lactose.heap`).
                heap_slots: HEAP_SLOTS_DEFAULT,
                samplers: SAMPLERS_DEFAULT,
                pipeline_cache: cache.load(),
                messages: Arc::clone(&messages) as Arc<dyn MessageSink>,
            };
            let first = lost.is_none();
            let (device, swapchain, reports) =
                executor.block_on(main.run(move |main: &mut MainThread| {
                    drop(lost);
                    let window = main.window();
                    let reports = window.reports();
                    let extent = extent_of(window.size()).unwrap_or(fallback);
                    let request = DeviceRequest { surface: Some(window), ..request };
                    let device = make_device(backend, request)?;
                    // A device whose swapchain failed is dropped here, on the main thread
                    // where its surface was made, and the call returns holding nothing.
                    let swapchain = device.create_swapchain(&SwapchainDesc { extent })?;
                    Ok::<_, Error>((device, swapchain, reports))
                }))??;
            if first {
                first_reports.set(Some(reports));
            }
            // Which driver ran, and whether the roles share a queue: what a run's record
            // needs.
            tracing::info!(target: LOG_TARGET, "{:?}", device.info());
            tracing::info!(target: LOG_TARGET, "{:?}", device.capabilities().queues);
            Ok((device, swapchain))
        });
        let (device, swapchain) = devices.first()?;
        let reports = first_reports.take().expect("the first call keeps the window's reports");
        let mut device = Some(device);
        let ran = run_on(
            executor,
            &main,
            &mut device,
            &mut devices,
            swapchain,
            shaders,
            play,
            rigs.as_ref(),
            &cache,
            reports,
            options,
        );
        let recoveries = devices.recoveries();
        drop(devices);
        // Step 1, which `run_on` queued already on every path that ran frames, and step 5 of
        // "Shutdown": the last device, in a main-lane call, where its surface is dropped.
        exit(&main);
        let dropped = executor.block_on(main.run(move |_: &mut MainThread| drop(device)));
        let (counted, last) = ran?;
        outcome = Outcome {
            packs,
            messages: messages.count.load(Ordering::Relaxed),
            recoveries,
            ..counted
        };
        // With the device and the window let go: the walk's reference can take more than the
        // second after which the pump warns that the window is held.
        both(dropped, last.map_or(Ok(()), |last| compare_last(&last, options, &mut outcome)))
    });
    io.shutdown();
    drop(exit_on_drop);
    ran.map(|()| outcome)
}

/// Steps 4 to 7 of "What `lactose-app-client` wires" on the device in `device`, then steps 1
/// to 4 of "Shutdown": every device clone but the one left in `device` is gone when it
/// returns. A paced frame that loses its device and keeps its world is recovered through
/// `devices`, at most [`RECOVERIES`] times, and `device` then holds the device made, or the
/// one `Unrecovered` hands back. A render side whose drop outlives step 4's bound ends the
/// process instead, in either mode and in a recovery. The fixed-frame mode's last frame is read
/// before that drop and returned with the outcome, not yet compared.
#[expect(clippy::too_many_arguments, reason = "the run's parts, each made by `drive`")]
fn run_on(
    executor: &Executor,
    main: &Lane<MainThread>,
    device: &mut Option<Arc<dyn Device>>,
    devices: &mut DeviceMaker<'_>,
    swapchain: Box<dyn Swapchain>,
    shaders: &CookedShaders,
    play: Play,
    rigs: Option<&RenderRigs>,
    cache: &PipelineCache,
    reports: WindowReports,
    options: &Options,
) -> Result<(Outcome, Option<LastFrame>)> {
    let mut outcome = Outcome::default();
    let extent = fixed_extent(options);
    let readback = matches!(options.mode, Mode::Fixed { .. }).then_some(extent);
    let scene = options.packs.as_ref().map(|_| ClientScene { rigs, ..ClientScene::PACKS });
    let scene = scene.as_ref();
    let made = Arc::clone(device.as_ref().expect("`drive` made the device"));
    let joined = options.packs.as_ref().map(|packs| packs.region);
    let mut awaited: BTreeSet<RegionId> = joined.into_iter().collect();
    if let RegionControl::Anchored { pinned, .. } = &play.world.regions {
        awaited.extend(pinned);
    }
    let Wired { shown, present, frames, input, .. } =
        wire(executor, &**executor.platform(), &made, swapchain, shaders, scene, play, readback)?;
    store_cache(&*made, cache);
    let mut present = Some(present);
    let mut written = Ok(());
    let ran = match &options.mode {
        Mode::Fixed { frames: steps, .. } => {
            let made = &*made;
            let (joined, steps) = (joined.map(|joined| (joined, &awaited)), (*steps, extent));
            fixed_frames(executor, main, made, shown, &input, frames, joined, steps, &mut outcome)
        }
        Mode::Paced { seconds, scale, minimised, stamps: path } => {
            let mut shown = shown;
            if let Some(scale) = *scale {
                shown.server_mut().set_time_scale(scale);
            }
            if *minimised {
                // The answer is the window's reports' to give: a minimised window's frames
                // are hidden ones.
                executor.block_on(main.run(|main: &mut MainThread| main.set_minimised(true)))?;
            }
            let epoch = path.as_ref().map(|_| {
                let epoch = stamps::start();
                let info = |name, value: String| stamps::stamp(Stamp::Info(name, value));
                info("frame_worker_count", executor.frame_worker_count().to_string());
                info("run_job_width", executor.run_job_width().to_string());
                info("queues", format!("{:?}", made.capabilities().queues));
                info("scale", scale.map_or(1000, |scale| scale.thousandths).to_string());
                info("tick_period_ns", TICK_PERIOD.as_nanos().to_string());
                info("join_margin_ns", JOIN_MARGIN.as_nanos().to_string());
                info("shed_depth", SHED_DEPTH.to_string());
                let recorders = stamps::recorders();
                info("recorders", if recorders { "installed" } else { "absent" }.to_owned());
                if !recorders {
                    tracing::warn!(
                        target: LOG_TARGET,
                        "the stamps carry no recorder: `install_log` was not the process's \
                         first subscriber, or was not asked for the recorders' layer"
                    );
                }
                epoch
            });
            drop(made);
            let until =
                seconds.map(|seconds| Instant::now() + Duration::from_secs(u64::from(seconds)));
            let (mut frames, mut input) = (frames, input);
            // A root for each device: a recovery ends a root and spawns the next over the
            // world it kept ("Recovery").
            let ran = loop {
                let root = paced(
                    executor.clone(),
                    main.clone(),
                    shown,
                    reports.clone(),
                    frames,
                    until,
                    core::mem::take(&mut outcome),
                );
                let joined = executor.block_on(executor.spawn(WorkerClass::FrameCritical, root));
                let (paced, counted) = match joined.and_then(|result| result) {
                    Ok(paced) => paced,
                    Err(error) => break Err(error),
                };
                outcome = counted;
                let (error, lost, kept) = match paced {
                    Paced::Ended(ended) => break Ok(*ended),
                    Paced::Lost { error, shown, frames } => (error, shown, frames),
                };
                let lost = Lost {
                    error,
                    shown: lost,
                    present: present.take().expect("a root runs over a present thread"),
                    frames: kept,
                    input: Arc::clone(&input),
                    device: device.take().expect("a root runs over a device"),
                };
                let platform = &**executor.platform();
                match recover(executor, platform, lost, devices, shaders, scene, readback) {
                    Ok((wired, made)) => {
                        store_cache(&*made, cache);
                        *device = Some(made);
                        present = Some(wired.present);
                        (shown, frames, input) = (wired.shown, wired.frames, wired.input);
                    }
                    Err(Unrecovered { error, server, device: kept, stuck }) => {
                        if stuck {
                            unanswered(Some(&error));
                        }
                        *device = kept;
                        break Ok(Ended { server, render: None, error: Some(error) });
                    }
                }
            };
            // Written once the frames have ended and before the shutdown's steps, which
            // take no stamps; an error here is the run's once those steps are done.
            if let (Some(path), Some(epoch)) = (path, epoch) {
                written = stamps::finish(path, epoch);
            }
            ran
        }
    };
    // "Shutdown": step 1, `exit`, was queued as the frames ended, and step 2 was
    // `Shown::stop`, whose last present-thread call was `PresentSide::close`. Step 3: the
    // present thread, which a recovery that failed has stopped already. A root that failed
    // to join queues `exit` here.
    exit(main);
    if let Some(present) = present {
        drop(executor.block_on(present.stop()));
    }
    let Ended { server, render, error } = ran?;
    let last = match (&options.mode, &render) {
        (Mode::Fixed { .. }, Some(render)) if error.is_none() => read_last(&**render).map(Some),
        _ => Ok(None),
    };
    if let (Some(_), Some(render)) = (&options.packs, &render) {
        log_scene(&**render);
    }
    // Step 4: the render side's drop, which waits for its last points (the graph's drop
    // waits for its timeline with no bound), on a thread of its own within `BOUND`.
    if let Some(render) = render
        && !drop_within(&**executor.platform(), render, BOUND)
    {
        // The process ends here, so what its last frame came to is said first.
        let compared = last.and_then(|last| {
            last.map_or(Ok(()), |last| compare_last(&last, options, &mut outcome))
        });
        unanswered(error.as_ref().or(compared.as_ref().err()));
    }
    if let Some(server) = server {
        server.shutdown();
    }
    if let Some(error) = error {
        return Err(error);
    }
    written?;
    last.map(|last| (outcome, last))
}

/// Logs what the renderer and the terrain of a run over packs did and hold as the frames end:
/// the last device's, where a recovery made another.
fn log_scene(render: &dyn RenderSide) {
    let render: &dyn std::any::Any = render;
    let Some(render) = render.downcast_ref::<ClientRender>() else { return };
    let renderer = render.renderer();
    let info = |what: &dyn std::fmt::Debug| tracing::info!(target: LOG_TARGET, "{what:?}");
    info(&renderer.scene_stats());
    info(&renderer.memory());
    if let Some(lights) = render.light_stats() {
        info(&lights);
    }
    if let Some(characters) = render.character_stats() {
        info(&characters);
    }
    if let Some(terrain) = renderer.feature::<Terrain>() {
        info(&terrain.stats());
        info(&terrain.memory());
    }
}

/// Writes `device`'s pipeline cache once the renderer's pipelines are made, where the file does
/// not hold its bytes already: where the driver gives back the bytes it was given, a device that
/// found every pipeline there leaves it as it is. A cache that cannot be written costs the next
/// run its pipelines' time and nothing else. How the device's pipelines started is logged.
fn store_cache(device: &dyn Device, cache: &PipelineCache) {
    tracing::info!(target: LOG_TARGET, "{:?}", device.pipeline_stats());
    if let Err(error) = device.pipeline_cache().and_then(|bytes| cache.store(&bytes)) {
        tracing::warn!(target: LOG_TARGET, "the pipeline cache was not written: {error}");
    }
}

/// Ends the process where the render side's drop did not end within `BOUND`, after `error`
/// if any: what the drop holds keeps the window, so the pump never returns
/// (`crates/platform/README.md`, "Shutdown"). In either mode and in a recovery the process
/// ends here, its teardown not run, rather than wait under the pump's warning to be killed.
fn unanswered(error: Option<&Error>) -> ! {
    let error = error.map_or_else(String::new, |error| format!(" after {error}"));
    tracing::error!(
        target: LOG_TARGET,
        "the render side's drop did not end within {BOUND:?}{error}: the device is not answering"
    );
    eprintln!("lactose-app-client: the device did not answer within {BOUND:?}{error}");
    std::process::exit(1);
}

/// What a run of frames leaves where it ends early with `error` and the world is still
/// whole: `Shown::stop`'s.
fn stop_with(executor: &Executor, shown: Shown, error: Error) -> Result<Ended> {
    let Stopped { server, render } = executor.block_on(shown.stop())?;
    Ok(Ended { server: Some(server), render: Some(render), error: Some(error) })
}

/// The fixed-frame mode's `steps` steps at `extent`: one step and its frame at a time, each
/// joined and its point waited for, so that a region is free at every step and every tick's
/// frame is drawn. A step that did not draw fails the mode, as does a frame whose point is not
/// reached within `BOUND`; on every path `exit` is queued as the frames end and the world stopped.
///
/// With `joined`, a run over packs, the steps are counted once that region and every one of the
/// set beside it is loaded, the scene has admitted every region that is, and `frames` has given
/// the join: a store answers when its reads end, and a frame before that has less to draw.
/// `BOUND` holds the wait for the regions too.
#[expect(clippy::too_many_arguments, reason = "the run's parts, each made by `run_on`")]
fn fixed_frames(
    executor: &Executor,
    main: &Lane<MainThread>,
    device: &dyn Device,
    mut shown: Shown,
    input: &LatestSample,
    mut frames: Frames,
    joined: Option<(RegionId, &BTreeSet<RegionId>)>,
    (steps, extent): (u32, Extent),
    outcome: &mut Outcome,
) -> Result<Ended> {
    let start = Instant::now();
    let mut waiting = joined;
    let mut left = steps;
    for step in 0.. {
        if let Some((region, awaited)) = waiting {
            let stream = shown.server().stream();
            let loaded = awaited.iter().all(|&region| shown.server().baseline(region).is_some());
            if loaded && stream.admitted >= stream.entered {
                waiting = None;
            } else if start.elapsed() > BOUND {
                exit(main);
                let Stopped { server, render } = executor.block_on(shown.stop())?;
                let loaded: Vec<_> = server.simulation().world().regions().collect();
                let missing = off_the_scene(region, &loaded, awaited, &on_the_scene(&*render));
                let error = Error::new(
                    ErrorKind::Cancelled,
                    format!(
                        "not on the scene within {BOUND:?}, the log holding the cause: {missing}; \
                         {stream:?}"
                    ),
                );
                return Ok(Ended {
                    server: Some(server),
                    render: Some(render),
                    error: Some(error),
                });
            }
        }
        let tick = shown.server().tick();
        if waiting.is_none() && frames.settled(tick) {
            if left == 0 {
                break;
            }
            left -= 1;
            outcome.joined = frames.joined_at().map(within_the_schedule);
        }
        input.publish(FIXED_SAMPLE);
        let time =
            lactose_app::FrameTime { now: start + TICK_PERIOD * step, fraction: FIXED_FRACTION };
        let stepped =
            executor.block_on(shown.step(executor, frames.next(tick), time, Some(extent)));
        let (next, _output, rendered) = match stepped {
            Ok(stepped) => stepped,
            Err(failure) => {
                exit(main);
                return executor.block_on(ended(failure));
            }
        };
        shown = next;
        outcome.frames += 1;
        let Rendered::Drew { point, queued, held, shed, .. } = rendered else {
            exit(main);
            let error = Error::new(
                ErrorKind::Unsupported,
                format!("fixed frame {step} drew nothing: {rendered:?}"),
            );
            return stop_with(executor, shown, error);
        };
        outcome.count(queued, held, shed);
        let waited = device.wait_timeline(point, BOUND).and_then(|reached| {
            reached.then_some(()).ok_or_else(|| {
                Error::new(
                    ErrorKind::Cancelled,
                    format!("fixed frame {step}'s point was not reached within {BOUND:?}"),
                )
            })
        });
        if let Err(error) = waited {
            exit(main);
            return stop_with(executor, shown, error);
        }
    }
    exit(main);
    let Stopped { server, render } = executor.block_on(shown.stop())?;
    Ok(Ended { server: Some(server), render: Some(render), error: None })
}

/// The tick of the walk's schedule, from 1 to [`WALK_SCHEDULE`], that `tick` is.
fn within_the_schedule(tick: Tick) -> u32 {
    (tick.0 + WALK_SCHEDULE - 1) % WALK_SCHEDULE + 1
}

/// The regions the renderer of `render` holds.
fn on_the_scene(render: &dyn RenderSide) -> Vec<RegionId> {
    let render: &dyn std::any::Any = render;
    let render = render.downcast_ref::<ClientRender>();
    render.map_or_else(Vec::new, |render| {
        render.renderer().regions().map(|(region, _)| region).collect()
    })
}

/// What a run over packs waited for in vain, as its error names it: `joined`, where it is not
/// `loaded` or not `on` the scene, and each other region that is loaded or `awaited` and not
/// `on` it. With none of them, a bundle entered a frame and the world did not take it.
fn off_the_scene(
    joined: RegionId,
    loaded: &[RegionId],
    awaited: &BTreeSet<RegionId>,
    on: &[RegionId],
) -> String {
    let mut missing = Vec::new();
    if !(loaded.contains(&joined) && on.contains(&joined)) {
        missing.push(format!("region {}, the one joined", joined.0));
    }
    let others: BTreeSet<_> = awaited.iter().chain(loaded).collect();
    let others = others.into_iter().filter(|region| **region != joined && !on.contains(region));
    missing.extend(others.map(|region| format!("region {}", region.0)));
    if missing.is_empty() {
        missing.push("a region whose bundle the world did not take".to_owned());
    }
    missing.join(", ")
}

impl Outcome {
    /// A frame that drew, as the present side took it.
    fn count(&mut self, queued: bool, held: bool, shed: bool) {
        self.drew += u64::from(queued);
        self.held += u64::from(held);
        self.shed += u64::from(shed);
        self.dropped += u64::from(!(queued || held || shed));
    }
}

/// The last fixed frame, copied off the device.
fn read_last(render: &dyn RenderSide) -> Result<LastFrame> {
    let render: &dyn std::any::Any = render;
    render
        .downcast_ref::<ClientRender>()
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "the render side is not the client's"))?
        .last_frame()?
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "no fixed frame was drawn"))
}

/// [`compared`] of the last frame of a run with `options`, its result logged as it is made: what
/// ends the run after it, or a validator's message, does not keep it from being read.
fn compare_last(last: &LastFrame, options: &Options, outcome: &mut Outcome) -> Result<()> {
    let Mode::Fixed { dump, .. } = &options.mode else { return Ok(()) };
    let joined = options.packs.as_ref().map(|packs| packs.region);
    let result = compared(last, joined, dump, outcome);
    match &result {
        Ok(()) => tracing::info!(
            target: LOG_TARGET,
            "the last frame holds to the reference: {:?}, {:?}",
            outcome.counts,
            outcome.walk
        ),
        Err(error) => tracing::error!(
            target: LOG_TARGET,
            "the last frame does not hold to the reference: {error}"
        ),
    }
    result
}

/// Decision 5.1's comparison: the last frame dumped; the records the device's scatter wrote
/// held to the placements extract handed the renderer; the reference rasterised, every
/// instance surely drawn somewhere in it; and the pixels compared. Without packs the live
/// records are the sketch's `game_sim::SCENE_ROWS`, and the reference is rasterised from
/// their placements. With them no record is live, since no row of such a run has a mesh, the
/// static lines are held to the blocks of the regions on the device, `joined` among them, what
/// the cull drew of them to the host's, and the reference is rasterised from those lines. Over
/// the walk the live records are its crowd's, held with the skinning pre-pass, the cull's counts
/// and the pixels by [`reference::walk::held`]. In both a run whose cull once had no room for
/// all it drew is refused, whatever its last frame shows.
fn compared(
    last: &LastFrame,
    joined: Option<RegionId>,
    dump: &std::path::Path,
    outcome: &mut Outcome,
) -> Result<()> {
    reference::dump(last, dump)?;
    let invalid = |what: String| Error::new(ErrorKind::InvalidData, what);
    let live = reference::held_to(&last.records, &last.expected)?;
    let rows = match &last.streamed {
        None => game_sim::SCENE_ROWS,
        Some(streamed) if streamed.crowd.is_some() => game_sim::walk::WALKERS,
        Some(_) => 0,
    } as usize;
    if live != rows {
        return Err(invalid(format!("{live} instances are live, not the scene's {rows}")));
    }
    let (expected, surely) = match &last.streamed {
        None => {
            let (records, camera) = (&last.expected, &last.camera);
            let expected = reference::reference(records, camera, last.fraction, last.extent)?;
            let surely = reference::surely_drawn(&expected).to_vec();
            (expected, surely)
        }
        Some(streamed) => {
            if let Some(joined) = joined
                && !streamed.regions.iter().any(|region| region.region == joined)
            {
                return Err(invalid(format!("region {} is not on the device", joined.0)));
            }
            if streamed.crowd.is_some() {
                let walk = reference::walk::held(last)?;
                outcome.counts = Some(walk.counts());
                outcome.walk = Some(walk);
                return Ok(());
            }
            if reference::scene::held_to_blocks(streamed)? == 0 {
                return Err(invalid("no region on the device has an instance".to_owned()));
            }
            reference::scene::held_to_cull(streamed, last.fraction)?;
            let reference::scene::Reference { expected, surely } =
                reference::scene::reference(streamed, last.fraction, last.extent)?;
            (expected, surely)
        }
    };
    let refused = surely
        .contains(&0)
        .then(|| invalid(format!("an instance is surely drawn at no pixel: {surely:?}")));
    outcome.surely = Some(surely);
    if let Some(error) = refused {
        return Err(error);
    }
    let counts = reference::compare(&last.pixels, &expected, last.extent)?;
    outcome.counts = Some(counts);
    if counts.drawn == 0 || counts.clear == 0 {
        return Err(invalid(format!("the comparison held the device to nothing: {counts:?}")));
    }
    Ok(())
}

/// How a paced root ends: with the frames over, or with its device lost and the world kept
/// for [`recover`].
enum Paced {
    Ended(Box<Ended>),
    Lost { error: Error, shown: Box<Shown>, frames: Frames },
}

/// The paced mode's root, on a frame-critical worker: one sleep to the next tick's deadline,
/// one frame, until the window is closed or `until` has passed, adding to `outcome`. On
/// every path but one `exit` is queued as the frames end and the world stopped. A frame that
/// fails with `ErrorKind::DeviceLost` and keeps `ShownKept::Shown` queues no `exit` and
/// stops nothing: the root ends with the world unstopped, which the driver recovers.
async fn paced(
    executor: Executor,
    main: Lane<MainThread>,
    mut shown: Shown,
    reports: WindowReports,
    mut frames: Frames,
    until: Option<Instant>,
    outcome: Outcome,
) -> Result<(Paced, Outcome)> {
    let mut outcome = outcome;
    let mut deadline = Instant::now();
    loop {
        if let Err(error) = executor.sleep_until(deadline).await {
            exit(&main);
            let Stopped { server, render } = shown.stop().await?;
            let ended = Ended { server: Some(server), render: Some(render), error: Some(error) };
            return Ok((Paced::Ended(Box::new(ended)), outcome));
        }
        if reports.close_requested() || until.is_some_and(|until| Instant::now() >= until) {
            break;
        }
        let extent = extent_of(reports.size());
        let called = Instant::now();
        // Where a run takes stamps, the first tick's start: the callback is called as each
        // tick begins.
        let mut first_tick = None;
        let mut next = |tick: Tick| {
            if first_tick.is_none() {
                first_tick = stamps::now();
            }
            Some(frames.next(tick))
        };
        match shown.frame(&executor, called, &mut next, extent).await {
            Ok((stepped, output)) => {
                if let Some(returned) = stamps::now() {
                    stamps::stamp(Stamp::Frame(FrameStamp {
                        deadline,
                        first_tick,
                        called,
                        returned,
                        joined: output.joined,
                        deferred: output.deferred,
                        behind: output.world.behind,
                    }));
                }
                shown = stepped;
                outcome.frames += 1;
                deadline = output.world.next_deadline;
                if let Some(Rendered::Drew { queued, held, shed, .. }) = output.joined {
                    outcome.count(queued, held, shed);
                }
                outcome.busy += u64::from(matches!(output.deferred, Some(Rendered::Busy)));
            }
            Err(ShownError { error, kept: ShownKept::Shown(shown) })
                if error.kind() == ErrorKind::DeviceLost =>
            {
                return Ok((Paced::Lost { error, shown, frames }, outcome));
            }
            Err(failure) => {
                exit(&main);
                return Ok((Paced::Ended(Box::new(ended(failure).await?)), outcome));
            }
        }
    }
    exit(&main);
    if stamps::on() {
        // The counters since the last recovery: `show_again` starts them at zero.
        stamps::stamp(Stamp::Stats(shown.stats()));
    }
    let Stopped { server, render } = shown.stop().await?;
    let ended = Ended { server: Some(server), render: Some(render), error: None };
    Ok((Paced::Ended(Box::new(ended)), outcome))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    use lactose_app::{HostProbe, StreamBudget, StreamPace, Workers, WorldConfig, start_executor};
    use lactose_asset::{PackBuilder, Storage};
    use lactose_asset_api::{
        AssetId, Budgets, CookedAsset, IoBudget, LoadPriority, MemoryBudget, Readiness,
    };
    use lactose_bundle::{LayoutEntry, RegionLayout};
    use lactose_core::{AllocTag, Error, ErrorKind, Result, Tick};
    use lactose_ecs::RegionId;
    use lactose_io::{Io, IoConfig};
    use lactose_physics_api::REGION_COLLISION_BYTES;
    use lactose_task::StdPlatform;

    use super::{
        Backend, Fed, Mode, Options, Packs, both, budgeted, checked, cooked_world, drop_within,
        fed, listed, mounted, off_the_scene, within_the_schedule,
    };
    use crate::game::Play;

    fn options(backend: Backend, adapter: Option<&str>) -> Options {
        Options {
            backend,
            shaders: "shaders".into(),
            packs: None,
            cache: "cache".into(),
            adapter: adapter.map(str::to_owned),
            mode: Mode::Paced { seconds: None, scale: None, minimised: false, stamps: None },
            extra_present_passes: 0,
            probe: None,
        }
    }

    /// Of the shutdown's error and the comparison's, either alone is the run's, and both are
    /// said where there are both.
    #[test]
    fn neither_the_shutdown_nor_the_comparison_hides_the_other_s_error() {
        let shutdown = || Err(Error::new(ErrorKind::Cancelled, "the pump stopped"));
        let compared = || Err(Error::new(ErrorKind::InvalidData, "7 pixels differ"));
        let said = |result: Result<()>| result.unwrap_err().to_string();
        assert_eq!(both(Ok(()), Ok(3)).unwrap(), 3);
        assert_eq!(said(both(shutdown(), Ok(()))), said(shutdown()));
        assert_eq!(said(both(Ok(()), compared())), said(compared()));
        let each: Error = both::<()>(shutdown(), compared()).unwrap_err();
        assert_eq!(each.kind(), ErrorKind::Cancelled);
        let each = each.to_string();
        assert!(each.contains("the pump stopped") && each.contains("7 pixels differ"), "{each}");
    }

    /// An empty adapter's name is refused before anything is made; any other is the device's
    /// to choose by.
    #[test]
    fn an_empty_adapter_is_refused_at_the_library_s_boundary() {
        let options = |adapter: Option<&str>| options(Backend::Vulkan, adapter);
        let empty = checked(&options(Some(""))).unwrap_err();
        assert_eq!(empty.kind(), ErrorKind::InvalidData);
        assert!(checked(&options(Some("M1"))).is_ok());
        assert!(checked(&options(None)).is_ok());
    }

    /// Metal is the default on macOS and taken there; off macOS it is refused `Unsupported`
    /// before anything is made, and Vulkan is the default. Each backend reads its own cooked
    /// shaders and keeps its own cache file.
    #[test]
    fn metal_is_the_default_on_macos_alone_and_refused_off_it() {
        let metal = checked(&options(Backend::Metal, None));
        if cfg!(target_os = "macos") {
            assert_eq!(Backend::DEFAULT, Backend::Metal);
            assert!(metal.is_ok());
        } else {
            assert_eq!(Backend::DEFAULT, Backend::Vulkan);
            assert_eq!(metal.unwrap_err().kind(), ErrorKind::Unsupported);
        }
        assert!(checked(&options(Backend::Vulkan, None)).is_ok());
        assert_eq!(Backend::Metal.shader_extension(), "msl");
        assert_eq!(Backend::Vulkan.shader_extension(), "spirv");
        assert_ne!(Backend::Metal.default_cache(), Backend::Vulkan.default_cache());
    }

    /// A `--packs` directory that is not there ends the run with an error that names it.
    #[test]
    fn a_missing_packs_directory_is_named() {
        let executor = start_executor(Workers::default()).expect("an executor");
        let config = IoConfig::for_platform(&StdPlatform);
        let io = Io::start(&StdPlatform, config).expect("the I/O threads");
        let missing = std::env::temp_dir().join("lactose-client-packs-that-are-not-there");
        let error = listed(&executor, &io, &missing).expect_err("no directory");
        assert_eq!(error.kind(), ErrorKind::NotFound);
        assert!(error.to_string().contains(&missing.display().to_string()), "{error}");
        executor.shutdown();
    }

    /// A run over packs is under the binary's budgets, its probe with them, and a world that
    /// waits for its loads is refused over a store with a memory budget.
    #[test]
    fn a_run_over_packs_is_budgeted_and_a_lockstep_one_is_refused() {
        let probe: HostProbe = |tag| tag as u64;
        let play = budgeted(Play::sketch().expect("a play"), Some(probe)).expect("the free pace");
        let WorldConfig { stream, physics, .. } = &play.world;
        assert_eq!(stream.budget, StreamBudget::ONE_ANCHOR);
        assert_eq!(stream.probe.expect("a probe")(AllocTag::Asset), AllocTag::Asset as u64);
        assert_eq!(physics.region_collision_bytes, REGION_COLLISION_BYTES);

        let mut play = Play::sketch().expect("a play");
        play.world.stream.pace = StreamPace::Lockstep;
        let error = budgeted(play, Some(probe)).err().expect("refused");
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
        assert!(error.message().contains("Lockstep"), "{error}");
    }

    /// A directory of one pack, `name` in its own: a layout of region 7 alone, and `asset`
    /// beside it. The directory and the layout's cooked bytes.
    fn one_pack(name: &str, asset: Option<(AssetId, CookedAsset)>) -> (PathBuf, u64) {
        let entry = LayoutEntry { region: 7, x: 0, y: 0, seed: 7, baseline: 1 };
        let (id, layout) = RegionLayout::from_entries([entry]).expect("one region").cook();
        let mut pack = PackBuilder::new();
        pack.add(id, &layout, Storage::Raw).expect("the layout");
        if let Some((id, asset)) = &asset {
            pack.add(*id, asset, Storage::Raw).expect("the asset");
        }
        let directory =
            std::env::temp_dir().join(format!("lactose-client-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("a directory");
        std::fs::write(directory.join("a.pack"), pack.finish().expect("a pack")).expect("written");
        (directory, layout.bytes.len() as u64)
    }

    /// What `drive` runs over packs, by the function it calls: the world has the binary's
    /// budgets and reads the options' probe, and the store has the binary's too, which refuse
    /// an asset of a byte over its window.
    #[test]
    fn a_run_over_packs_is_fed_under_the_binarys_budgets() {
        let over = usize::try_from(IoBudget::STREAMED.in_flight_bytes).expect("a length") + 1;
        let heavy = AssetId::from_name("heavy.texture");
        let asset = CookedAsset::new::<lactose_renderer::Texture>(vec![0; over], []);
        let (directory, _) = one_pack("fed", Some((heavy, asset)));
        let executor = start_executor(Workers::default()).expect("an executor");
        let config = IoConfig::for_platform(&StdPlatform);
        let io = Io::start(&StdPlatform, config).expect("the I/O threads");
        let packs = Packs { directory: directory.clone(), region: RegionId(7), walk: false };
        let probe: HostProbe = |tag| tag as u64 + 5;
        let options =
            Options { packs: Some(packs), probe: Some(probe), ..options(Backend::Vulkan, None) };
        let Fed { play, rigs, packs } = fed(&executor, &io, &options).expect("fed");
        assert_eq!((rigs.is_none(), packs), (true, 1));
        let WorldConfig { stream, physics, .. } = &play.world;
        assert_eq!(stream.budget, StreamBudget::ONE_ANCHOR);
        assert_eq!(physics.region_collision_bytes, REGION_COLLISION_BYTES);
        let read = stream.probe.expect("the options' probe");
        assert_eq!(read(AllocTag::Asset), AllocTag::Asset as u64 + 5);
        let store = Arc::clone(&play.cooked.store);
        store.request_newest(heavy, LoadPriority(0));
        let Readiness::Failed(failure) = store.newest(heavy) else { panic!("not refused") };
        assert_eq!(failure.kind, ErrorKind::ResourceExhausted);
        drop((play, store));
        let _ = std::fs::remove_dir_all(&directory);
        io.shutdown();
        executor.shutdown();
    }

    /// The store's budgets are set before the store is asked for anything: the layout, the
    /// first load a run asks for, is refused by a memory budget a byte under its size, and is
    /// not by one at it.
    #[test]
    fn a_runs_store_has_its_budgets_before_the_layouts_load() {
        let (directory, size) = one_pack("budgets", None);
        let executor = start_executor(Workers::default()).expect("an executor");
        let config = IoConfig::for_platform(&StdPlatform);
        let io = Io::start(&StdPlatform, config).expect("the I/O threads");
        let layout = |resident_bytes| {
            let memory = MemoryBudget { resident_bytes };
            let budgets = Budgets { memory, io: IoBudget::STREAMED };
            let (store, count) = mounted(&executor, &io, &directory, budgets).expect("mounted");
            assert_eq!(count, 1);
            cooked_world(&executor, store).map(|cooked| cooked.layout.entries().len())
        };
        let error = layout(size - 1).expect_err("over the budget");
        assert_eq!(error.kind(), ErrorKind::ResourceExhausted, "{error}");
        assert_eq!(layout(size).expect("at the budget"), 1);
        let _ = std::fs::remove_dir_all(&directory);
        io.shutdown();
        executor.shutdown();
    }

    /// A join is given as its tick within the schedule, whose last is no zero.
    #[test]
    fn a_join_is_given_within_the_schedule() {
        let joins = [60, 1_140, 1_200, 1_260].map(|tick| within_the_schedule(Tick(tick)));
        assert_eq!(joins, [60, 1_140, 1_200, 60]);
    }

    /// The error of a run whose regions did not all come names the one joined, whether the
    /// world or the scene lacks it, and each other loaded or awaited and not on the scene.
    #[test]
    fn the_regions_off_the_scene_are_named_the_joined_one_or_another() {
        let ids = |ids: &[u64]| ids.iter().copied().map(RegionId).collect::<Vec<_>>();
        let named = |loaded: &[u64], on: &[u64]| {
            off_the_scene(RegionId(5), &ids(loaded), &BTreeSet::from([RegionId(5)]), &ids(on))
        };
        assert_eq!(named(&[], &[]), "region 5, the one joined");
        assert_eq!(named(&[4, 5], &[4]), "region 5, the one joined");
        assert_eq!(named(&[4, 5, 6], &[5]), "region 4, region 6");
        assert_eq!(named(&[4, 5], &[]), "region 5, the one joined, region 4");
        assert_eq!(named(&[4, 5], &[4, 5]), "a region whose bundle the world did not take");
        let awaited = [4, 5, 7].map(RegionId).into();
        let named = off_the_scene(RegionId(5), &ids(&[4, 5]), &awaited, &ids(&[5]));
        assert_eq!(named, "region 4, region 7", "one awaited and not loaded, and each once");
    }

    /// A value whose drop waits for a word on a channel, then says it ended.
    struct Blocking {
        go: mpsc::Receiver<()>,
        ended: mpsc::Sender<()>,
    }

    impl Drop for Blocking {
        fn drop(&mut self) {
            let _ = self.go.recv();
            let _ = self.ended.send(());
        }
    }

    /// Step 4's bound: a drop that ends is waited for; one that blocks past the bound is
    /// left on its thread, which ends with it once it is let go.
    #[test]
    fn a_drop_is_waited_for_within_its_bound_and_left_past_it() {
        let (go, wait) = mpsc::channel();
        let (sent, ended) = mpsc::channel();
        go.send(()).expect("a word");
        let value = Blocking { go: wait, ended: sent.clone() };
        assert!(drop_within(&StdPlatform, value, Duration::from_secs(60)));
        ended.try_recv().expect("the drop ended before the wait did");

        let (go, wait) = mpsc::channel();
        let value = Blocking { go: wait, ended: sent };
        assert!(!drop_within(&StdPlatform, value, Duration::from_millis(50)));
        assert!(ended.try_recv().is_err(), "the drop is still blocked");
        go.send(()).expect("the blocked drop let go");
        ended.recv_timeout(Duration::from_secs(60)).expect("the left thread ends");
    }
}

/// When the run writes the pipeline cache's file, on `lactose-rhi-null`, whose cache holds the
/// stages it was given and those its pipelines were made from.
#[cfg(test)]
mod cache_file {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use lactose_rhi_api::{
        CacheStart, Capabilities, ComputePipelineDesc, CookedShader, Device, DeviceRequest,
        HEAP_SLOTS_DEFAULT, Message, MessageSink, SAMPLERS_DEFAULT, ShaderStage, ShaderTarget,
        StageDesc,
    };
    use lactose_rhi_null::NullDevice;

    use super::store_cache;
    use crate::shaders::PipelineCache;

    struct Silent;

    impl MessageSink for Silent {
        fn message(&self, message: &Message<'_>) {
            panic!("null said {message:?}");
        }
    }

    /// A device given `cache`'s file, as the run's are, with a pipeline made of each of
    /// `pushes`, a stage's push bytes, by which alone the stages differ.
    fn device(cache: &PipelineCache, pushes: &[u32]) -> NullDevice {
        let request = DeviceRequest {
            adapter: None,
            surface: None,
            heap_slots: HEAP_SLOTS_DEFAULT,
            samplers: SAMPLERS_DEFAULT,
            pipeline_cache: cache.load(),
            messages: Arc::new(Silent),
        };
        let device = NullDevice::new(request, Capabilities::LEAST).expect("a null device");
        for &push_bytes in pushes {
            let header = [0x0723_0203_u32, 0x0001_0000, 0, 1, 0];
            let shader = CookedShader {
                stage: ShaderStage::Compute,
                target: ShaderTarget::SpirV,
                entry: "main".to_owned(),
                code: header.iter().flat_map(|word| word.to_le_bytes()).collect(),
                heap: None,
                constants: Vec::new(),
                push_bytes,
                inputs: 0,
                outputs: 0,
                workgroup: Some([1, 1, 1]),
                varyings: Vec::new(),
            };
            let stage = StageDesc { shader: &shader, constants: &[] };
            let desc = ComputePipelineDesc { label: "test", stage };
            device.create_compute_pipeline(&desc).expect("a pipeline");
        }
        device
    }

    /// A cache file in a directory of the test's own.
    struct File {
        directory: PathBuf,
        path: PathBuf,
        cache: PipelineCache,
    }

    impl File {
        fn new(test: &str) -> Self {
            let directory = std::env::temp_dir()
                .join(format!("lactose-app-client-store-{test}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&directory);
            std::fs::create_dir_all(&directory).expect("the test's directory");
            let path = directory.join("pipeline-cache.bin");
            Self { cache: PipelineCache::at(&path), directory, path }
        }

        /// Stores `device`'s cache, and returns whether that wrote the file: a write is a new
        /// file renamed over the old, whose time is not the one set here before it. Either way
        /// the file then holds the device's bytes.
        fn written(&self, device: &NullDevice) -> bool {
            let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
            if self.path.exists() {
                let file = std::fs::OpenOptions::new().write(true).open(&self.path);
                file.and_then(|file| file.set_modified(long_ago)).expect("the file's time set");
            }
            store_cache(device, &self.cache);
            assert_eq!(self.cache.load(), device.pipeline_cache().expect("the cache"));
            let now = std::fs::metadata(&self.path).expect("the cache's file");
            now.modified().expect("the file's time") != long_ago
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }

    /// A device given the file, a start's or a recovery's, that finds every pipeline there
    /// leaves it as it is.
    #[test]
    fn a_device_that_finds_every_pipeline_leaves_the_file_as_it_is() {
        let file = File::new("warm");
        assert!(file.written(&device(&file.cache, &[4, 8])), "the cold start");
        for start in ["a warm start", "the next"] {
            let device = device(&file.cache, &[4, 8]);
            let stats = device.pipeline_stats();
            assert_eq!((stats.cache, stats.stage_misses), (CacheStart::Loaded, 0), "{start}");
            assert!(!file.written(&device), "{start} wrote the file");
        }
    }

    /// A file that is missing as the device is made, or taken away since, is written.
    #[test]
    fn a_missing_file_is_written() {
        let file = File::new("missing");
        let cold = device(&file.cache, &[4]);
        assert_eq!(cold.pipeline_stats().cache, CacheStart::Empty);
        assert!(file.written(&cold));
        let warm = device(&file.cache, &[4]);
        std::fs::remove_file(&file.path).expect("the file taken away");
        assert!(file.written(&warm));
    }

    /// A file the device rejects is replaced, though it is of the length the device writes.
    #[test]
    fn a_rejected_cache_is_written() {
        let file = File::new("rejected");
        assert!(file.written(&device(&file.cache, &[4])));
        let mut bytes = file.cache.load();
        *bytes.last_mut().expect("a sealed cache") ^= 1;
        std::fs::write(&file.path, bytes).expect("the file");
        let device = device(&file.cache, &[4]);
        assert_eq!(device.pipeline_stats().cache, CacheStart::Rejected);
        assert!(file.written(&device));
    }

    /// A device that found what the file holds and made one pipeline more writes them all.
    #[test]
    fn a_grown_cache_is_written() {
        let file = File::new("grown");
        assert!(file.written(&device(&file.cache, &[4])));
        let grown = device(&file.cache, &[4, 8]);
        let stats = grown.pipeline_stats();
        assert_eq!((stats.cache, stats.stage_hits), (CacheStart::Loaded, 1));
        assert!(file.written(&grown));
    }
}
