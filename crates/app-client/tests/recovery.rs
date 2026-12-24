//! The recovery of a run after a lost device (`README.md`, "Recovery"), on
//! `lactose-rhi-null`: the wiring of `null.rs` driven to a loss, then [`recover`] over a
//! [`DeviceMaker`] whose closure makes null devices that send to one sink. The world goes on
//! drawing on the new device, every clone of the lost one gone, and nothing said; with a
//! scene, the loaded regions are admitted to the new renderer with no look at the store; the
//! fixed-frame readback is the control's from the second frame after the recovery; and the
//! bound and a failing maker leave a shutdown that completes.
//!
//! Null moves bytes for buffer copies alone and none for an image copy, so a readback's
//! pixels prove nothing here: the records and placements read back through buffers are the
//! evidence. The device runs are the sub-modules `metal` and `vulkan`, over the same harness
//! and a maker of headless devices of each backend; `paced` runs the binary's paced frames.

#[cfg(target_os = "macos")]
mod metal;
mod paced;
mod vulkan;

use std::cell::RefCell;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::task::{Context, Waker};
use std::time::{Duration, Instant};

use game_sim::{Orbit, SCENE_PERIOD, SCENE_ROWS};
use lactose_app::{
    FrameTime, Game, PresentSide, Region, RegionScene, RenderSide, Rendered, Shown, ShownError,
    ShownKept, Stopped, StreamPace, TICK_PERIOD, WorldConfig, start_executor,
};
use lactose_app_client::rigs::{self, WALKER};
use lactose_app_client::{
    Backend, ClientRender, ClientScene, CookedShaders, DeviceMaker, FIXED_SAMPLE, Frames,
    LastFrame, Lost, PACKS_GAME, Play, PresentBarrier, RECOVERIES, RegionLines, Unrecovered, Wired,
    recover, wire,
};
use lactose_asset_api::{Asset, AssetId, AssetRef, AssetResidency};
use lactose_cook::cook_in_memory;
use lactose_core::{Error, ErrorKind, PlayerId, Result, StableKey, Tick};
use lactose_ecs::{RegionId, World};
use lactose_input_host::LatestSample;
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::Transform;
use lactose_platform::PresentThread;
use lactose_present_api::{Light, MeshInstance};
use lactose_renderer::{InstancePlace, Mesh, SceneInstance};
use lactose_rhi_api::{
    Capabilities, Device, DeviceRequest, Extent, HEAP_SLOTS_DEFAULT, MessageSink, Presented, Rule,
    SAMPLERS_DEFAULT, Swapchain, SwapchainDesc,
};
use lactose_rhi_null::Control;
use lactose_scene_gen::{Walkers, sources};
use lactose_sim::{RegionAtlas, RegionControl, SessionApplier, SessionEvent};
use lactose_task::Executor;

use crate::null::{E1, layouts, name, workers};
use crate::packs::{ground, held, region_at};
use crate::scene_turns::{Cell, capacities, content, cooked_scene, directory, pinned};
use crate::support::{
    LOADS_BOUND, SCENE_LEAST, Said, WAIT_BOUND, Watch, Watched, WatchedDevice, bounded, bounded_by,
    client_scene, lock, null_device_to, null_shaders, warnings,
};
use crate::walk;

/// What the maker's closure made and found, shared with the test.
#[derive(Default)]
struct Made {
    /// Each device's control and watch, in the order made.
    controls: Vec<Control>,
    watches: Vec<Arc<Watch>>,
    /// Each device, as the run holds it and as null made it.
    weak: Vec<(Weak<dyn Device>, Weak<dyn Device>)>,
    /// For each lost device the closure was given: whether, once it dropped that reference,
    /// no other clone of the device was left, of either.
    gone: Vec<bool>,
    /// The device whose making fails, by its index, where any.
    fail_at: Option<usize>,
}

/// A closure that makes null devices of `capabilities`, each sending to `said`, each a
/// [`WatchedDevice`] with a [`Watched`] swapchain at E1, as the binary's makes each device
/// with its swapchain.
fn null_maker(
    capabilities: Capabilities,
    said: &Arc<Said>,
    made: &Rc<RefCell<Made>>,
) -> DeviceMaker<'static> {
    let (said, made) = (Arc::clone(said), Rc::clone(made));
    DeviceMaker::new(move |lost: Option<Arc<dyn Device>>| {
        let mut made = made.borrow_mut();
        if let Some(lost) = lost {
            drop(lost);
            let (run, null) = made.weak.last().expect("a device made before");
            let gone = run.upgrade().is_none() && null.upgrade().is_none();
            made.gone.push(gone);
        }
        if made.fail_at == Some(made.weak.len()) {
            return Err(Error::new(ErrorKind::Unsupported, "the test's maker fails"));
        }
        let (inner, control) = null_device_to(capabilities, Arc::clone(&said))?;
        let watch = Arc::new(Watch::default());
        let swapchain = inner.create_swapchain(&SwapchainDesc { extent: E1 })?;
        let swapchain =
            Box::new(Watched { inner: swapchain, watch: Arc::clone(&watch), skip: false });
        let null = Arc::downgrade(&inner);
        let device: Arc<dyn Device> = Arc::new(WatchedDevice { inner, watch: Arc::clone(&watch) });
        made.weak.push((Arc::downgrade(&device), null));
        made.controls.push(control);
        made.watches.push(watch);
        Ok((device, swapchain as Box<dyn Swapchain>))
    })
}

/// A closure that makes devices by `open`, each sending to `said`, with a [`Watched`]
/// swapchain at E1 over `wrap`'s of the device's own: the device runs' maker, as the binary's
/// makes each device with its swapchain.
fn headless_maker(
    said: &Arc<Said>,
    made: &Rc<RefCell<Made>>,
    open: impl Fn(DeviceRequest) -> lactose_core::Result<Arc<dyn Device>> + 'static,
    wrap: impl Fn(&Arc<dyn Device>, Box<dyn Swapchain>) -> Box<dyn Swapchain> + 'static,
) -> DeviceMaker<'static> {
    let (said, made) = (Arc::clone(said), Rc::clone(made));
    DeviceMaker::new(move |lost: Option<Arc<dyn Device>>| {
        let mut made = made.borrow_mut();
        if let Some(lost) = lost {
            drop(lost);
            let (run, _) = made.weak.last().expect("a device made before");
            let gone = run.upgrade().is_none();
            made.gone.push(gone);
        }
        let request = DeviceRequest {
            adapter: std::env::var("LACTOSE_GPU_ADAPTER").ok(),
            surface: None,
            heap_slots: HEAP_SLOTS_DEFAULT,
            samplers: SAMPLERS_DEFAULT,
            pipeline_cache: Vec::new(),
            messages: Arc::clone(&said) as Arc<dyn MessageSink>,
        };
        let device = open(request)?;
        let watch = Arc::new(Watch::default());
        let swapchain = wrap(&device, device.create_swapchain(&SwapchainDesc { extent: E1 })?);
        let swapchain =
            Box::new(Watched { inner: swapchain, watch: Arc::clone(&watch), skip: false });
        made.weak.push((Arc::downgrade(&device), Arc::downgrade(&device)));
        made.watches.push(watch);
        Ok((device, swapchain as Box<dyn Swapchain>))
    })
}

/// A shown world on null, wired as `null.rs`'s `Run` is over the maker's first device and
/// stepped one joined frame at a time, which recovers from a loss through [`recover`].
struct Recovering {
    executor: Executor,
    made: Rc<RefCell<Made>>,
    said: Arc<Said>,
    devices: DeviceMaker<'static>,
    shaders: CookedShaders,
    scene: Option<ClientScene<'static>>,
    readback: Option<Extent>,
    /// The run's reference to its device, which [`Lost`] carries.
    device: Option<Arc<dyn Device>>,
    shown: Option<Shown>,
    present: Presenting,
    frames: Option<Frames>,
    input: Arc<LatestSample>,
    barrier: PresentBarrier,
    /// A step's bound and what its message names. In lockstep any step may wait for loads, so
    /// each has [`LOADS_BOUND`].
    step_bound: (Duration, &'static str),
    start: Instant,
    steps: u32,
}

/// A run's present thread, which only a test that unwinds drops: every other end takes it. The
/// drop waits, within [`WAIT_BOUND`], for the thread to hand its state back, since a process
/// that exits after a failed test ends the validation layer under a thread still in a
/// swapchain's drop, and a fault there hides the failure.
struct Presenting(Option<PresentThread<Box<dyn PresentSide>>>);

impl Drop for Presenting {
    fn drop(&mut self) {
        let Some(mut stop) = self.0.take().map(PresentThread::stop) else { return };
        let (until, mut cx) = (Instant::now() + WAIT_BOUND, Context::from_waker(Waker::noop()));
        while Pin::new(&mut stop).poll(&mut cx).is_pending() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Recovering {
    fn new(capabilities: Capabilities, readback: Option<Extent>, fail_at: Option<usize>) -> Self {
        Self::over(capabilities, readback, fail_at, None, Play::sketch().expect("the sketch"))
    }

    fn over(
        capabilities: Capabilities,
        readback: Option<Extent>,
        fail_at: Option<usize>,
        scene: Option<ClientScene<'static>>,
        play: Play,
    ) -> Self {
        let said = Arc::new(Said::default());
        let made = Rc::new(RefCell::new(Made { fail_at, ..Made::default() }));
        let devices = null_maker(capabilities, &said, &made);
        let executor = start_executor(workers()).expect("an executor");
        Self::with(executor, devices, made, said, null_shaders(), scene, play, readback)
    }

    /// A run on `executor` over `devices`, whose closure records what it makes in `made` and
    /// whose devices send to `said`, with `shaders` for its pipelines.
    #[allow(clippy::too_many_arguments, reason = "each is a part of the wiring under test")]
    fn with(
        executor: Executor,
        mut devices: DeviceMaker<'static>,
        made: Rc<RefCell<Made>>,
        said: Arc<Said>,
        shaders: CookedShaders,
        scene: Option<ClientScene<'static>>,
        play: Play,
        readback: Option<Extent>,
    ) -> Self {
        let step_bound = match play.world.stream.pace {
            StreamPace::Lockstep => (LOADS_BOUND, "a step that waits its regions' loads out"),
            StreamPace::Free => (WAIT_BOUND, "a step"),
        };
        let (device, swapchain) = devices.first().expect("the first device");
        let platform = Arc::clone(executor.platform());
        let wired = wire(
            &executor,
            &*platform,
            &device,
            swapchain,
            &shaders,
            scene.as_ref(),
            play,
            readback,
        );
        let Wired { shown, present, frames, input, barrier } = wired.expect("wired");
        Self {
            executor,
            made,
            said,
            devices,
            shaders,
            scene,
            readback,
            device: Some(device),
            shown: Some(shown),
            present: Presenting(Some(present)),
            frames: Some(frames),
            input,
            barrier,
            step_bound,
            start: Instant::now(),
            steps: 0,
        }
    }

    fn shown(&self) -> &Shown {
        self.shown.as_ref().expect("a shown world")
    }

    fn tick(&self) -> Tick {
        self.shown().server().tick()
    }

    /// One step at `extent`, joined, one tick after the last, as `null.rs`'s `Run` steps.
    fn try_step(&mut self, extent: Option<Extent>) -> core::result::Result<Rendered, ShownError> {
        self.input.publish(FIXED_SAMPLE);
        let shown = self.shown.take().expect("a shown world");
        let input = self.frames.as_mut().expect("the frames").next(shown.server().tick());
        let time = FrameTime { now: self.start + TICK_PERIOD * self.steps, fraction: 0.5 };
        self.steps += 1;
        let (bound, what) = self.step_bound;
        let step = shown.step(&self.executor, input, time, extent);
        let stepped = bounded_by(bound, &self.executor, step, what);
        let (shown, output, rendered) = stepped?;
        assert!(output.failures.is_empty(), "step {}: {:?}", self.steps, output.failures);
        self.shown = Some(shown);
        Ok(rendered)
    }

    /// One step, then the wait of `null.rs`'s `Run::settle` on the device in use.
    fn settled(&mut self, extent: Option<Extent>) -> &'static str {
        name(&self.settle(extent))
    }

    /// [`Self::settled`] at E1 where the step is to draw, and then the wait of the fixed-frame
    /// mode for the frame's point, so that the renderer has a region free at the next step
    /// however long a device takes to draw one. A device's steps whose name is asserted take
    /// it, save one whose device is lost before the wait: the present calls `settled` waits for
    /// do not wait for the GPU, and a third frame behind two not yet drawn is "waited".
    #[track_caller]
    fn drawn(&mut self) {
        let rendered = self.settle(Some(E1));
        let Rendered::Drew { point, .. } = rendered else { panic!("not drawn: {rendered:?}") };
        let device = self.device.as_ref().expect("the run's device");
        let reached = device.wait_timeline(point, Duration::from_secs(10));
        assert!(reached.expect("the wait"), "the frame at {point:?} is drawn");
    }

    fn settle(&mut self, extent: Option<Extent>) -> Rendered {
        let steps = self.steps;
        let rendered = self
            .try_step(extent)
            .unwrap_or_else(|failure| panic!("step {steps}: {:?}", failure.error));
        let queued = usize::try_from(self.shown().stats().queued).expect("a count");
        let watch = Arc::clone(self.made.borrow().watches.last().expect("a device"));
        watch.settle(queued);
        let barrier = self.barrier.passed();
        bounded(&self.executor, barrier, "the present lane's barrier").expect("the barrier");
        rendered
    }

    /// Loses the device in use, and steps: the step fails with `DeviceLost`, the world kept.
    fn lose(&mut self) -> ShownError {
        assert!(self.made.borrow().controls.last().expect("a device").lose(), "the device is gone");
        self.lost_step()
    }

    /// The step after a loss: it fails with `DeviceLost`, the world kept.
    fn lost_step(&mut self) -> ShownError {
        let failure = self.try_step(Some(E1)).expect_err("a step on a lost device");
        assert_eq!(failure.error.kind(), ErrorKind::DeviceLost, "{:?}", failure.error);
        assert!(matches!(failure.kept, ShownKept::Shown(_)), "the world is kept");
        failure
    }

    /// [`recover`] after `failure`, as the binary's root does; the run goes on over what it
    /// gives.
    fn recover(&mut self, failure: ShownError) -> core::result::Result<(), Box<Unrecovered>> {
        let ShownKept::Shown(shown) = failure.kept else { panic!("the world is kept") };
        let lost = Lost {
            error: failure.error,
            shown,
            present: self.present.0.take().expect("the present thread"),
            frames: self.frames.take().expect("the frames"),
            input: Arc::clone(&self.input),
            device: self.device.take().expect("the device"),
        };
        let platform = Arc::clone(self.executor.platform());
        let recovered = recover(
            &self.executor,
            &*platform,
            lost,
            &mut self.devices,
            &self.shaders,
            self.scene.as_ref(),
            self.readback,
        );
        let (Wired { shown, present, frames, input, barrier }, device) =
            recovered.map_err(Box::new)?;
        assert!(Arc::ptr_eq(&input, &self.input), "the sample is kept");
        self.shown = Some(shown);
        self.present = Presenting(Some(present));
        self.frames = Some(frames);
        self.barrier = barrier;
        self.device = Some(device);
        Ok(())
    }

    /// The shutdown's order, reading the fixed-frame mode's last frame and what `read` reads
    /// between `Shown::stop` and the render side's drop, as the binary does. No frame of the
    /// render side's was past its scene's capacities: which triangles such a frame drops is not
    /// determined, so two runs of it need not agree.
    fn stop_reading<T>(mut self, read: impl FnOnce(&ClientRender) -> T) -> (Option<LastFrame>, T) {
        let shown = self.shown.take().expect("a shown world");
        let stopped = bounded(&self.executor, shown.stop(), "the stop").expect("stopped");
        let Stopped { server, render } = stopped;
        let render: Box<dyn std::any::Any> = render;
        let mut render = render.downcast::<ClientRender>().expect("the client's render side");
        let last = render.last_frame().expect("the last frame");
        let read = read(&render);
        // What a frame's cull counted is read as a later frame opens: this reads the last's.
        let job = self.executor.run_job(move |ctx| (render.open(ctx), render));
        let (opened, render) = bounded(&self.executor, job, "an open").expect("the open's job");
        assert!(matches!(opened, Ok(Region::Ready)), "every frame has ended: {opened:?}");
        let stats = render.renderer().scene_stats();
        let dropped = (stats.overflow_frames, stats.triangles_dropped, stats.clusters_dropped);
        assert_eq!(dropped, (0, 0, 0), "frames past the capacities; triangles, clusters dropped");
        self.finish(Some(Stopped { server, render }));
        (last, read)
    }

    fn stop(mut self) {
        let shown = self.shown.take().expect("a shown world");
        let stopped = bounded(&self.executor, shown.stop(), "the stop").expect("stopped");
        self.finish(Some(stopped));
    }

    fn finish(mut self, stopped: Option<Stopped>) {
        if let Some(present) = self.present.0.take() {
            drop(bounded(&self.executor, present.stop(), "the present thread's stop"));
        }
        if let Some(Stopped { server, render }) = stopped {
            drop(render);
            server.shutdown();
        }
        drop(self.device.take());
        self.executor.shutdown();
    }

    /// The shutdown a recovery that did not happen leaves: the world's, the device's drop
    /// on this thread, then the executor's.
    fn finish_unrecovered(self, unrecovered: Box<Unrecovered>) {
        assert!(!unrecovered.stuck, "the render side's drop ended within its bound");
        if let Some(server) = unrecovered.server {
            server.shutdown();
        }
        drop(unrecovered.device);
        self.finish(None);
    }
}

/// On each layout: frames drawn; the device lost; the step fails with `DeviceLost` and the
/// world kept; [`recover`] over a maker of null devices gives a run that draws again on the
/// new device. Inside the closure, after it dropped the reference it was given, no clone of
/// the lost device is left. The recovery is counted and logged at `warn`; no device said
/// anything; and the shutdown after it logs no warning on any thread.
#[test]
fn a_lost_device_is_made_again_and_the_run_draws_on_it() {
    for (layout, capabilities) in layouts() {
        let mut run = Recovering::new(capabilities, None, None);
        for _ in 0..3 {
            assert_eq!(run.settled(Some(E1)), "drawn", "{layout}");
        }
        let tick = run.tick();
        let failure = run.lose();
        let (recovered, logged) = warnings(|| run.recover(failure).is_ok());
        assert!(recovered, "{layout}: recovered");
        assert!(logged.contains("the device was lost and made again"), "{layout}: {logged}");
        assert_eq!(run.devices.recoveries(), 1, "{layout}");
        assert!(run.tick() > tick, "{layout}: the world is kept, the failed step's tick in it");
        for _ in 0..3 {
            assert_eq!(run.settled(Some(E1)), "drawn", "{layout}: on the new device");
        }
        assert_eq!(run.made.borrow().gone, [true], "{layout}: every clone of the lost device");
        assert_eq!(run.made.borrow().weak.len(), 2, "{layout}");
        let said = run.said.count.load(Ordering::Relaxed);
        assert_eq!(said, 0, "{layout}: {:?}", lock(&run.said.texts));
        let ((), logged) = warnings(|| run.stop());
        assert!(logged.is_empty(), "{layout}: {logged}");
    }
}

/// With a scene (`ClientRender::with_scene`, over `scene_turns.rs`'s content, two regions
/// pinned): once both are admitted, a loss and a recovery; the first turn after it that
/// draws admits both to the new renderer, each once and with no refusal, because
/// `show_again` cleared the driver's record of the scene's epoch, which the client's render
/// side keeps at 0 on each renderer. The store is not looked at: the driver's looks and the
/// store's residency counters are unchanged across the recovery and that turn.
///
/// `ClientRender` lists no regions of its renderer (it gains no method for this), so the
/// new renderer's regions are read as the driver's count of admissions it answered.
#[test]
fn a_recovered_scene_admits_every_pinned_region_again_with_no_look_at_the_store() {
    let dir = directory("recovery_scene");
    let executor = start_executor(workers()).expect("the content's executor");
    let cells = [
        Cell { region: RegionId(1), x: 0, texture: "1-tex" },
        Cell { region: RegionId(2), x: 1, texture: "2-tex" },
    ];
    let (store, cooked, io) = content(&executor, &cells, &dir);
    let mut world = WorldConfig::shown();
    world.regions = RegionControl::Anchored {
        atlas: RegionAtlas::from_layout(&cooked.layout).unwrap(),
        pinned: pinned(&cells),
    };
    let scene = client_scene(capacities(1 << 12));
    let frames = Frames::joined(cells[0].region);
    let play = Play { game: &PACKS_GAME, world, cooked, frames };
    let mut run = Recovering::over(SCENE_LEAST, None, None, Some(scene), play);
    let admitted = |run: &Recovering| run.shown().server().stream().admitted;
    for _ in 0..20_000 {
        if admitted(&run) >= 2 {
            break;
        }
        run.settled(Some(E1));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(admitted(&run), 2, "both regions admitted once");
    for _ in 0..3 {
        assert_eq!(run.settled(Some(E1)), "drawn");
    }
    let (stream, residency) = (run.shown().server().stream(), store.stats());
    assert_eq!(stream.admitted, 2, "a held region is not admitted again");

    let failure = run.lose();
    assert!(run.recover(failure).is_ok(), "recovered");
    assert_eq!(run.settled(Some(E1)), "drawn", "the first turn after the recovery draws");
    let after = run.shown().server().stream();
    assert_eq!(after.admitted, stream.admitted + 2, "both regions admitted to the new scene");
    assert_eq!(after.looks, stream.looks, "no look at the store");
    assert_eq!(after.readmitted, stream.readmitted, "no driver's release was readmitted");
    assert_eq!(store.stats(), residency, "the store's residency is untouched");
    for _ in 0..3 {
        assert_eq!(run.settled(Some(E1)), "drawn");
    }
    assert_eq!(run.shown().server().stream().admitted, after.admitted, "admitted once");
    assert_eq!(run.said.count.load(Ordering::Relaxed), 0, "{:?}", lock(&run.said.texts));
    let (_, epoch) = run.stop_reading(RegionScene::epoch);
    assert_eq!(epoch, 0, "the new renderer's epoch reads what the lost one's did");
    drop((store, io));
    executor.shutdown();
}

/// The fixed-frame readback of a run that lost its device after three frames and recovered,
/// `steps` frames after the recovery, and of a control run that lost nothing, read at the
/// same tick; and that tick. `run` makes each run, and `lose` loses the recovered one's
/// device and returns the failed step. Neither run's devices said anything.
fn read_after_recovery(
    run: impl Fn() -> Recovering,
    lose: impl FnOnce(&mut Recovering) -> ShownError,
    steps: u32,
) -> (LastFrame, LastFrame, Tick) {
    let mut lost = run();
    for _ in 0..3 {
        lost.drawn();
    }
    let regions = if lost.scene.is_some() { 2 } else { 0 };
    let admitted = |run: &Recovering| run.shown().server().stream().admitted;
    assert_eq!(admitted(&lost), regions, "the scene's regions, before the loss");
    let failure = lose(&mut lost);
    assert!(lost.recover(failure).is_ok(), "recovered");
    assert_eq!(lost.devices.recoveries(), 1, "the recovery is counted");
    for _ in 0..steps {
        lost.drawn();
    }
    assert_eq!(lost.made.borrow().gone, [true], "every clone of the lost device");
    let tick = lost.tick();
    assert_eq!(admitted(&lost), 2 * regions, "each region admitted to the new scene");
    let on_the_scene = |run: &Recovering| {
        let scene = run.scene.is_some();
        move |render: &ClientRender| if scene { held(render) } else { Vec::new() }
    };
    let said = Arc::clone(&lost.said);
    let read = on_the_scene(&lost);
    let (recovered, scene) = lost.stop_reading(read);
    let mut control = run();
    while control.tick() < tick {
        control.drawn();
    }
    assert_eq!(control.tick(), tick);
    let unsaid = Arc::clone(&control.said);
    let read = on_the_scene(&control);
    let (unlost, control_scene) = control.stop_reading(read);
    assert_eq!(scene, control_scene, "the regions and their tiles");
    assert_eq!(scene.len() as u64, regions);
    for (region, pending, tile) in scene {
        assert_eq!(pending, 0, "{region:?}'s block");
        assert_eq!(tile.map(|tile| tile.pending), Some(0), "{region:?}'s tile");
    }
    for said in [said, unsaid] {
        assert_eq!(said.count.load(Ordering::Relaxed), 0, "{:?}", lock(&said.texts));
    }
    (recovered.expect("a last frame"), unlost.expect("a last frame"), tick)
}

/// The first frame after a recovery against the control's at its tick: a first frame, as a
/// run's first is. A new presentation schedule has no earlier tick, and its pair is the
/// tick's snapshot twice, so each live instance's previous placement is its current one, and
/// that is the control's current at the tick; the control, which pairs the tick with the one
/// before, moves at least one instance between them.
fn first_after_recovery(at: &str, first: &LastFrame, control: &LastFrame, tick: Tick) {
    let (recovered, unlost) = (live(first), live(control));
    assert_eq!(recovered.len(), 7, "{at}: the scene's seven instances");
    assert_eq!(unlost.len(), 7, "{at}");
    for ((slot, record), (other_slot, other)) in recovered.iter().zip(&unlost) {
        assert_eq!(slot, other_slot, "{at}, tick {tick:?}: the slots");
        assert_eq!(record.place.previous, record.place.current, "{at}: slot {slot}");
        assert_eq!(record.turn.previous, record.turn.current, "{at}: slot {slot}");
        assert_eq!(record.place.current, other.place.current, "{at}: slot {slot}");
        assert_eq!(record.turn.current, other.turn.current, "{at}: slot {slot}");
    }
    let moved = unlost.iter().filter(|(_, record)| {
        record.place.previous != record.place.current || record.turn.previous != record.turn.current
    });
    assert!(moved.count() > 0, "{at}: the control moves an instance at {tick:?}");
}

/// A later frame after a recovery against the control's at the same tick: the placements, the
/// records, the camera and the fraction are the control's.
fn later_after_recovery(at: &str, recovered: &LastFrame, control: &LastFrame) {
    assert_eq!(recovered.extent, control.extent, "{at}");
    assert_eq!(recovered.expected, control.expected, "{at}: the placements");
    assert_eq!(recovered.records, control.records, "{at}: the records");
    assert_eq!(recovered.camera, control.camera, "{at}: the camera");
    assert_eq!(recovered.fraction.to_bits(), control.fraction.to_bits(), "{at}");
    assert_eq!(scene_of(recovered), scene_of(control), "{at}: the GPU scene");
}

/// What `frame` drew of a GPU scene, where it is over one: the view, the lights, and each
/// region's first slot, lines and assets.
fn scene_of(frame: &LastFrame) -> Option<impl PartialEq + std::fmt::Debug> {
    let frame = frame.streamed.as_ref()?;
    let assets = |region: &RegionLines| -> Vec<_> {
        region.assets.iter().map(|asset| (asset.id(), asset.version())).collect()
    };
    let regions = frame.regions.iter();
    let regions = regions.map(|r| (r.region, r.first, r.records.clone(), assets(r)));
    Some((frame.view, frame.lights, regions.collect::<Vec<_>>()))
}

/// The live records of `frame`, by slot.
fn live(frame: &LastFrame) -> Vec<(usize, SceneInstance)> {
    let live = |record: &SceneInstance| record.place.flags & InstancePlace::LIVE != 0;
    frame.expected.iter().copied().enumerate().filter(|(_, record)| live(record)).collect()
}

/// On each layout, the frames after a recovery against a control run that lost nothing, at
/// the same ticks (each step of this harness runs a tick, so a frame after the loss is of a
/// later tick than the loss). From the second frame after the recovery the fixed-frame
/// readback's placements and records are the control's; the first is a first frame
/// ([`first_after_recovery`]).
#[test]
fn the_frames_from_the_second_after_a_recovery_are_a_control_runs() {
    for (layout, capabilities) in layouts() {
        let run = || Recovering::new(capabilities, Some(E1), None);
        let (first, control, tick) = read_after_recovery(run, Recovering::lose, 1);
        first_after_recovery(layout, &first, &control, tick);
        for steps in 2..=4 {
            let (recovered, control, tick) = read_after_recovery(run, Recovering::lose, steps);
            let at = format!("{layout}, frame {steps} after the recovery, tick {tick:?}");
            later_after_recovery(&at, &recovered, &control);
        }
    }
}

/// The game of [`grounded`]: `game-sim`, whose mover turns the rows [`Lit`] spawns.
static LIT_GAME: Game =
    Game { name: "lit scene", crates: PACKS_GAME.crates, order: None, sessions: Some(lit) };

/// A join spawns the seven orbiting rows of [`game_sim::scene`], each of a mesh of the packs,
/// which that scene's are not, and a light above the ground.
struct Lit(AssetId);

impl SessionApplier for Lit {
    fn apply(&mut self, world: &mut World, _: PlayerId, event: SessionEvent) -> Result<()> {
        let SessionEvent::Join { region } = event else { return Ok(()) };
        let of = Scalar::from_u32;
        for row in 0..SCENE_ROWS {
            let key = StableKey::Net(world.allocate_net_id()?);
            let (period, phase) = (SCENE_PERIOD, row * (SCENE_PERIOD / SCENE_ROWS));
            let orbit = Orbit { centre: Vec3::ZERO, radius: of(4), period, phase };
            let mesh = MeshInstance::new(AssetRef::new(self.0));
            world.spawn(key, region, (Transform::at(Vec3::ZERO), mesh, orbit))?;
        }
        let key = StableKey::Net(world.allocate_net_id()?);
        let light = Light::point(Vec3::new(of(1), of(1), of(1)), of(200), of(60));
        world.spawn(key, region, (Transform::at(Vec3::new(of(0), of(2), of(4))), light))
    }
}

fn lit() -> Box<dyn SessionApplier> {
    let sources = sources("reduced").unwrap().into_iter().map(|s| (s.path, s.bytes)).collect();
    let cooked = cook_in_memory(&sources).expect("the scene's sources cook");
    let mesh = cooked.iter().find(|(_, asset)| asset.header.kind() == Mesh::KIND);
    Box::new(Lit(mesh.expect("a mesh").0.id))
}

/// What a recovered run over a scene is made with: an executor, a scene and [`LIT_GAME`] over
/// `packs.rs`'s ground, cooked in memory and mounted at `name`, its two regions pinned, each
/// with a block and a tile, and its stream in lockstep, so that a region is loaded at the same
/// tick in every run. The scene is [`ClientScene::PACKS`] with room for the triangles of every
/// quad here, the blocks' 65 and the rows': that scene's room is `reduced`'s 64 quads.
fn grounded(name: &str) -> (Executor, ClientScene<'static>, Play) {
    let executor = start_executor(workers()).expect("an executor");
    let (cooked, _io) = cooked_scene(&executor, ground(), &directory(name));
    let regions = [[0, 0], [1, 0]].map(|cell| region_at(&cooked, cell));
    let mut world = WorldConfig::shown();
    world.stream.pace = StreamPace::Lockstep;
    world.regions = RegionControl::Anchored {
        atlas: RegionAtlas::from_layout(&cooked.layout).unwrap(),
        pinned: regions.into_iter().collect(),
    };
    let play = Play { game: &LIT_GAME, world, cooked, frames: Frames::joined(regions[0]) };
    let mut scene = ClientScene::PACKS;
    scene.capacities.triangles[0] = 2 * (65 + SCENE_ROWS);
    (executor, scene, play)
}

/// [`the_frames_from_the_second_after_a_recovery_are_a_control_runs`] over the client's scene
/// and two cooked regions ([`grounded`]): the regions' blocks and tiles are on the new renderer
/// and its terrain, with nothing to come, and from the second frame the lines an arrival wrote,
/// the view and the lights are the control's too.
/// The first is not read: it carries the terrain's empty table alone, and the fixed-frame mode
/// refuses a frame whose tiles are still to come.
#[test]
fn the_frames_after_a_recovery_over_packs_are_a_control_runs() {
    let run = || {
        let said = Arc::new(Said::default());
        let made = Rc::new(RefCell::new(Made::default()));
        let devices = null_maker(SCENE_LEAST, &said, &made);
        let (executor, scene, play) = grounded("recovery_ground");
        let shaders = null_shaders();
        Recovering::with(executor, devices, made, said, shaders, Some(scene), play, Some(E1))
    };
    for steps in 2..=4 {
        let (recovered, control, tick) = read_after_recovery(run, Recovering::lose, steps);
        let at = format!("frame {steps} after the recovery, tick {tick:?}");
        later_after_recovery(&at, &recovered, &control);
        let streamed = recovered.streamed.expect("a frame over the scene");
        let lines: Vec<_> = streamed.regions.iter().map(|region| region.records.len()).collect();
        assert_eq!(lines.iter().sum::<usize>(), 65, "{at}: the two blocks, {lines:?}");
        assert_eq!(streamed.lights.map(|lights| lights.lit), Some(1), "{at}: the light");
    }
}

/// The walk (`Play::walk`) with its rigs, its stream in lockstep so that each run's crowd is
/// spawned at the same tick, lost with the whole crowd drawn: 12, 13 and 40 frames after the
/// recovery the new renderer has every walker posed, handed over and skinned, and each palette is
/// the one a run that lost nothing has at that tick, bit for bit.
#[test]
fn the_crowd_after_a_recovery_is_a_control_run_s() {
    let dir = directory("recovery_walk");
    let run = || {
        let said = Arc::new(Said::default());
        let made = Rc::new(RefCell::new(Made::default()));
        let devices = null_maker(SCENE_LEAST, &said, &made);
        let executor = start_executor(workers()).expect("an executor");
        let (store, cooked) = walk::cooked(&executor, &dir);
        // The harness keeps its scene for as long as the process.
        let rigs = rigs::load(&executor, &store, &[WALKER]).expect("the walker's rig");
        let rigs: &'static _ = Box::leak(Box::new(rigs));
        let scene = ClientScene { rigs: Some(rigs), ..ClientScene::PACKS };
        let mut play = Play::walk(cooked, RegionId(Walkers::region())).expect("a walk");
        play.world.stream.pace = StreamPace::Lockstep;
        let shaders = null_shaders();
        Recovering::with(executor, devices, made, said, shaders, Some(scene), play, Some(E1))
    };
    let read = |run: Recovering| {
        let (tick, said) = (run.tick(), Arc::clone(&run.said));
        let (last, stats) = run.stop_reading(ClientRender::character_stats);
        assert_eq!(said.count.load(Ordering::Relaxed), 0, "{:?}", lock(&said.texts));
        let frame = last.and_then(|last| last.streamed).expect("a frame over the scene");
        let (stats, crowd) = (stats.expect("rigs"), frame.crowd.expect("characters"));
        assert_eq!((stats.posed, stats.handed, crowd.counts), walk::WHOLE, "at {tick:?}");
        let poses = crowd.poses.into_iter().map(|pose| (pose.key, pose.bones));
        poses.collect::<Vec<_>>()
    };
    for steps in [12, 13, 40] {
        let mut lost = run();
        while walk::walkers(lost.shown()) < walk::CROWD as usize {
            lost.drawn();
            assert!(lost.steps < 2_000, "no crowd: {:?}", lost.shown().server().stream());
        }
        for _ in 0..5 {
            lost.drawn();
        }
        let failure = lost.lose();
        assert!(lost.recover(failure).is_ok(), "recovered");
        for _ in 0..steps {
            lost.drawn();
        }
        let mut control = run();
        while control.tick() < lost.tick() {
            control.drawn();
        }
        assert!(read(lost) == read(control), "{steps} frames after the recovery");
    }
    walk::cleared(&dir);
}

/// A maker whose every device is lost at the first frame drawn on it: three recoveries
/// succeed, each lost device let go in the closure, and the fourth gives [`Unrecovered`]
/// with the loss's `DeviceLost`, the world and the lost device, whose last reference it is,
/// without calling the maker. The shutdown then completes.
#[test]
fn the_fourth_loss_is_not_recovered_and_the_shutdown_completes() {
    let mut run = Recovering::new(Capabilities::LEAST, None, None);
    assert_eq!(run.settled(Some(E1)), "drawn");
    for recovery in 1..=RECOVERIES {
        let failure = run.lose();
        assert!(run.recover(failure).is_ok(), "recovery {recovery}");
        assert_eq!(run.settled(Some(E1)), "drawn", "recovery {recovery}");
        assert_eq!(run.devices.recoveries(), recovery);
    }
    let failure = run.lose();
    let Err(unrecovered) = run.recover(failure) else { panic!("a fourth loss ends the run") };
    assert_eq!(unrecovered.error.kind(), ErrorKind::DeviceLost, "{}", unrecovered.error);
    assert!(unrecovered.server.is_some(), "the world, for its shutdown");
    let device = unrecovered.device.as_ref().expect("the lost device");
    let (lost, _) = run.made.borrow().weak.last().cloned().expect("the last device made");
    let lost = lost.upgrade().expect("the lost device, alive in `Unrecovered`");
    assert!(Arc::ptr_eq(device, &lost), "the device lost last");
    drop(lost);
    assert_eq!(Arc::strong_count(device), 1, "its last reference");
    assert_eq!(run.devices.recoveries(), RECOVERIES);
    assert_eq!(run.made.borrow().weak.len(), 4, "the maker was not called a fifth time");
    assert_eq!(run.made.borrow().gone, [true; 3]);
    run.finish_unrecovered(unrecovered);
}

/// A maker that fails at the recovery: [`Unrecovered`] with its error, the world, and no
/// device, the lost one let go in the closure. The shutdown then completes.
#[test]
fn a_maker_that_fails_leaves_the_world_and_no_device() {
    let mut run = Recovering::new(Capabilities::LEAST, None, Some(1));
    for _ in 0..2 {
        assert_eq!(run.settled(Some(E1)), "drawn");
    }
    let failure = run.lose();
    let Err(unrecovered) = run.recover(failure) else { panic!("the maker fails") };
    assert_eq!(unrecovered.error.kind(), ErrorKind::Unsupported, "{}", unrecovered.error);
    assert!(unrecovered.server.is_some(), "the world, for its shutdown");
    assert!(unrecovered.device.is_none(), "no device");
    assert_eq!(run.devices.recoveries(), 0);
    assert_eq!(run.made.borrow().gone, [true], "the lost device was let go");
    run.finish_unrecovered(unrecovered);
}

/// A run on headless devices that `open` makes, each swapchain wrapped by `wrap` within its
/// [`Watched`], over the shaders the device step cooked for `backend` into the directory
/// `LACTOSE_GPU_SHADERS` names, its fixed-frame readback at E1: the sketch, or with a `ground`
/// what [`grounded`] cooks there.
fn on_device(
    backend: Backend,
    ground: Option<&str>,
    open: impl Fn(DeviceRequest) -> lactose_core::Result<Arc<dyn Device>> + 'static,
    wrap: impl Fn(&Arc<dyn Device>, Box<dyn Swapchain>) -> Box<dyn Swapchain> + 'static,
) -> Recovering {
    let said = Arc::new(Said::default());
    let made = Rc::new(RefCell::new(Made::default()));
    let devices = headless_maker(&said, &made, open, wrap);
    let dir = std::env::var_os("LACTOSE_GPU_SHADERS").expect("LACTOSE_GPU_SHADERS is set");
    let shaders = CookedShaders::read(Path::new(&dir), backend, ground.is_some());
    let shaders = shaders.expect("the cooked shaders");
    let (executor, scene, play) = if let Some(name) = ground {
        let (executor, scene, play) = grounded(name);
        (executor, Some(scene), play)
    } else {
        let executor = start_executor(workers()).expect("an executor");
        (executor, None, Play::sketch().expect("the sketch"))
    };
    Recovering::with(executor, devices, made, said, shaders, scene, play, Some(E1))
}

/// Row 237's client half on a device (`docs/verification.md`): frames drawn; then a present
/// answered `Stale` until a resize, as a surface that no longer matches its swapchain is,
/// after which the next present call resizes before its acquire and its present is `Shown`;
/// then a present refused by a rule, an error other than a loss, which skips the present: the
/// step draws, nothing is presented, and the next call presents the image it kept, `Shown`.
/// No device said anything.
fn a_stale_present_resizes_and_a_refused_one_is_skipped(mut run: Recovering, on: &str) {
    for _ in 0..3 {
        run.drawn();
    }
    let watch = Arc::clone(run.made.borrow().watches.last().expect("a device"));
    let answers = |watch: &Watch| lock(&watch.answers).clone();
    assert!(answers(&watch).iter().all(|answer| *answer == Presented::Shown), "{on}");
    let resizes = lock(&watch.resizes).len();
    watch.stale.store(true, Ordering::Release);
    run.drawn();
    assert_eq!(answers(&watch).last(), Some(&Presented::Stale), "{on}: the present answered");
    assert_eq!(lock(&watch.resizes).len(), resizes, "{on}: no resize before the stale answer");
    run.drawn();
    assert_eq!(lock(&watch.resizes)[resizes..], [E1], "{on}: one resize after the stale answer");
    assert_eq!(answers(&watch).last(), Some(&Presented::Shown), "{on}: after the resize");

    let presented = answers(&watch).len();
    *lock(&watch.refuse_present) = Some(Rule::State);
    // The frame goes on.
    run.drawn();
    assert_eq!(answers(&watch).len(), presented, "{on}: the refused present is skipped");
    for _ in 0..2 {
        run.drawn();
    }
    assert_eq!(answers(&watch)[presented..], [Presented::Shown; 2], "{on}: the next presents");
    assert!(lock(&watch.refuse_present).is_none(), "{on}: the refusal was met");
    assert_eq!(run.said.count.load(Ordering::Relaxed), 0, "{on}: {:?}", lock(&run.said.texts));
    run.stop();
}

/// Row 237's client half on null, which answers each present `Shown`: the wrapper's answers
/// alone ([`a_stale_present_resizes_and_a_refused_one_is_skipped`]).
#[test]
fn a_stale_present_resizes_and_a_refused_one_is_skipped_on_null() {
    let run = Recovering::new(Capabilities::LEAST, None, None);
    a_stale_present_resizes_and_a_refused_one_is_skipped(run, "null");
}
