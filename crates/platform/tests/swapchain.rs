//! The swapchain on a window, beside the pump (`README.md`, "Proof"): a device made in a
//! main-lane call, its swapchain made, resized and dropped on the present thread, frames
//! presented across a resize with the swapchain image read back, the display-time report,
//! the drawable of a minimised or occluded window, and on native Metal an acquire held where
//! it waits, a present that holds its queue, the layer removed on the main thread, and a
//! device that lets its window go though its drop leaks. Each case makes a
//! `lactose-rhi-metal` device where `LACTOSE_GPU_BACKEND` is `metal`, as the Metal step of
//! `cargo xtask gpu` sets it, and otherwise a
//! `lactose-rhi-vulkan` device on the driver the loader finds; it skips, naming why, where
//! that driver makes no swapchain on the window.

use core::future::Future;
use core::ops::Deref;
#[cfg(target_os = "macos")]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use lactose_core::{ErrorKind, Result};
use lactose_platform::{
    ClientPlatform, MainThread, PixelSize, PresentThread, WindowReports, event_pump, present_thread,
};
use lactose_rhi_api::{
    Acquired, BufferDesc, BufferHandle, BufferImageCopy, BufferState, BufferTransition,
    BufferUsage, ColourAttachment, Device, DeviceRequest, DisplayTime, Encoder, Extent, Format,
    HEAP_SLOTS_DEFAULT, ImageDesc, ImageHandle, ImageMemory, ImageRange, ImageState,
    ImageTransition, ImageUsage, Load, MemoryClass, Message, MessageSink, PassReach, PresentId,
    Presented, QueuePath, QueueRole, Rect, RenderPass, Rule, SAMPLERS_DEFAULT, Sharing, StateOn,
    Store, Submit, SurfaceSource, Swapchain, SwapchainDesc, Target, TimelineHandle, TimelinePoint,
};
#[cfg(target_os = "macos")]
use lactose_rhi_metal::MetalDevice;
use lactose_rhi_vulkan::VulkanDevice;
use lactose_task::{Executor, Lane, WorkerClass};

#[cfg(target_os = "macos")]
use crate::drive;
use crate::{ANSWER, desc, failed, os, poll_until, pump_with, wait, wait_within};

/// How long a case waits for what a driver under the validation layer may be slow over: a
/// device made, a point its submit signals, a present whose drawable blocks, which MoltenVK
/// bounds at about a second for each of the swapchain's images and each fetch.
const PATIENCE: Duration = Duration::from_secs(30);
const G: QueueRole = QueueRole::Graphics;
const P: QueueRole = QueueRole::Present;
/// The offscreen target's size, and the rectangle of the swapchain image it is copied into
/// and read back from: small, so that each readback is quick to compare.
const TARGET: Extent = Extent { width: 8, height: 8 };
/// The frames whose targets may be in flight at once, more than the swapchain's images, so
/// that each present waits for an image and not for a target.
const SLOTS: usize = 6;
/// The lagging writer's image, cleared `LAG_CLEARS` times on the graphics queue ahead of each
/// frame's target clear in the same submit: the target's clear then completes well after the
/// present thread's acquire returns, so that on native Metal a present whose submit did not
/// wait for the frame's point copies the target before it is written, and its readback
/// differs. Without it the 8x8 clear is done long before the present reads it, and the case
/// passes there with the present's waits dropped (reviewer-gpu's G1 on rhi-metal). Under
/// MoltenVK each readback is right with those waits dropped, and the validation layer's
/// messages fail the case; under KosmicKrisp the present shares the graphics queue, which
/// orders the two, and the case passes.
const LAG: Extent = Extent { width: 4096, height: 4096 };
const LAG_CLEARS: u64 = 40;
/// The clears of [`LAG`] a present's own encoder makes to be on the GPU, unended, while its
/// device is dropped and its layer leaves the view.
#[cfg(target_os = "macos")]
const LAG_PRESENT_CLEARS: u64 = 2000;
/// The block of the drawable that row 182 asks the present thread to record.
const BLOCK: Duration = Duration::from_secs(1);
/// MoltenVK's message when no drawable came within its attempts: the minimised window's
/// case exists to provoke it.
const NO_DRAWABLE: &str = "could not be acquired";

/// The driver lines (MoltenVK's `[mvk-error]` and `[mvk-warn]`, Mesa's log, Metal's
/// validation) a case expects on its standard error: the parent fails a case on any other.
pub(crate) fn expected_driver_lines(case: &str) -> &'static [&'static str] {
    if case == "a_minimised_window_is_presented_to_and_the_frame_goes_on"
        || case == "an_occluded_window_is_presented_to_and_the_frame_goes_on"
    {
        &[NO_DRAWABLE]
    } else {
        &[]
    }
}

// ---- What every case shares ----

/// Whether the run asks for native Metal: `LACTOSE_GPU_BACKEND` is `metal`, as the Metal step
/// of `cargo xtask gpu` sets it. Otherwise the device is Vulkan's.
pub(crate) fn on_metal() -> bool {
    std::env::var("LACTOSE_GPU_BACKEND").is_ok_and(|backend| backend == "metal")
}

/// The device a case runs on, of the backend [`on_metal`] names: a device of the contract,
/// and the hidden switches of its backend's `swapchain-copies` feature.
enum Gpu {
    Vulkan(VulkanDevice),
    #[cfg(target_os = "macos")]
    Metal(MetalDevice),
}

impl Gpu {
    fn new(request: DeviceRequest) -> Result<Self> {
        if on_metal() {
            #[cfg(target_os = "macos")]
            return MetalDevice::new(request).map(Self::Metal);
            #[cfg(not(target_os = "macos"))]
            panic!("native Metal is asked for off macOS");
        }
        VulkanDevice::new(request).map(Self::Vulkan)
    }

    /// Whether a swapchain made, or on Metal sized, after this call takes copies.
    fn set_swapchain_copies(&self, on: bool) {
        match self {
            Self::Vulkan(device) => device.set_swapchain_copies(on),
            #[cfg(target_os = "macos")]
            Self::Metal(device) => device.set_swapchain_copies(on),
        }
    }

    /// The native Metal device, for the switches only it has.
    #[cfg(target_os = "macos")]
    fn metal(&self) -> Option<&MetalDevice> {
        match self {
            Self::Metal(device) => Some(device),
            Self::Vulkan(_) => None,
        }
    }
}

impl Deref for Gpu {
    type Target = dyn Device;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Vulkan(device) => device,
            #[cfg(target_os = "macos")]
            Self::Metal(device) => device,
        }
    }
}

/// A sink that prints every message, as `cargo xtask gpu`'s judge reads them, and keeps
/// those that are not the case's expected one.
struct Sink {
    expected: Option<&'static str>,
    heard: AtomicUsize,
    others: Mutex<Vec<String>>,
}

impl Sink {
    fn new(expected: Option<&'static str>) -> Arc<Self> {
        Arc::new(Self { expected, heard: AtomicUsize::new(0), others: Mutex::new(Vec::new()) })
    }

    /// The expected message's count.
    fn heard(&self) -> usize {
        // Relaxed: read after the calls that send it have returned.
        self.heard.load(Ordering::Relaxed)
    }

    fn others(&self) -> Vec<String> {
        self.others.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl MessageSink for Sink {
    fn message(&self, message: &Message<'_>) {
        eprintln!("message: {message:?}");
        if self.expected.is_some_and(|expected| message.text.contains(expected)) {
            self.heard.fetch_add(1, Ordering::Relaxed);
        } else {
            self.others.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{message:?}"));
        }
    }
}

fn request(sink: &Arc<Sink>, window: Arc<dyn SurfaceSource>) -> DeviceRequest {
    DeviceRequest {
        adapter: std::env::var("LACTOSE_GPU_ADAPTER").ok(),
        surface: Some(window),
        heap_slots: HEAP_SLOTS_DEFAULT,
        samplers: SAMPLERS_DEFAULT,
        pipeline_cache: Vec::new(),
        messages: Arc::clone(sink) as _,
    }
}

/// The device on the pump's window, made in a main-lane call, or `None` where the driver
/// makes none on it, which the case prints as its skip. A device made with the window off
/// the main thread is refused first: the handles are lent there alone, and on macOS the
/// surface's layer is made there alone (row 210).
fn device_on_the_window(
    main: &Lane<MainThread>,
    sink: &Arc<Sink>,
    case: &str,
) -> Result<Option<Arc<Gpu>>> {
    let window = wait(main.run(|main| main.window()))?;
    let off_main = Gpu::new(request(sink, window.clone()));
    let refused = off_main.err().ok_or_else(|| failed("a device was made off the main thread"))?;
    println!("stage: off the main thread the device is refused: {:?}, {refused}", refused.kind());
    drop(window);
    let made = wait_within(
        PATIENCE,
        main.run({
            let sink = Arc::clone(sink);
            move |main| {
                let on = std::thread::current().name().map(str::to_owned);
                (Gpu::new(request(&sink, main.window())), on)
            }
        }),
    )?;
    match made {
        (Ok(device), on) => {
            let info = device.info();
            println!(
                "stage: the device was made in a main-lane call, on {on:?}: {} {}, present {:?}",
                info.adapter,
                info.driver,
                device.capabilities().queues.present
            );
            Ok(Some(Arc::new(device)))
        }
        (Err(error), _) if error.kind() == ErrorKind::Unsupported => {
            println!("{case}: skipped, {error}");
            Ok(None)
        }
        (Err(error), _) => Err(error),
    }
}

/// Whether the device's driver is MoltenVK, whose drawable row 182 is about.
fn moltenvk(device: &Gpu) -> bool {
    device.info().driver.contains("MoltenVK")
}

/// Drops the last of the device in a main-lane call, the shutdown's step 5 (`README.md`,
/// "Shutdown"), where its surface, and on macOS the layer, are dropped: a call made when the
/// swapchain and every encoder are gone, so that this drop is the last holder's.
fn drop_on_the_main_thread(main: &Lane<MainThread>, device: Arc<Gpu>) -> Result<()> {
    let device = Arc::into_inner(device).ok_or_else(|| failed("the device is still shared"))?;
    let on = wait_within(
        PATIENCE,
        main.run(move |_| {
            drop(device);
            std::thread::current().name().map(str::to_owned)
        }),
    )?;
    println!("stage: the device, its surface and its layer were dropped on {on:?}");
    Ok(())
}

/// The colour frame `frame` clears to, in steps of 1/255 so that an 8-bit format keeps it.
fn colour(frame: u64) -> [u8; 4] {
    [(frame * 37 % 256) as u8, (frame * 11 % 256) as u8, (255 - frame % 256) as u8, 255]
}

/// The bytes a target of `format` holds after a clear to `rgba`, or `None` for an sRGB
/// format, whose encoding the case does not reproduce.
fn texel(format: Format, rgba: [u8; 4]) -> Option<[u8; 4]> {
    match format {
        Format::Rgba8Unorm => Some(rgba),
        Format::Bgra8Unorm => Some([rgba[2], rgba[1], rgba[0], rgba[3]]),
        _ => None,
    }
}

fn on<S>(state: S, queue: QueueRole) -> StateOn<S> {
    StateOn { state, queue }
}

fn image_to(
    image: ImageHandle,
    from: StateOn<ImageState>,
    to: StateOn<ImageState>,
) -> ImageTransition {
    ImageTransition { image, range: ImageRange::FIRST, from, to }
}

fn buffer_to(
    buffer: BufferHandle,
    from: StateOn<BufferState>,
    to: StateOn<BufferState>,
) -> BufferTransition {
    BufferTransition { buffer, from, to }
}

fn clear(encoder: &mut dyn Encoder, image: ImageHandle, rgba: [u8; 4]) {
    let colour = [ColourAttachment {
        target: Target { image, mip: 0, layer: 0 },
        load: Load::Clear(rgba.map(|byte| f32::from(byte) / 255.0)),
        store: Store::Store,
        local_read: false,
    }];
    encoder.begin_render_pass(&RenderPass {
        label: "clear",
        colour: &colour,
        depth: None,
        reach: PassReach::NOTHING,
    });
    encoder.end_pass();
}

/// Records `clears` clears of `lag`, an image of [`LAG`] that `queue` alone uses.
fn lagging_clears(encoder: &mut dyn Encoder, lag: ImageHandle, queue: QueueRole, clears: u64) {
    for at in 0..clears {
        // The first transition, from `Undefined`, orders the first clear after the last use of
        // the image on the queue. Two passes that draw into one attachment have a transition
        // between them, which orders their writes (`lactose-rhi-api`'s README, "States").
        let from = if at == 0 { ImageState::Undefined } else { ImageState::ColourAttachment };
        encoder.transition_images(&[image_to(
            lag,
            on(from, queue),
            on(ImageState::ColourAttachment, queue),
        )]);
        clear(encoder, lag, colour(at));
    }
}

fn extent_of(size: PixelSize) -> Extent {
    Extent { width: size.width, height: size.height }
}

fn readback(device: &Gpu, label: &str) -> Result<BufferHandle> {
    device.create_buffer(&BufferDesc {
        label,
        size: u64::from(TARGET.width * TARGET.height * 4),
        usage: BufferUsage::COPY_SOURCE.union(BufferUsage::COPY_DESTINATION),
        memory: MemoryClass::Readback,
        sharing: Sharing::Exclusive,
    })
}

fn read(device: &Gpu, buffer: BufferHandle) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let size = u64::from(TARGET.width * TARGET.height * 4);
    device.read_buffer(buffer, 0, size, &mut |got| bytes.extend_from_slice(got))?;
    Ok(bytes)
}

// ---- The present thread's side ----

/// One frame for the present thread: its target, drawn on the graphics queue to the point
/// `number` of the frames' `drawn` timeline, which its present's submit signals on `shown`.
#[derive(Clone, Copy, Debug)]
struct Job {
    frame: u64,
    /// The submit's number, which only grows: a frame whose acquire gave nothing is drawn
    /// again under the next number.
    number: u64,
    slot: usize,
    target: ImageHandle,
    drawn: TimelineHandle,
    /// The target is exclusive and crosses by a release on the graphics queue and this
    /// acquire on the present queue.
    crossing: bool,
    /// The swapchain is made again as soon as this frame's present returns, with its
    /// presents still in flight: whether the reports of the swapchain it replaces are lost.
    rebuild_after: bool,
}

/// What one present call did.
#[derive(Clone, Copy, Debug)]
struct Call {
    frame: u64,
    started: Instant,
    /// How long the acquires took, the empty ones included, and how many gave nothing.
    acquire: Duration,
    nones: u32,
    /// How long `present` took, and what it gave, where the call presented.
    present: Option<(Duration, Presented, PresentId)>,
    ended: Instant,
}

impl Call {
    /// The longest single block of the present thread in this call.
    fn block(&self) -> Duration {
        self.acquire.max(self.present.map_or(Duration::ZERO, |(took, ..)| took))
    }
}

/// A rebuild of the swapchain the present thread made.
#[derive(Clone, Copy, Debug)]
struct Rebuild {
    frame: u64,
    why: &'static str,
    from: Extent,
    to: Extent,
    /// How many times `resize` was refused for a pending present first: each present
    /// fence it waits for, a failed present's included, signalled within its bound where
    /// this is zero.
    refused: u32,
}

impl Rebuild {
    fn describe(rebuilds: &[Self]) -> String {
        let each = rebuilds.iter().map(|rebuild| {
            let (from, to) = (rebuild.from, rebuild.to);
            format!(
                "before frame {} for {}, {}x{} to {}x{}, refused {} times first",
                rebuild.frame,
                rebuild.why,
                from.width,
                from.height,
                to.width,
                to.height,
                rebuild.refused
            )
        });
        format!("[{}]", each.collect::<Vec<_>>().join("; "))
    }
}

/// One display time as `display_times` gave it.
#[derive(Clone, Copy, Debug)]
struct Report {
    present: PresentId,
    shown: Instant,
    /// When the call that gave it returned.
    received: Instant,
}

/// A present taken, with the swapchain it was taken on, counted from one at each rebuild.
#[derive(Clone, Copy, Debug)]
struct Taken {
    present: PresentId,
    swapchain: u32,
    /// When its present call began and when `present` returned.
    started: Instant,
    returned: Instant,
}

/// What the present thread saw, handed back when it lets the swapchain go.
#[derive(Default, Debug)]
struct Record {
    calls: Vec<Call>,
    rebuilds: Vec<Rebuild>,
    taken: Vec<Taken>,
    reports: Vec<Report>,
    /// How long each `display_times` call took; `None` where it answered `false`.
    report_calls: Vec<Option<Duration>>,
    /// Readbacks compared: the swapchain image's against the target's.
    compared: u32,
}

/// One slot's buffers: the target read on the present queue, and the swapchain image's
/// rectangle the target was copied into, read back; the encoder of its last present, kept
/// until that present's point; and that present's job.
struct Readback {
    target: BufferHandle,
    image: BufferHandle,
    encoder: Option<Box<dyn Encoder>>,
    last: Option<Job>,
}

/// What the present thread holds.
struct Presenter {
    device: Arc<Gpu>,
    window: WindowReports,
    swapchain: Box<dyn Swapchain>,
    format: Format,
    shown: TimelineHandle,
    slots: Vec<Readback>,
    /// The point of the last present taken, which a rebuild waits for first.
    last_shown: u64,
    stale: bool,
    generation: u32,
    record: Record,
    /// The buffer `display_times` appends to, cleared and reused at each call.
    times: Vec<DisplayTime>,
}

/// What the present thread says of the swapchain it made.
#[derive(Debug)]
struct Made {
    on: Option<String>,
    format: Format,
    extent: Extent,
    images: u32,
    reports: bool,
}

impl Presenter {
    /// Makes the swapchain at the window's size, on the present thread.
    fn make(
        device: Arc<Gpu>,
        window: WindowReports,
        shown: TimelineHandle,
    ) -> Result<(Self, Made)> {
        let extent = extent_of(window.size());
        let mut swapchain = device.create_swapchain(&SwapchainDesc { extent })?;
        let made = Made {
            on: std::thread::current().name().map(str::to_owned),
            format: swapchain.format(),
            extent: swapchain.extent(),
            images: swapchain.image_count(),
            reports: swapchain.display_times(&mut Vec::new()),
        };
        let slots = (0..SLOTS)
            .map(|_| {
                Ok(Readback {
                    target: readback(&device, "target readback")?,
                    image: readback(&device, "image readback")?,
                    encoder: None,
                    last: None,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let presenter = Self {
            device,
            window,
            format: swapchain.format(),
            swapchain,
            shown,
            slots,
            last_shown: 0,
            stale: false,
            generation: 1,
            record: Record::default(),
            times: Vec::new(),
        };
        Ok((presenter, made))
    }

    /// Compares the slot's last readback, once its present's point is reached: the
    /// swapchain image's rectangle equals the target, and the target its frame's colour.
    fn compare(&mut self, slot: usize) -> Result<()> {
        let Some(job) = self.slots[slot].last.take() else { return Ok(()) };
        let point = TimelinePoint { timeline: self.shown, value: job.number };
        if !self.device.wait_timeline(point, PATIENCE)? {
            return Err(failed(format!("frame {}'s present did not complete", job.frame)));
        }
        self.slots[slot].encoder = None;
        let target = read(&self.device, self.slots[slot].target)?;
        let image = read(&self.device, self.slots[slot].image)?;
        assert_eq!(image, target, "frame {}: the swapchain image is not the target", job.frame);
        if let Some(texel) = texel(self.format, colour(job.frame)) {
            let expected: Vec<u8> = (0..TARGET.width * TARGET.height).flat_map(|_| texel).collect();
            assert_eq!(target, expected, "frame {}: the target's readback", job.frame);
        }
        self.record.compared += 1;
        Ok(())
    }

    /// Makes the swapchain again at the window's size, once the presents' points are
    /// reached; a refusal while a present is pending is retried.
    fn rebuild(&mut self, frame: u64, why: &'static str) -> Result<()> {
        let point = TimelinePoint { timeline: self.shown, value: self.last_shown };
        if !self.device.wait_timeline(point, PATIENCE)? {
            return Err(failed(format!("a rebuild: the present of {point:?} did not complete")));
        }
        // Every present's submit is complete: their encoders, which name the images the
        // rebuild destroys, are let go first, so that none outlives its image.
        for slot in &mut self.slots {
            slot.encoder = None;
        }
        let from = self.swapchain.extent();
        let size = self.window.size();
        let asked = if size.is_empty() { from } else { extent_of(size) };
        let asked = if asked.width == 0 || asked.height == 0 { TARGET } else { asked };
        let until = Instant::now() + PATIENCE;
        let mut refused = 0;
        loop {
            match self.swapchain.resize(asked) {
                Ok(()) => break,
                Err(error) if Rule::of(&error) == Some(Rule::Pending) && Instant::now() < until => {
                    eprintln!("a rebuild was refused, and is retried: {error}");
                    refused += 1;
                }
                Err(error) => return Err(error),
            }
        }
        self.stale = false;
        self.generation += 1;
        self.record.rebuilds.push(Rebuild {
            frame,
            why,
            from,
            to: self.swapchain.extent(),
            refused,
        });
        Ok(())
    }

    /// The next image, rebuilding once where the swapchain is stale; `None` where it is
    /// stale after the rebuild too.
    fn acquire(&mut self, frame: u64, nones: &mut u32) -> Result<Option<ImageHandle>> {
        let mut rebuilt = false;
        let until = Instant::now() + PATIENCE;
        loop {
            match self.swapchain.acquire()? {
                Acquired::Image(image) => return Ok(Some(image)),
                Acquired::None if Instant::now() < until => *nones += 1,
                Acquired::None => return Err(failed(format!("no image within {PATIENCE:?}"))),
                Acquired::Stale if rebuilt => return Ok(None),
                Acquired::Stale => {
                    self.rebuild(frame, "a stale acquire")?;
                    rebuilt = true;
                }
            }
        }
    }

    /// One frame: the slot's last readback compared, the swapchain rebuilt where it is stale
    /// or the window's size is not its extent, then the acquire and the present, whose
    /// submit copies the target into the image and reads both back, and the display times
    /// that arrived.
    fn frame(&mut self, job: Job) -> Result<Call> {
        self.compare(job.slot)?;
        let size = self.window.size();
        if self.stale {
            self.rebuild(job.frame, "a stale present")?;
        } else if !size.is_empty() && extent_of(size) != self.swapchain.extent() {
            self.rebuild(job.frame, "the window's size")?;
        }
        let started = Instant::now();
        let mut nones = 0;
        let image = self.acquire(job.frame, &mut nones)?;
        let acquire = started.elapsed();
        let Some(image) = image else {
            self.stale = true;
            let ended = Instant::now();
            let call = Call { frame: job.frame, started, acquire, nones, present: None, ended };
            self.record.calls.push(call);
            return Ok(call);
        };
        let slot = &self.slots[job.slot];
        let mut encoder = self.device.create_encoder(P, "present")?;
        encode(&mut *encoder, &job, slot, image, self.swapchain.extent());
        let drawn = TimelinePoint { timeline: job.drawn, value: job.number };
        let shown = TimelinePoint { timeline: self.shown, value: job.number };
        let mut encoders = [encoder];
        let before = Instant::now();
        let presented = self.swapchain.present(
            image,
            Submit { encoders: &mut encoders, waits: &[drawn], signals: &[shown] },
        )?;
        let returned = Instant::now();
        let id = self.swapchain.last_present().ok_or_else(|| failed("a present took no id"))?;
        let [encoder] = encoders;
        self.slots[job.slot].encoder = Some(encoder);
        self.slots[job.slot].last = Some(job);
        self.last_shown = job.number;
        self.stale = presented == Presented::Stale;
        self.record.taken.push(Taken {
            present: id,
            swapchain: self.generation,
            started,
            returned,
        });
        self.reports();
        if job.rebuild_after && !self.stale {
            // A swapchain made again with no wait for the display: its submits' points
            // first, as any rebuild, and no more.
            self.rebuild(job.frame + 1, "a rebuild right after a present")?;
        }
        let present = Some((returned - before, presented, id));
        let call =
            Call { frame: job.frame, started, acquire, nones, present, ended: Instant::now() };
        self.record.calls.push(call);
        Ok(call)
    }

    /// The display times that arrived, and how long the call took.
    fn reports(&mut self) {
        self.times.clear();
        let before = Instant::now();
        let reports = self.swapchain.display_times(&mut self.times);
        let received = Instant::now();
        self.record.report_calls.push(reports.then(|| received - before));
        for time in &self.times {
            self.record.reports.push(Report { present: time.present, shown: time.shown, received });
        }
    }

    /// Waits for the last present, compares every readback left, and drops the swapchain
    /// on the present thread.
    fn finish(mut self) -> Result<Record> {
        for slot in 0..SLOTS {
            self.compare(slot)?;
        }
        self.reports();
        // The last presents reach the display a few refreshes after their submits: their
        // reports are waited for, within a bound, where the device has a source.
        let last = self.record.taken.last().map(|taken| taken.present);
        let until = Instant::now() + Duration::from_secs(1);
        while self.record.report_calls.last().is_some_and(Option::is_some)
            && last.is_some_and(|last| !self.record.reports.iter().any(|r| r.present == last))
            && Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(5));
            self.reports();
        }
        // No encoder that names an image outlives the swapchain.
        for slot in &mut self.slots {
            slot.encoder = None;
        }
        drop(self.swapchain);
        Ok(self.record)
    }
}

/// The present's commands: the target crossed and read into the slot's first buffer, the
/// image cleared to a colour the target is not and the target's bytes copied into its
/// corner, that corner read into the slot's second buffer, and the image left in `Present`.
fn encode(encoder: &mut dyn Encoder, job: &Job, slot: &Readback, image: ImageHandle, at: Extent) {
    let rect = Rect { x: 0, y: 0, extent: TARGET };
    let region = [BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect }];
    if job.crossing {
        encoder.transition_images(&[image_to(
            job.target,
            on(ImageState::ColourAttachment, G),
            on(ImageState::CopySource, P),
        )]);
    }
    encoder.transition_buffers(&[
        buffer_to(slot.target, on(BufferState::Undefined, P), on(BufferState::CopyDestination, P)),
        buffer_to(slot.image, on(BufferState::Undefined, P), on(BufferState::CopyDestination, P)),
    ]);
    encoder.copy_image_to_buffer(job.target, slot.target, &region);
    encoder.transition_buffers(&[buffer_to(
        slot.target,
        on(BufferState::CopyDestination, P),
        on(BufferState::CopySource, P),
    )]);
    encoder.transition_images(&[image_to(
        image,
        on(ImageState::Undefined, P),
        on(ImageState::ColourAttachment, P),
    )]);
    // Each colour channel's top bit flipped, alpha kept: the corner reads back as the
    // target only through the copy into it.
    let [red, green, blue, alpha] = colour(job.frame);
    clear(encoder, image, [red ^ 0x80, green ^ 0x80, blue ^ 0x80, alpha]);
    encoder.transition_images(&[image_to(
        image,
        on(ImageState::ColourAttachment, P),
        on(ImageState::CopyDestination, P),
    )]);
    debug_assert!(at.width >= TARGET.width && at.height >= TARGET.height);
    encoder.copy_buffer_to_image(slot.target, image, &region);
    encoder.transition_images(&[image_to(
        image,
        on(ImageState::CopyDestination, P),
        on(ImageState::CopySource, P),
    )]);
    encoder.copy_image_to_buffer(image, slot.image, &region);
    encoder.transition_images(&[image_to(
        image,
        on(ImageState::CopySource, P),
        on(ImageState::Present, P),
    )]);
    encoder.transition_buffers(&[
        buffer_to(slot.target, on(BufferState::CopySource, P), on(BufferState::HostRead, P)),
        buffer_to(slot.image, on(BufferState::CopyDestination, P), on(BufferState::HostRead, P)),
    ]);
}

// ---- The frame's side ----

/// One target, and the encoder of its last graphics submit and what that submit's frame
/// waits for before the target is written again.
struct Slot {
    target: ImageHandle,
    encoder: Option<Box<dyn Encoder>>,
    /// The point after which the target is free: its present's, or where its frame was not
    /// presented, its graphics submit's.
    free: Option<TimelinePoint>,
}

/// The frames, drawn on the graphics queue by the thread that stands where the frame's
/// workers do, and handed to the present thread.
struct Frames {
    device: Arc<Gpu>,
    present: Lane<Option<Presenter>>,
    drawn: TimelineHandle,
    shown: TimelineHandle,
    crossing: bool,
    slots: Vec<Slot>,
    number: u64,
    /// The lagging writer's image (`LAG`).
    lag: ImageHandle,
}

impl Frames {
    /// The frames' objects, the swapchain made on the present thread, and what it says.
    fn new(
        device: &Arc<Gpu>,
        present: &Lane<Option<Presenter>>,
        window: WindowReports,
    ) -> Result<(Self, Made)> {
        let drawn = device.create_timeline(0)?;
        let shown = device.create_timeline(0)?;
        let made = wait_within(
            PATIENCE,
            present.run({
                let device = Arc::clone(device);
                move |state: &mut Option<Presenter>| {
                    let (presenter, made) = Presenter::make(device, window, shown)?;
                    *state = Some(presenter);
                    Ok::<_, lactose_core::Error>(made)
                }
            }),
        )??;
        // An exclusive target, which crosses by a release and an acquire where present has
        // a queue of its own: the shape the frame takes (`lactose-rhi-api`'s README).
        let sharing = Sharing::Exclusive;
        let crossing = device.capabilities().queues.present == QueuePath::Own;
        let slots = (0..SLOTS)
            .map(|_| {
                let target = device.create_image(&ImageDesc {
                    label: "offscreen",
                    format: made.format,
                    extent: TARGET,
                    mips: 1,
                    layers: 1,
                    usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
                    memory: ImageMemory::Own,
                    sharing,
                })?;
                Ok(Slot { target, encoder: None, free: None })
            })
            .collect::<Result<Vec<_>>>()?;
        let lag = device.create_image(&ImageDesc {
            label: "lagging writer",
            format: made.format,
            extent: LAG,
            mips: 1,
            layers: 1,
            usage: ImageUsage::COLOUR,
            memory: ImageMemory::Own,
            sharing,
        })?;
        let frames = Self {
            device: Arc::clone(device),
            present: present.clone(),
            drawn,
            shown,
            crossing,
            slots,
            number: 0,
            lag,
        };
        Ok((frames, made))
    }

    /// Draws frame `frame` into its slot's target on the graphics queue and returns its
    /// job, not yet handed to the present thread.
    fn draw(&mut self, frame: u64) -> Result<Job> {
        self.draw_then(frame, false)
    }

    /// As `draw`, the job asking for a rebuild right after its present where `rebuild_after`.
    fn draw_then(&mut self, frame: u64, rebuild_after: bool) -> Result<Job> {
        let at = (frame as usize) % SLOTS;
        if let Some(free) = self.slots[at].free.take()
            && !self.device.wait_timeline(free, PATIENCE)?
        {
            return Err(failed(format!("frame {frame}'s target was not freed by {free:?}")));
        }
        self.slots[at].encoder = None;
        self.number += 1;
        let target = self.slots[at].target;
        let mut encoder = self.device.create_encoder(G, "frame")?;
        lagging_clears(&mut *encoder, self.lag, G, LAG_CLEARS);
        encoder.transition_images(&[image_to(
            target,
            on(ImageState::Undefined, G),
            on(ImageState::ColourAttachment, G),
        )]);
        clear(&mut *encoder, target, colour(frame));
        encoder.transition_images(&[image_to(
            target,
            on(ImageState::ColourAttachment, G),
            on(ImageState::CopySource, P),
        )]);
        let drawn = TimelinePoint { timeline: self.drawn, value: self.number };
        let mut encoders = [encoder];
        self.device.submit(G, Submit { encoders: &mut encoders, waits: &[], signals: &[drawn] })?;
        let [encoder] = encoders;
        self.slots[at].encoder = Some(encoder);
        self.slots[at].free = Some(drawn);
        Ok(Job {
            frame,
            number: self.number,
            slot: at,
            target,
            drawn: self.drawn,
            crossing: self.crossing,
            rebuild_after,
        })
    }

    /// Hands a drawn frame to the present thread, and once its call returns, sets what the
    /// target waits for.
    fn present(&mut self, job: Job) -> Result<Call> {
        let call = wait_within(
            PATIENCE * 2,
            self.present.run(move |state: &mut Option<Presenter>| {
                state.as_mut().expect("the swapchain is made").frame(job)
            }),
        )??;
        self.settle(job, &call);
        Ok(call)
    }

    fn settle(&mut self, job: Job, call: &Call) {
        if call.present.is_some() {
            self.slots[job.slot].free =
                Some(TimelinePoint { timeline: self.shown, value: job.number });
        }
    }

    /// Frames until `count` are presented, from frame `first`; returns the next frame.
    fn run(&mut self, first: u64, count: u64) -> Result<u64> {
        self.run_then(first, count, false)
    }

    /// As `run`, each present followed by a rebuild where `rebuild_after`.
    fn run_then(&mut self, first: u64, count: u64, rebuild_after: bool) -> Result<u64> {
        let mut frame = first;
        let mut presented = 0;
        while presented < count {
            let job = self.draw_then(frame, rebuild_after)?;
            if self.present(job)?.present.is_some() {
                presented += 1;
                frame += 1;
            }
        }
        Ok(frame)
    }

    /// The present thread's record, its swapchain dropped there; then every target's
    /// last submit waited for and the frames' objects let go.
    fn finish(mut self) -> Result<Record> {
        let record = wait_within(
            PATIENCE,
            self.present.run(|state: &mut Option<Presenter>| {
                state.take().expect("the swapchain is made").finish()
            }),
        )??;
        for slot in &mut self.slots {
            if let Some(free) = slot.free.take()
                && !self.device.wait_timeline(free, PATIENCE)?
            {
                return Err(failed(format!("a target's last submit, {free:?}, never ended")));
            }
            slot.encoder = None;
        }
        Ok(record)
    }
}

/// Stops the present thread, its state already let go.
fn stop<S: Send + 'static>(thread: PresentThread<Option<S>>) -> Result<()> {
    let state = wait(thread.stop())?;
    if state.is_some() {
        return Err(failed("the present thread still held a swapchain"));
    }
    Ok(())
}

fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1e3
}

/// The `at`th of `values` in increasing order, `at` in [0, 1].
fn quantile(values: &mut [Duration], at: f64) -> Duration {
    values.sort_unstable();
    let index = ((values.len() - 1) as f64 * at).round() as usize;
    values[index]
}

// ---- The cases ----

/// Row 210 and the resize: the device is made in a main-lane call; the swapchain is made,
/// rebuilt at a resize and dropped on the present thread while the pump runs. A fixed number
/// of frames is presented across the resize, each target drawn on the graphics queue,
/// crossing to the present queue, copied into the swapchain image and read back from it,
/// equal; then one more frame whose swapchain is made again as soon as its present returns,
/// and a few after it. The display-time report is read after each present, and where the
/// device has a source each id is reported once and in order, at a time between its present
/// and its report, by a call within its bound, in a run whose presents are paced by the
/// swapchain's images; the reports of each replaced swapchain that never came are printed.
/// The window is first ordered in front of every other of its level, where `os` drives that:
/// the display takes nothing of a window that others cover, and native Metal then reports no
/// present. At least one present is reported; where none is, the case fails with three
/// readings of whether the window was occluded.
/// The device is dropped in a main-lane call, and nothing is sent to the sink.
pub(crate) fn a_swapchain_on_the_window_is_made_resized_and_dropped_on_the_present_thread()
-> Result<()> {
    const CASE: &str =
        "a_swapchain_on_the_window_is_made_resized_and_dropped_on_the_present_thread";
    /// Frames on each side of the resize.
    const FRAMES: u64 = 60;
    /// Frames after the rebuild made right after a present.
    const AFTER: u64 = 10;
    const PRESENTS: u64 = 2 * FRAMES + 1 + AFTER;
    /// The bound a `display_times` call returns within (`lactose-rhi-vulkan`'s README).
    const REPORT_BOUND: Duration = Duration::from_millis(5);
    let (main, pump) = event_pump(desc())?;
    let (present, thread) = present_thread(&ClientPlatform::new(), None::<Presenter>)?;
    pump_with(&main, pump, move |main| {
        let sink = Sink::new(None);
        let Some(device) = device_on_the_window(&main, &sink, CASE)? else {
            return stop(thread);
        };
        let reports = wait(main.run(|main| main.window().reports()))?;
        let (mut frames, made) = Frames::new(&device, &present, reports.clone())?;
        println!("stage: the swapchain was made on the present thread: {made:?}");
        assert_eq!(made.on.as_deref(), Some("present"));
        assert_eq!(made.extent, extent_of(reports.size()), "the swapchain is not the window's");
        assert!(made.images >= 2, "{} images", made.images);
        let front = wait(main.run(|main| os::order_out(&main.window(), false)))?;
        let occluded = || wait(main.run(|main| os::is_occluded(&main.window())));
        let next = frames.run(1, FRAMES)?;
        let mut readings = vec![occluded()?];
        println!("stage: {FRAMES} frames presented at {:?}", made.extent);
        let before = reports.size();
        let asked = PixelSize { width: before.width / 4 * 2, height: before.height / 4 * 2 };
        wait(main.run(move |main| main.request_size(asked)))?;
        poll_until(ANSWER, "the asked size reported", || reports.size() == asked);
        let next = frames.run(next, FRAMES)?;
        readings.push(occluded()?);
        let next = frames.run_then(next, 1, true)?;
        let last = frames.run(next, AFTER)?;
        readings.push(occluded()?);
        println!("stage: the window ordered to the front: {front}; read occluded: {readings:?}");
        let record = frames.finish()?;
        println!("stage: the swapchain was dropped on the present thread");
        stop(thread)?;
        drop_on_the_main_thread(&main, device)?;

        // The frames: a fixed number presented, every readback equal, a rebuild at the
        // resize to the window's new size and one right after a present.
        let taken = record.taken.len() as u64;
        let stale = record.calls.iter().filter(|call| {
            call.present.is_some_and(|(_, presented, _)| presented == Presented::Stale)
        });
        let stale = stale.count();
        println!(
            "stage: {taken} presents ({stale} stale) of frames 1 to {}, {} readbacks equal, \
             rebuilds {}",
            last - 1,
            record.compared,
            Rebuild::describe(&record.rebuilds)
        );
        assert_eq!(taken, PRESENTS, "every frame is presented once");
        assert_eq!(u64::from(record.compared), PRESENTS, "every frame is read back");
        let resized = record.rebuilds.iter().find(|rebuild| rebuild.to == extent_of(asked));
        assert!(resized.is_some(), "no rebuild to the window's new size");
        let right_after = record.rebuilds.iter().filter(|rebuild| rebuild.frame == 2 * FRAMES + 2);
        assert_eq!(right_after.count(), 1, "no rebuild right after a present");
        let ids: Vec<u64> = record.taken.iter().map(|taken| taken.present.0).collect();
        assert_eq!(ids, (1..=PRESENTS).collect::<Vec<_>>(), "the ids count up from one");

        // The presents wait for images. The frames are drawn and presented as fast as the
        // targets come free, and a target is free at its present's point, so the run goes
        // at the swapchain's pace: FIFO shows one image a refresh. An acquire may return at
        // once, as MoltenVK's does, whose semaphore it signals when an image is shown; the
        // wait is then the present's submit's, on the present queue.
        let mut apart: Vec<Duration> = record
            .taken
            .windows(2)
            .filter(|pair| pair[0].swapchain == pair[1].swapchain)
            .map(|pair| pair[1].returned - pair[0].returned)
            .collect();
        let mut acquires: Vec<Duration> = record.calls.iter().map(|call| call.acquire).collect();
        let apart_median = quantile(&mut apart, 0.5);
        println!(
            "stage: presents returned a median {:.2} ms apart; acquires took a median {:.2} ms, \
             the longest {:.2} ms",
            milliseconds(apart_median),
            milliseconds(quantile(&mut acquires, 0.5)),
            milliseconds(quantile(&mut acquires, 1.0)),
        );

        // The report.
        let answered = record.report_calls.iter().any(Option::is_some);
        assert_eq!(answered, made.reports, "the report's source changed after the creation");
        if !answered {
            println!("stage: the device has no display-time source: every call answered None");
        } else {
            report(&record, REPORT_BOUND, apart_median, &readings)?;
        }
        let others = sink.others();
        assert!(others.is_empty(), "messages: {others:?}");
        Ok(())
    })
}

/// The display-time report's checks and figures. `occluded` is what the window server said of
/// the window through the run, `None` where it is not read.
fn report(
    record: &Record,
    bound: Duration,
    apart: Duration,
    occluded: &[Option<bool>],
) -> Result<()> {
    assert!(record.report_calls.iter().all(Option::is_some), "a call answered None after Some");
    let mut calls: Vec<Duration> = record.report_calls.iter().flatten().copied().collect();
    let longest = *calls.iter().max().expect("a call");
    let median = quantile(&mut calls, 0.5);
    println!(
        "stage: {} display_times calls on the present thread, median {:.3} ms, longest {:.3} \
         ms, in a run whose presents were a median {:.2} ms apart",
        calls.len(),
        milliseconds(median),
        milliseconds(longest),
        milliseconds(apart)
    );
    assert!(longest <= bound, "a display_times call took {longest:?}, past {bound:?}");
    let ids: Vec<u64> = record.reports.iter().map(|report| report.present.0).collect();
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]), "reports out of order: {ids:?}");
    let mut delays = Vec::new();
    let mut lags = Vec::new();
    for report in &record.reports {
        let taken = record
            .taken
            .iter()
            .find(|taken| taken.present == report.present)
            .ok_or_else(|| failed(format!("a report of {:?}, never taken", report.present)))?;
        // The pairing of the two clocks is read within microseconds; a millisecond is far
        // past its error.
        let slack = Duration::from_millis(1);
        assert!(
            report.shown + slack >= taken.started && report.shown <= report.received + slack,
            "{:?} shown outside its present call and its report",
            report.present
        );
        delays.push(report.shown.saturating_duration_since(taken.returned));
        lags.push(report.received.saturating_duration_since(report.shown));
    }
    let reported: Vec<PresentId> = record.reports.iter().map(|report| report.present).collect();
    let missing: Vec<u64> = record
        .taken
        .iter()
        .filter(|taken| !reported.contains(&taken.present))
        .map(|taken| taken.present.0)
        .collect();
    println!(
        "stage: {} of {} presents reported once each and in order; not reported: {missing:?}",
        reported.len(),
        record.taken.len()
    );
    if !delays.is_empty() {
        println!(
            "stage: present's return to the time shown: median {:.2} ms, longest {:.2} ms; the \
             time shown to its report: median {:.2} ms, longest {:.2} ms",
            milliseconds(quantile(&mut delays, 0.5)),
            milliseconds(quantile(&mut delays, 1.0)),
            milliseconds(quantile(&mut lags, 0.5)),
            milliseconds(quantile(&mut lags, 1.0)),
        );
    }
    // The replaced swapchains: which of their presents' reports are lost.
    let replaced = record.taken.iter().map(|taken| taken.swapchain).max().unwrap_or(1);
    for swapchain in 1..replaced {
        let on: Vec<u64> = record
            .taken
            .iter()
            .filter(|taken| taken.swapchain == swapchain)
            .map(|taken| taken.present.0)
            .collect();
        let lost: Vec<u64> = on.iter().copied().filter(|id| missing.contains(id)).collect();
        println!(
            "stage: the replaced swapchain {swapchain}: presents {:?} to {:?}, not reported: \
             {lost:?}",
            on.first(),
            on.last()
        );
    }
    assert!(
        !record.reports.is_empty(),
        "no present was reported; the window read occluded: {occluded:?}. The display takes \
         nothing of a window that others cover, nor while the screen is locked or asleep, and \
         native Metal then reports no present: run the case where its window is seen"
    );
    Ok(())
}

/// The swapchain as a shipped build makes it: the device's copies turned off, so that its
/// images are colour attachments alone, which MoltenVK makes framebuffer-only. A present of
/// the first image acquired whose encoder copies it is refused as an image used outside its
/// usage, with nothing submitted, and the image is still the acquired one. Then frames are
/// presented, each image cleared to its frame's colour on the present queue and nothing read
/// back, none of them stale, and the swapchain is dropped on the present thread; nothing is
/// sent to the sink.
pub(crate) fn a_swapchain_without_copies_presents_on_the_window() -> Result<()> {
    const CASE: &str = "a_swapchain_without_copies_presents_on_the_window";
    const FRAMES: u64 = 36;
    let (main, pump) = event_pump(desc())?;
    let (present, thread) = present_thread(&ClientPlatform::new(), ())?;
    pump_with(&main, pump, move |main| {
        let sink = Sink::new(None);
        let Some(device) = device_on_the_window(&main, &sink, CASE)? else {
            return wait(thread.stop());
        };
        device.set_swapchain_copies(false);
        let reports = wait(main.run(|main| main.window().reports()))?;
        let extent = extent_of(reports.size());
        let shown = device.create_timeline(0)?;
        let copied = readback(&device, "copy readback")?;
        let (on, copy, presents, stale) = wait_within(
            PATIENCE * 2,
            present.run({
                let device = Arc::clone(&device);
                move |(): &mut ()| {
                    let (copy, presents, stale) =
                        cleared_frames(&device, extent, shown, copied, FRAMES)?;
                    let on = std::thread::current().name().map(str::to_owned);
                    Ok::<_, lactose_core::Error>((on, copy, presents, stale))
                }
            }),
        )??;
        let copy = copy.err().map(|error| (Rule::of(&error), error.to_string()));
        println!(
            "stage: the present that copies the first image answered {copy:?}; {presents} \
             presents ({stale} stale) of {FRAMES} frames at {extent:?}, cleared and not read \
             back, on {on:?}; the swapchain was dropped there"
        );
        wait(thread.stop())?;
        device.destroy_buffer(copied)?;
        drop_on_the_main_thread(&main, device)?;
        assert_eq!(on.as_deref(), Some("present"));
        let Some((rule, refusal)) = copy else {
            panic!("a present that copies an image without copies was taken");
        };
        assert_eq!(rule, Some(Rule::Usage), "{refusal}");
        assert!(refusal.contains("an image used outside its usage"), "{refusal}");
        assert_eq!(presents, FRAMES, "every frame is presented once");
        assert_eq!(stale, 0, "a present answered stale");
        let others = sink.others();
        assert!(others.is_empty(), "messages: {others:?}");
        Ok(())
    })
}

/// `frames` frames presented on a swapchain made at `extent`, each image cleared alone, on
/// the present thread; the swapchain is made again where an acquire or a present is stale.
/// Before the first frame, the first image acquired is presented with an encoder that copies
/// it into `copied` and does nothing else. What that present answered, the frames' presents,
/// and the stale ones among them.
fn cleared_frames(
    device: &Arc<Gpu>,
    extent: Extent,
    shown: TimelineHandle,
    copied: BufferHandle,
    frames: u64,
) -> Result<(Result<()>, u64, u64)> {
    let mut cleared = Cleared::make(device, extent, shown)?;
    let first = cleared.image()?;
    let mut encoder = device.create_encoder(P, "copy")?;
    let rect = Rect { x: 0, y: 0, extent: TARGET };
    let region = [BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect }];
    encoder.copy_image_to_buffer(first, copied, &region);
    let mut encoders = [encoder];
    let copy = cleared
        .swapchain
        .present(first, Submit { encoders: &mut encoders, waits: &[], signals: &[] })
        .map(drop);
    // Submitted only where the image takes copies; then the frames' last point, later on the
    // same queue, is reached after it.
    let [encoder] = encoders;
    cleared.kept.push(encoder);
    // A refused present leaves the image acquired; a present taken does not.
    let mut image = copy.is_err().then_some(first);
    let mut stale = 0;
    while cleared.presents < frames {
        let next = match image.take() {
            Some(image) => image,
            None => cleared.image()?,
        };
        if cleared.present(next)? == Presented::Stale {
            stale += 1;
            cleared.swapchain.resize(extent)?;
        }
    }
    let presents = cleared.presents;
    cleared.finish()?;
    Ok((copy, presents, stale))
}

/// A swapchain on the present thread whose frames are each an image cleared on the present
/// queue alone, and the encoders of its presents, kept until the last present's point.
struct Cleared {
    device: Arc<Gpu>,
    swapchain: Box<dyn Swapchain>,
    extent: Extent,
    /// The timeline whose point `n` the `n`th present signals.
    shown: TimelineHandle,
    presents: u64,
    kept: Vec<Box<dyn Encoder>>,
}

impl Cleared {
    fn make(device: &Arc<Gpu>, extent: Extent, shown: TimelineHandle) -> Result<Self> {
        let swapchain = device.create_swapchain(&SwapchainDesc { extent })?;
        let device = Arc::clone(device);
        Ok(Self { device, swapchain, extent, shown, presents: 0, kept: Vec::new() })
    }

    /// The next image, within [`PATIENCE`]: the swapchain is made again where it is stale.
    fn image(&mut self) -> Result<ImageHandle> {
        let until = Instant::now() + PATIENCE;
        loop {
            match self.swapchain.acquire()? {
                Acquired::Image(image) => return Ok(image),
                Acquired::None if Instant::now() < until => {}
                Acquired::None => return Err(failed(format!("no image within {PATIENCE:?}"))),
                Acquired::Stale => self.swapchain.resize(self.extent)?,
            }
        }
    }

    /// Presents `image` cleared to the next frame's colour, its submit signalling the next
    /// point of `shown`.
    fn present(&mut self, image: ImageHandle) -> Result<Presented> {
        let encoder = self.device.create_encoder(P, "present")?;
        self.present_after(image, encoder)
    }

    /// [`present`](Self::present), the clear recorded after what `encoder` holds.
    fn present_after(
        &mut self,
        image: ImageHandle,
        mut encoder: Box<dyn Encoder>,
    ) -> Result<Presented> {
        let frame = self.presents + 1;
        encoder.transition_images(&[image_to(
            image,
            on(ImageState::Undefined, P),
            on(ImageState::ColourAttachment, P),
        )]);
        clear(&mut *encoder, image, colour(frame));
        encoder.transition_images(&[image_to(
            image,
            on(ImageState::ColourAttachment, P),
            on(ImageState::Present, P),
        )]);
        let point = TimelinePoint { timeline: self.shown, value: frame };
        let mut encoders = [encoder];
        let presented = self
            .swapchain
            .present(image, Submit { encoders: &mut encoders, waits: &[], signals: &[point] })?;
        let [encoder] = encoders;
        self.kept.push(encoder);
        self.presents = frame;
        Ok(presented)
    }

    /// The next image presented and shown, its point waited for and its encoder let go.
    #[cfg(target_os = "macos")]
    fn present_and_wait(&mut self) -> Result<()> {
        let image = self.image()?;
        assert_eq!(self.present(image)?, Presented::Shown);
        let shown = TimelinePoint { timeline: self.shown, value: self.presents };
        if !self.device.wait_timeline(shown, PATIENCE)? {
            return Err(failed(format!("present {} did not complete", self.presents)));
        }
        self.kept.clear();
        Ok(())
    }

    /// The next image presented by an encoder that first clears `lag`, an image of [`LAG`],
    /// [`LAG_PRESENT_CLEARS`] times; returns the point its submit signals.
    #[cfg(target_os = "macos")]
    fn present_lagging(&mut self, lag: ImageHandle) -> Result<TimelinePoint> {
        let image = self.image()?;
        let mut encoder = self.device.create_encoder(P, "lagging present")?;
        lagging_clears(&mut *encoder, lag, P, LAG_PRESENT_CLEARS);
        assert_eq!(self.present_after(image, encoder)?, Presented::Shown);
        Ok(TimelinePoint { timeline: self.shown, value: self.presents })
    }

    /// Waits for the last present's point, then lets the encoders and the swapchain go.
    fn finish(self) -> Result<()> {
        let last = TimelinePoint { timeline: self.shown, value: self.presents };
        if self.presents > 0 && !self.device.wait_timeline(last, PATIENCE)? {
            return Err(failed("the last present did not complete"));
        }
        drop(self.kept);
        drop(self.swapchain);
        Ok(())
    }
}

/// Row 182: frames are presented to a minimised window, through the platform's own call,
/// for a few seconds, while the frame's workers draw targets the present thread does not
/// hold on the graphics queue, each job ending at its submit and each submit completing;
/// once the window is restored, a present is shown. Where the present thread recorded a
/// block of a second or more, which is what row 182 counts, MoltenVK has said that no
/// drawable could be acquired, a worker frame completed during the block, the present or the
/// next acquire was stale, and the swapchain was rebuilt before the present shown; under
/// another driver a block is printed with what followed it. Where no call blocked, the case
/// prints that minimising did not block the drawable, which leaves the row open: on the M1
/// under macOS 27.2.1 MoltenVK's drawable does not block.
pub(crate) fn a_minimised_window_is_presented_to_and_the_frame_goes_on() -> Result<()> {
    const CASE: &str = "a_minimised_window_is_presented_to_and_the_frame_goes_on";
    /// How long frames are presented while the window is minimised, at most: past this
    /// with no block, minimising does not block the drawable.
    const MINIMISED: Duration = Duration::from_secs(8);
    let (main, pump) = event_pump(desc())?;
    let (present, thread) = present_thread(&ClientPlatform::new(), None::<Presenter>)?;
    pump_with(&main, pump, move |main| {
        let sink = Sink::new(Some(NO_DRAWABLE));
        let Some(device) = device_on_the_window(&main, &sink, CASE)? else {
            return stop(thread);
        };
        let moltenvk = moltenvk(&device);
        let reports = wait(main.run(|main| main.window().reports()))?;
        let (mut frames, made) = Frames::new(&device, &present, reports.clone())?;
        println!("stage: the swapchain was made on the present thread: {made:?}");
        let mut frame = frames.run(1, 6)?;
        println!("stage: frames presented before the minimise");

        let executor = Executor::builder().platform(Arc::new(ClientPlatform::new())).build()?;
        let workers = Workers::new(&device, made.format)?;
        wait(main.run(|main| main.set_minimised(true)))?;
        poll_until(ANSWER, "a minimise reported", || {
            wait(main.run(|main| main.is_minimised())).ok().flatten() == Some(true)
        });
        println!("stage: the window is minimised, at {:?}", reports.size());
        let mut blocked = None;
        let mut stale = false;
        let minimised = Instant::now();
        let mut calls = 0;
        let mut worker_frames = 0;
        while minimised.elapsed() < MINIMISED {
            calls += 1;
            let job = frames.draw(frame)?;
            let pending = frames.present.run(move |state: &mut Option<Presenter>| {
                state.as_mut().expect("the swapchain is made").frame(job)
            });
            // The frame's workers draw while the present call is out.
            let (call, drawn) = workers.draw_while(&executor, pending)?;
            worker_frames += drawn.len();
            frames.settle(job, &call);
            let during: Vec<&Instant> =
                drawn.iter().filter(|at| **at > call.started && **at < call.ended).collect();
            // Every call that blocked, and one call in twenty, is printed.
            if call.block() >= BLOCK || calls % 20 == 1 || call.present.is_none() {
                println!(
                    "stage: frame {}'s call: acquire {:?} ({} empty), present {:?}, longest \
                 block {:?}; {} worker frames completed during it",
                    call.frame,
                    call.acquire,
                    call.nones,
                    call.present.map(|(took, presented, id)| (took, presented, id.0)),
                    call.block(),
                    during.len()
                );
            }
            if call.present.is_some() {
                frame += 1;
            }
            if call.block() >= BLOCK && blocked.is_none() {
                blocked = Some((call, during.len()));
            }
            stale |= call.present.is_none_or(|(_, presented, _)| presented == Presented::Stale);
            if stale {
                break;
            }
        }
        println!(
            "stage: while minimised, {calls} present calls and {worker_frames} worker frames in \
             {:?}: a block of a second or more {}, stale {stale}, MoltenVK's message heard {}",
            minimised.elapsed(),
            if blocked.is_some() { "recorded" } else { "not recorded" },
            sink.heard()
        );
        wait(main.run(|main| main.set_minimised(false)))?;
        poll_until(ANSWER, "a restore reported", || {
            wait(main.run(|main| main.is_minimised())).ok().flatten() == Some(false)
        });
        poll_until(ANSWER, "the size back", || !reports.size().is_empty());
        println!("stage: the window is restored, at {:?}", reports.size());
        let rebuilt_from = frames_rebuilds(&frames)?;
        let after = frames.run(frame, 3)?;
        let record = frames.finish()?;
        workers.finish()?;
        executor.shutdown();
        stop(thread)?;
        drop_on_the_main_thread(&main, device)?;

        let rebuilds = &record.rebuilds[rebuilt_from..];
        let shown_after = record.calls.iter().rev().take(3).all(|call| {
            call.present.is_some_and(|(_, presented, _)| presented == Presented::Shown)
        });
        println!(
            "stage: after the restore, frames {frame} to {}: rebuilds {}, the last three \
             presents shown: {shown_after}",
            after - 1,
            Rebuild::describe(rebuilds)
        );
        let others = sink.others();
        assert!(others.is_empty(), "messages: {others:?}");
        assert!(worker_frames >= 1, "no worker frame completed while the window was minimised");
        assert!(shown_after, "no present shown after the restore");
        let Some((call, during)) = blocked else {
            println!(
                "stage: minimising did not block the drawable{}: no present call took a second",
                if moltenvk { " under MoltenVK" } else { "" }
            );
            return Ok(());
        };
        assert!(during >= 1, "no worker frame completed while the present thread was blocked");
        println!(
            "stage: the present thread was blocked {:?}, and {during} worker frames completed",
            call.block()
        );
        if !moltenvk {
            return Ok(());
        }
        assert!(stale, "no stale present or acquire while minimised");
        assert!(sink.heard() >= 1, "MoltenVK did not say {NO_DRAWABLE:?}");
        assert!(
            rebuilds.iter().any(|rebuild| rebuild.why != "the window's size"),
            "no rebuild of the stale swapchain"
        );
        Ok(())
    })
}

/// A way the occluded window's case occludes the window, as `os` drives it.
#[derive(Clone, Copy, Debug)]
enum Occlusion {
    Minimised,
    OrderedOut,
    Covered,
}

impl Occlusion {
    /// Occludes the window this way, or ends it; false where `os` does not drive this way on
    /// this system. On the main thread.
    fn set(self, main: &mut MainThread, on: bool) -> bool {
        match self {
            Self::Minimised => {
                main.set_minimised(on);
                true
            }
            Self::OrderedOut => os::order_out(&main.window(), on),
            Self::Covered => os::cover(&main.window(), on),
        }
    }
}

/// Whether `holds` holds within `bound`, polled every 10 ms: for what the operating system
/// reports when it will, which a case prints and does not require.
fn within(bound: Duration, mut holds: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + bound;
    while !holds() {
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// Row 234: frames are presented to a window occluded each way `os` drives, for two seconds
/// a way, while the frame's workers draw on the graphics queue, each worker frame
/// completing; where a present call blocked a second or more, a worker frame completed
/// during the block. For each way the case prints whether the window was reported occluded,
/// its longest block and its worker frames, and once the window is shown again a present is
/// shown. A way `os` does not drive on this system is printed as such.
pub(crate) fn an_occluded_window_is_presented_to_and_the_frame_goes_on() -> Result<()> {
    const CASE: &str = "an_occluded_window_is_presented_to_and_the_frame_goes_on";
    /// How long frames are presented while the window is occluded, each way.
    const OCCLUDED: Duration = Duration::from_secs(2);
    /// The present calls after the window is shown again within which one is shown.
    const AFTER: usize = 10;
    let (main, pump) = event_pump(desc())?;
    let (present, thread) = present_thread(&ClientPlatform::new(), None::<Presenter>)?;
    pump_with(&main, pump, move |main| {
        let sink = Sink::new(Some(NO_DRAWABLE));
        let Some(device) = device_on_the_window(&main, &sink, CASE)? else {
            return stop(thread);
        };
        let reports = wait(main.run(|main| main.window().reports()))?;
        let (mut frames, made) = Frames::new(&device, &present, reports.clone())?;
        println!("stage: the swapchain was made on the present thread: {made:?}");
        let mut frame = frames.run(1, 6)?;
        let executor = Executor::builder().platform(Arc::new(ClientPlatform::new())).build()?;
        let workers = Workers::new(&device, made.format)?;
        let (mut blocked, mut not_blocked) = (Vec::new(), Vec::new());
        for way in [Occlusion::Minimised, Occlusion::OrderedOut, Occlusion::Covered] {
            if !wait(main.run(move |main| way.set(main, true)))? {
                println!("stage: {way:?}: not driven on this system");
                continue;
            }
            let occluded = |main: &Lane<MainThread>| {
                wait(main.run(|main| os::is_occluded(&main.window()))).ok().flatten()
            };
            let reported = within(ANSWER, || occluded(&main) == Some(true));
            let since = Instant::now();
            let (mut calls, mut worker_frames, mut longest) = (0, 0, Duration::ZERO);
            let mut during_blocks = None;
            while since.elapsed() < OCCLUDED {
                calls += 1;
                let job = frames.draw(frame)?;
                let pending = frames.present.run(move |state: &mut Option<Presenter>| {
                    state.as_mut().expect("the swapchain is made").frame(job)
                });
                let (call, drawn) = workers.draw_while(&executor, pending)?;
                worker_frames += drawn.len();
                frames.settle(job, &call);
                if call.present.is_some() {
                    frame += 1;
                }
                longest = longest.max(call.block());
                if call.block() >= BLOCK {
                    let during = drawn.iter().filter(|at| **at > call.started && **at < call.ended);
                    let during = during.count();
                    assert!(during >= 1, "{way:?}: no worker frame completed during a block");
                    *during_blocks.get_or_insert(0) += during;
                }
            }
            wait(main.run(move |main| way.set(main, false)))?;
            poll_until(ANSWER, "the window's size back", || !reports.size().is_empty());
            let shown_again = within(ANSWER, || occluded(&main) == Some(false));
            let mut shown = None;
            for _ in 0..AFTER {
                let job = frames.draw(frame)?;
                let call = frames.present(job)?;
                if let Some((_, presented, id)) = call.present {
                    frame += 1;
                    if presented == Presented::Shown {
                        shown = Some(id);
                        break;
                    }
                }
            }
            println!(
                "stage: {way:?}: reported occluded {reported}, then visible {shown_again}; \
                 {calls} present calls in {OCCLUDED:?}, the longest block {longest:?}, \
                 {worker_frames} worker frames ({during_blocks:?} during blocks of a second or \
                 more); after it, {shown:?} shown"
            );
            assert!(worker_frames >= 1, "{way:?}: no worker frame completed while occluded");
            assert!(shown.is_some(), "{way:?}: no present shown within {AFTER} calls after it");
            if longest >= BLOCK { &mut blocked } else { &mut not_blocked }.push(way);
        }
        println!(
            "stage: ways that blocked a present call a second or more: {blocked:?}; ways that \
             did not: {not_blocked:?}; MoltenVK's message heard {}",
            sink.heard()
        );
        frames.finish()?;
        workers.finish()?;
        executor.shutdown();
        stop(thread)?;
        drop_on_the_main_thread(&main, device)?;
        let others = sink.others();
        assert!(others.is_empty(), "messages: {others:?}");
        Ok(())
    })
}

/// Row 182 on native Metal: an acquire held where it waits. The `swapchain-copies` feature's
/// hook holds the present thread inside `acquire` just before `nextDrawable`, where the layer
/// makes it wait for a drawable, while a main-lane call answers and the frame's workers submit
/// frames on the graphics queue, each completing within the window tests' bound; then the
/// acquire is let go, gives an image, and its present is shown. The layer cannot be made to
/// wait out `nextDrawable`'s bound on demand: on the M1 it vends drawables past its cap, held
/// or not (the README's "The swapchain"), so the hook stands where the wait would.
#[cfg(target_os = "macos")]
pub(crate) fn an_acquire_held_where_it_waits_holds_no_lock_and_the_frame_goes_on() -> Result<()> {
    const CASE: &str = "an_acquire_held_where_it_waits_holds_no_lock_and_the_frame_goes_on";
    /// The worker frames that complete while the acquire is held.
    const FRAMES: usize = 3;
    let (main, pump) = event_pump(desc())?;
    let (present, thread) = present_thread(&ClientPlatform::new(), None::<Cleared>)?;
    pump_with(&main, pump, move |main| {
        if !on_metal() {
            println!("{CASE}: skipped, the hook inside an acquire is native Metal's");
            return stop(thread);
        }
        let sink = Sink::new(None);
        let Some(device) = device_on_the_window(&main, &sink, CASE)? else {
            return stop(thread);
        };
        let metal = device.metal().expect("a native Metal device");
        let extent = extent_of(wait(main.run(|main| main.window().size()))?);
        let shown = device.create_timeline(0)?;
        let format = wait_within(
            PATIENCE,
            present.run({
                let device = Arc::clone(&device);
                move |state: &mut Option<Cleared>| {
                    let mut cleared = Cleared::make(&device, extent, shown)?;
                    let image = cleared.image()?;
                    cleared.present(image)?;
                    let format = cleared.swapchain.format();
                    *state = Some(cleared);
                    Ok::<_, lactose_core::Error>(format)
                }
            }),
        )??;
        let executor = Executor::builder().platform(Arc::new(ClientPlatform::new())).build()?;
        let workers = Workers::new(&device, format)?;
        let (entered, entering) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let released = Mutex::new(released);
        metal.set_acquire_hook(Some(Arc::new(move || {
            let _ = entered.send(());
            let released = released.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = released.recv_timeout(PATIENCE);
        })));
        let presenting = present.run(|state: &mut Option<Cleared>| {
            let cleared = state.as_mut().expect("the swapchain is made");
            let image = cleared.image();
            let acquired = Instant::now();
            (image.and_then(|image| cleared.present(image)), acquired)
        });
        entering
            .recv_timeout(PATIENCE)
            .map_err(|_| failed("the acquire never reached its hook"))?;
        metal.set_acquire_hook(None);
        let held = Instant::now();
        let size = wait(main.run(|main| main.window().size()))?;
        let answered = Instant::now();
        let drawn = (0..FRAMES).map(|_| workers.draw(&executor)).collect::<Result<Vec<_>>>()?;
        let last = *drawn.last().expect("a frame");
        release.send(()).map_err(|_| failed("the hook ended unreleased"))?;
        let (presented, acquired) = wait_within(PATIENCE, presenting)?;
        println!(
            "stage: while an acquire was held where it waits, a main-lane call ({size:?}) \
             answered in {:?} and {FRAMES} worker frames completed on the graphics queue in \
             {:?}; the acquire, let go, gave an image whose present was {presented:?}",
            answered - held,
            last - held
        );
        assert!(last < acquired, "the acquire returned before the worker frames completed");
        assert_eq!(presented?, Presented::Shown);
        wait_within(
            PATIENCE,
            present.run(|state: &mut Option<Cleared>| {
                state.take().expect("the swapchain is made").finish()
            }),
        )??;
        workers.finish()?;
        executor.shutdown();
        stop(thread)?;
        drop_on_the_main_thread(&main, device)?;
        let others = sink.others();
        assert!(others.is_empty(), "messages: {others:?}");
        Ok(())
    })
}

/// The present role's own queue on native Metal (decision 5.17's present queue): a present
/// held inside `present`, by the `swapchain-copies` feature's hook, with its queue's lock
/// taken and before its commits, while the frame's workers submit frames on the graphics
/// queue, each completing within the window tests' bound; then the present is let go and is
/// shown.
#[cfg(target_os = "macos")]
pub(crate) fn a_present_that_holds_its_queue_lets_frame_submits_complete() -> Result<()> {
    const CASE: &str = "a_present_that_holds_its_queue_lets_frame_submits_complete";
    /// The worker frames that complete while the present is held.
    const FRAMES: usize = 3;
    let (main, pump) = event_pump(desc())?;
    let (present, thread) = present_thread(&ClientPlatform::new(), None::<Cleared>)?;
    pump_with(&main, pump, move |main| {
        if !on_metal() {
            println!("{CASE}: skipped, the hook inside a present is native Metal's");
            return stop(thread);
        }
        let sink = Sink::new(None);
        let Some(device) = device_on_the_window(&main, &sink, CASE)? else {
            return stop(thread);
        };
        let metal = device.metal().expect("a native Metal device");
        let extent = extent_of(wait(main.run(|main| main.window().size()))?);
        let shown = device.create_timeline(0)?;
        let format = wait_within(
            PATIENCE,
            present.run({
                let device = Arc::clone(&device);
                move |state: &mut Option<Cleared>| {
                    let cleared = Cleared::make(&device, extent, shown)?;
                    let format = cleared.swapchain.format();
                    *state = Some(cleared);
                    Ok::<_, lactose_core::Error>(format)
                }
            }),
        )??;
        let executor = Executor::builder().platform(Arc::new(ClientPlatform::new())).build()?;
        let workers = Workers::new(&device, format)?;
        let (entered, entering) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let released = Mutex::new(released);
        metal.set_present_hook(Some(Arc::new(move || {
            let _ = entered.send(());
            let released = released.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = released.recv_timeout(PATIENCE);
        })));
        let presenting = present.run(|state: &mut Option<Cleared>| {
            let cleared = state.as_mut().expect("the swapchain is made");
            let presented = cleared.image().and_then(|image| cleared.present(image));
            (presented, Instant::now())
        });
        entering
            .recv_timeout(PATIENCE)
            .map_err(|_| failed("the present never reached its hook"))?;
        metal.set_present_hook(None);
        let held = Instant::now();
        let drawn = (0..FRAMES).map(|_| workers.draw(&executor)).collect::<Result<Vec<_>>>()?;
        let last = *drawn.last().expect("a frame");
        release.send(()).map_err(|_| failed("the hook ended unreleased"))?;
        let (presented, returned) = wait_within(PATIENCE, presenting)?;
        println!(
            "stage: while a present held its queue, {FRAMES} worker frames completed on the \
             graphics queue in {:?}; the present, let go, returned {presented:?}",
            last - held
        );
        assert!(last < returned, "the present returned before the worker frames completed");
        assert_eq!(presented?, Presented::Shown);
        wait_within(
            PATIENCE,
            present.run(|state: &mut Option<Cleared>| {
                state.take().expect("the swapchain is made").finish()
            }),
        )??;
        workers.finish()?;
        executor.shutdown();
        stop(thread)?;
        drop_on_the_main_thread(&main, device)?;
        let others = sink.others();
        assert!(others.is_empty(), "messages: {others:?}");
        Ok(())
    })
}

/// Row 210 on native Metal: the last of the device dropped off the main thread while a
/// main-lane call holds the main thread leaves its layer in the window's view until that call
/// returns; then the layer leaves the view, on the main thread, where `detach` sends it.
#[cfg(target_os = "macos")]
pub(crate) fn a_device_dropped_off_the_main_thread_detaches_its_layer_there() -> Result<()> {
    const CASE: &str = "a_device_dropped_off_the_main_thread_detaches_its_layer_there";
    let (main, pump) = event_pump(desc())?;
    pump_with(&main, pump, move |main| {
        if !on_metal() {
            println!("{CASE}: skipped, the layer is native Metal's");
            return Ok(());
        }
        let sink = Sink::new(None);
        let Some(device) = device_on_the_window(&main, &sink, CASE)? else {
            return Ok(());
        };
        let layers = wait(main.run(|main| os::metal_layers(&main.window())))?;
        assert_eq!(layers, 1, "the view holds {layers} Metal layers, not the device's one");
        let device = Arc::into_inner(device).ok_or_else(|| failed("the device is still shared"))?;
        let (entered, entering) = std::sync::mpsc::channel();
        let (dropped, drop_done) = std::sync::mpsc::channel::<()>();
        let holding = main.run(move |main| {
            let _ = entered.send(());
            let _ = drop_done.recv_timeout(crate::BOUND);
            let on = std::thread::current().name().map(str::to_owned);
            (os::metal_layers(&main.window()), on)
        });
        entering
            .recv_timeout(crate::BOUND)
            .map_err(|_| failed("the main-lane call never began"))?;
        let off = std::thread::current().name().map(str::to_owned);
        drop(device);
        dropped.send(()).map_err(|_| failed("the main-lane call ended unreleased"))?;
        let (held, on) = wait(holding)?;
        println!(
            "stage: the device was dropped on {off:?} while a main-lane call held {on:?}, \
             whose view then held {held} Metal layers"
        );
        assert_eq!(held, 1, "the layer left the view off the main thread");
        poll_until(ANSWER, "the layer removed on the main thread", || {
            wait(main.run(|main| os::metal_layers(&main.window()))).ok() == Some(0)
        });
        println!("stage: the layer left the view once the main thread ran its queue");
        let others = sink.others();
        assert!(others.is_empty(), "messages: {others:?}");
        Ok(())
    })
}

/// Loses `device` by the GPU's watchdog through a graphics submit gated on a point nothing
/// signals, and returns the instant of that submit. With `behind`, a submit of no encoders is
/// committed after it on its queue: its command buffer waits for the queue's event, which the
/// failed one never signals, so it is unended when the loss is seen, until the watchdog fails
/// it too.
#[cfg(target_os = "macos")]
fn lose(device: &Gpu, behind: bool) -> Result<Instant> {
    let point = |timeline| TimelinePoint { timeline, value: 1 };
    let gate = point(device.create_timeline(0)?);
    let done = point(device.create_timeline(0)?);
    let start = Instant::now();
    device.submit(G, Submit { encoders: &mut [], waits: &[gate], signals: &[done] })?;
    if behind {
        let after = point(device.create_timeline(0)?);
        device.submit(G, Submit { encoders: &mut [], waits: &[], signals: &[after] })?;
    }
    let waited = device.wait_timeline(done, PATIENCE);
    assert!(device.is_lost(), "the watchdog loses the device: the wait returned {waited:?}");
    Ok(start)
}

/// The recovery's main-lane order on a real window, on native Metal (D179, D183): a device on
/// the window, which has presented and whose every present has completed, is lost by the GPU's
/// watchdog through one gated submit with nothing behind it; one main-lane call drops its
/// swapchain and its last reference, after which the window's strong count is what it was
/// before the first device was made and the view holds no Metal layer, and then makes a new
/// device on the same window and its swapchain, one layer in the view; and a present on the
/// new swapchain is `Shown`. The lost device's one unended command buffer is the gated one,
/// which the watchdog ends, so its drop leaks nothing, and its layer is released too, once the
/// new device's is in the view; `a_lost_device_that_leaks_lets_the_window_go` is the case of a
/// drop that leaks, whose layer stays.
#[cfg(target_os = "macos")]
pub(crate) fn a_device_lost_on_the_window_is_made_again_on_it_and_presents() -> Result<()> {
    const CASE: &str = "a_device_lost_on_the_window_is_made_again_on_it_and_presents";
    let (main, pump) = event_pump(desc())?;
    pump_with(&main, pump, move |main| {
        if !on_metal() {
            println!(
                "{CASE}: skipped, the watchdog's loss is native Metal's here, and Vulkan's suite \
                 loses no device"
            );
            return Ok(());
        }
        let held = || wait(main.run(|main| Arc::strong_count(&main.window())));
        let before = held()?;
        let sink = Sink::new(None);
        let Some(device) = device_on_the_window(&main, &sink, CASE)? else {
            return Ok(());
        };
        let holding = held()?;
        assert!(holding > before, "the device holds the window: {before}, then {holding}");
        let extent = extent_of(wait(main.run(|main| main.window().size()))?);
        let mut cleared = Cleared::make(&device, extent, device.create_timeline(0)?)?;
        let image = cleared.image()?;
        assert_eq!(cleared.present(image)?, Presented::Shown, "the first device presents");
        let shown = TimelinePoint { timeline: cleared.shown, value: cleared.presents };
        if !device.wait_timeline(shown, PATIENCE)? {
            return Err(failed("the first device's present did not complete"));
        }
        let Cleared { swapchain, kept, device: clone, .. } = cleared;
        drop((kept, clone));

        wait(main.run(|main| os::watch_layers(&main.window())))?;
        let lost = lose(&device, false)?.elapsed();
        println!("stage: the watchdog lost the device {lost:?} after the gated submit");

        let device = Arc::into_inner(device).ok_or_else(|| failed("the device is still shared"))?;
        let made = wait_within(
            PATIENCE,
            main.run({
                let sink = Arc::clone(&sink);
                move |main| {
                    drop(swapchain);
                    drop(device);
                    let window = main.window();
                    let let_go = (Arc::strong_count(&window), os::metal_layers(&window));
                    drop(window);
                    let made = Gpu::new(request(&sink, main.window())).and_then(|device| {
                        let swapchain = device.create_swapchain(&SwapchainDesc { extent })?;
                        Ok((device, swapchain))
                    });
                    (let_go, made, os::metal_layers(&main.window()))
                }
            }),
        )?;
        let ((count, layers), made, layered) = made;
        println!(
            "stage: in one main-lane call the lost device let the window go ({count} strong \
             references, {before} before the first device, {layers} Metal layers), and a new \
             device and its swapchain were made ({layered} Metal layers)"
        );
        assert_eq!(count, before, "the lost device's drop let the window go");
        assert_eq!(layers, 0, "the lost device's layer left the view on the main thread");
        assert_eq!(layered, 1, "the new device's layer is in the view");
        // Core Animation may keep it until a transaction is committed.
        poll_until(ANSWER, "the lost device's layer released", || {
            watched_layers(&main).is_ok_and(|layers| layers.metal.is_none())
        });
        let (device, swapchain) = made?;
        let device = Arc::new(device);
        let shown = device.create_timeline(0)?;
        let mut cleared = Cleared {
            device: Arc::clone(&device),
            swapchain,
            extent,
            shown,
            presents: 0,
            kept: Vec::new(),
        };
        let image = cleared.image()?;
        let presented = cleared.present(image)?;
        println!("stage: a present on the new device's swapchain was {presented:?}");
        assert_eq!(presented, Presented::Shown);
        cleared.finish()?;
        drop_on_the_main_thread(&main, device)?;
        let others = sink.others();
        assert!(others.is_empty(), "messages: {others:?}");
        Ok(())
    })
}

/// The strong count of the window's `Arc`, this read's own among them, and how many Metal
/// layers its view holds.
#[cfg(target_os = "macos")]
fn window_held(main: &MainThread) -> (usize, usize) {
    let window = main.window();
    (Arc::strong_count(&window), os::metal_layers(&window))
}

/// The bounds' sizes, now, of the layers `os::watch_layers` was given.
#[cfg(target_os = "macos")]
fn watched_layers(main: &Lane<MainThread>) -> Result<os::Layers<Option<(f64, f64)>>> {
    wait(main.run(|_| os::watched_layers()))?.ok_or_else(|| failed("no layer is watched"))
}

/// Pumps while `body` drives, and once it has let go of everything it made, asks the pump to
/// exit and gives it [`crate::BOUND`] to return by itself, which it does once nothing holds
/// the window. `body` returns what it found wrong; all of it is said at once, with a pump that
/// did not return, since a window kept shows in each. It watches the layer of the device that
/// leaks and the view's own (`os::watch_layers`): with the window closed the view's own goes,
/// under its observer, and the leaked one stays.
#[cfg(target_os = "macos")]
fn lets_the_window_go(
    body: impl FnOnce(&Lane<MainThread>) -> Result<Vec<String>> + Send + 'static,
) -> Result<()> {
    let (main, pump) = event_pump(desc())?;
    let returned = Arc::new(AtomicBool::new(false));
    let driver = drive(&main, {
        let returned = Arc::clone(&returned);
        move |main| {
            let mut wrong = body(&main)?;
            drop(main.run(MainThread::exit));
            let asked = Instant::now();
            if within(crate::BOUND, || returned.load(Ordering::SeqCst)) {
                println!("stage: the pump had returned {:?} after its exit", asked.elapsed());
            } else {
                wrong.push(format!("the pump had not returned {:?} after its exit", crate::BOUND));
            }
            if wrong.is_empty() {
                return Ok(());
            }
            eprintln!("the drop that leaks: {}", wrong.join("; "));
            // The main thread may be inside a pump that waits for a window something keeps, so
            // the case ends here.
            std::process::exit(101)
        }
    })?;
    println!("stage: pumping");
    let pumped = pump.run();
    returned.store(true, Ordering::SeqCst);
    let checked = driver.finish();
    pumped?;
    checked?;
    if os::watched_layers().is_some() {
        let view = || os::watched_layers().and_then(|layers| layers.view);
        let closed = Instant::now();
        let gone = within(ANSWER, || view().is_none());
        println!(
            "stage: {:?} after the pump returned the view's own layer had gone: {gone}",
            closed.elapsed()
        );
        assert!(gone, "the view's own layer is alive {ANSWER:?} after the window's close");
        let leaked = os::watched_layers().and_then(|layers| layers.metal);
        assert!(leaked.is_some(), "the leaked layer went at the window's close");
    }
    println!("stage: the pump returned");
    Ok(())
}

/// A lost device whose last drop leaks lets its window go (D195), on native Metal: as
/// `a_device_lost_on_the_window_is_made_again_on_it_and_presents`, but with a submit left
/// unended behind the one the watchdog failed, so that the drop leaks the device. In the one
/// main-lane call the window's strong count is what it was before the first device and the
/// view holds no Metal layer after the drop, and one after the new device's making. The new
/// device then presents, across a resize of the window, until six and a half seconds past the
/// loss, by when the watchdog has ended the submit left behind; the end is out of this case's
/// sight, and `lactose-rhi-metal`'s `a_lost_device_that_leaks_lets_its_surface_go` reads it.
/// The lost device's layer, out of the view, is alive to the last, and takes the view's new
/// bounds at the resize, as `raw-window-metal`'s observer of the view's layer sets them. Once
/// the new device is dropped the pump returns by itself.
#[cfg(target_os = "macos")]
pub(crate) fn a_lost_device_that_leaks_lets_the_window_go() -> Result<()> {
    const CASE: &str = "a_lost_device_that_leaks_lets_the_window_go";
    /// How long past the loss the new device presents.
    const PAST: Duration = Duration::from_millis(6500);
    if !on_metal() {
        println!("{CASE}: skipped, the watchdog's loss is native Metal's here");
        return Ok(());
    }
    lets_the_window_go(|main| {
        let (before, _) = wait(main.run(|main| window_held(main)))?;
        let sink = Sink::new(None);
        let Some(device) = device_on_the_window(main, &sink, CASE)? else {
            return Ok(Vec::new());
        };
        let reports = wait(main.run(|main| main.window().reports()))?;
        let extent = extent_of(reports.size());
        let mut cleared = Cleared::make(&device, extent, device.create_timeline(0)?)?;
        cleared.present_and_wait()?;
        let Cleared { swapchain, kept, device: clone, .. } = cleared;
        drop((kept, clone));
        wait(main.run(|main| os::watch_layers(&main.window())))?;
        let submitted = lose(&device, true)?;
        let lost = Instant::now();
        println!("stage: the watchdog lost the device {:?} after its submit", lost - submitted);

        let device = Arc::into_inner(device).ok_or_else(|| failed("the device is still shared"))?;
        let ((count, layers), made, (_, layered)) = wait_within(
            PATIENCE,
            main.run({
                let sink = Arc::clone(&sink);
                move |main| {
                    drop(swapchain);
                    drop(device);
                    let let_go = window_held(main);
                    let made = Gpu::new(request(&sink, main.window())).and_then(|device| {
                        let swapchain = device.create_swapchain(&SwapchainDesc { extent })?;
                        Ok((device, swapchain))
                    });
                    (let_go, made, window_held(main))
                }
            }),
        )?;
        println!(
            "stage: after the lost device's drop the window had {count} strong references, \
             {before} before the first device, and its view {layers} Metal layers, then \
             {layered} with the new device's"
        );
        let mut wrong = Vec::new();
        if count != before {
            wrong.push(format!("{count} strong references after the drop, not {before}"));
        }
        if layers != 0 {
            wrong.push(format!("{layers} Metal layers in the view after the drop, not 0"));
        }
        if layered != 1 {
            wrong.push(format!("{layered} Metal layers with the new device's, not 1"));
        }

        let (device, swapchain) = made?;
        let device = Arc::new(device);
        let shown = device.create_timeline(0)?;
        let mut cleared = Cleared {
            device: Arc::clone(&device),
            swapchain,
            extent,
            shown,
            presents: 0,
            kept: Vec::new(),
        };
        while lost.elapsed() < PAST / 2 {
            cleared.present_and_wait()?;
        }
        let sized = watched_layers(main)?;
        let size = reports.size();
        let asked = PixelSize { width: size.width / 4 * 2, height: size.height / 4 * 2 };
        wait(main.run(move |main| main.request_size(asked)))?;
        poll_until(ANSWER, "the asked size reported", || reports.size() == asked);
        let resized = watched_layers(main)?;
        println!("stage: the watched layers' bounds were {sized:?}, then {resized:?}");
        if resized.metal.is_none() {
            wrong.push("its layer went with it".to_owned());
        } else if resized.metal != resized.view || resized.view == sized.view {
            wrong.push(format!("its layer did not follow the view's: {sized:?}, {resized:?}"));
        }
        cleared.extent = extent_of(asked);
        cleared.swapchain.resize(cleared.extent)?;
        while lost.elapsed() < PAST {
            cleared.present_and_wait()?;
        }
        if watched_layers(main)?.metal.is_none() {
            wrong.push("its layer had gone past the watchdog's end".to_owned());
        }
        println!(
            "stage: the new device presented {} frames, each shown, across a resize to {asked:?}, \
             until {:?} after the loss",
            cleared.presents,
            lost.elapsed()
        );
        cleared.finish()?;
        drop_on_the_main_thread(main, device)?;
        let others = sink.others();
        assert!(others.is_empty(), "messages: {others:?}");
        Ok(wrong)
    })
}

/// A device dropped on a thread that unwinds a panic with submits pending leaks, and lets its
/// window go (D195), on native Metal: a present whose encoder lags is on the GPU, its drawable
/// with it, and a graphics submit made behind it, gated on a point nothing signals, is pending
/// at the drop, whether or not the present has ended by then, so that the drop leaks. The thread
/// is not the main one, so the layer leaves the view through the main queue; the window's strong
/// count is then what it was before the device. The window is resized at once, while the
/// present's command buffer may still keep the drawable; the pump runs until that has ended, on
/// a layer that is alive then, and then returns by itself. That the present was unended when the
/// layer left is the times' to say, and on a slow machine it may not have been: the case prints
/// so and passes. `lactose-rhi-metal`'s `an_unended_present_keeps_its_drawable_and_not_its_layer`
/// is what shows what such a present keeps.
#[cfg(target_os = "macos")]
pub(crate) fn a_device_dropped_while_its_thread_unwinds_lets_the_window_go() -> Result<()> {
    const CASE: &str = "a_device_dropped_while_its_thread_unwinds_lets_the_window_go";
    const PANIC: &str = "the device's thread unwinds, on purpose";
    if !on_metal() {
        println!("{CASE}: skipped, the leak while unwinding is native Metal's here");
        return Ok(());
    }
    lets_the_window_go(|main| {
        let (before, _) = wait(main.run(|main| window_held(main)))?;
        let sink = Sink::new(None);
        let Some(device) = device_on_the_window(main, &sink, CASE)? else {
            return Ok(Vec::new());
        };
        let reports = wait(main.run(|main| main.window().reports()))?;
        let extent = extent_of(reports.size());
        let mut cleared = Cleared::make(&device, extent, device.create_timeline(0)?)?;
        cleared.present_and_wait()?;
        let lag = device.create_image(&ImageDesc {
            label: "lagging present",
            format: cleared.swapchain.format(),
            extent: LAG,
            mips: 1,
            layers: 1,
            usage: ImageUsage::COLOUR,
            memory: ImageMemory::Own,
            sharing: Sharing::Exclusive,
        })?;
        // The lag's length from the present's commit, by a present that is waited for.
        let shown = cleared.present_lagging(lag)?;
        let committed = Instant::now();
        assert!(device.wait_timeline(shown, PATIENCE)?, "the first lagging present completes");
        let lagged = committed.elapsed();

        wait(main.run(|main| os::watch_layers(&main.window())))?;
        let shown = cleared.present_lagging(lag)?;
        let committed = Instant::now();
        assert!(!device.wait_timeline(shown, Duration::ZERO)?, "the lagging present ended early");
        // Gated last: the watchdog's time runs from here, and a slow machine's present is not in
        // it.
        let gate = TimelinePoint { timeline: device.create_timeline(0)?, value: 1 };
        device.submit(G, Submit { encoders: &mut [], waits: &[gate], signals: &[] })?;
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _holders = (cleared, device);
            std::panic::panic_any(PANIC);
        }));
        let caught = caught.expect_err("the closure panics");
        assert_eq!(caught.downcast_ref::<&str>(), Some(&PANIC), "another panic");

        let mut held = (0, 0);
        let let_go = within(ANSWER, || {
            held = wait(main.run(|main| window_held(main))).expect("the pump runs");
            held == (before, 0)
        });
        let left = committed.elapsed();
        let mut wrong = Vec::new();
        if watched_layers(main)?.metal.is_none() {
            wrong.push("its layer went with it".to_owned());
        }
        let size = reports.size();
        let asked = PixelSize { width: size.width / 4 * 2, height: size.height / 4 * 2 };
        wait(main.run(move |main| main.request_size(asked)))?;
        let resized = committed.elapsed();
        poll_until(ANSWER, "the asked size reported", || reports.size() == asked);
        // The pump runs on until the present left unended has ended too, twice over.
        std::thread::sleep((2 * lagged).saturating_sub(committed.elapsed()));
        if watched_layers(main)?.metal.is_none() {
            wrong.push("its layer had gone once its present had ended".to_owned());
        }
        let (count, layers) = held;
        println!(
            "stage: a lagging present ended {lagged:?} after its commit; {left:?} after the \
             commit of one left unended, whose device its unwinding thread dropped, the window \
             had {count} strong references, {before} before the device, and its view {layers} \
             Metal layers; the window was resized {resized:?} after that commit{}",
            if left < lagged { "" } else { "; the present may have ended before the layer left" }
        );
        if !let_go {
            wrong.push(format!(
                "{count} strong references and {layers} Metal layers in the view {ANSWER:?} \
                 after the drop, not {before} and 0"
            ));
        }
        let others = sink.others();
        assert!(others.is_empty(), "messages: {others:?}");
        Ok(wrong)
    })
}

/// How many rebuilds the present thread has recorded so far.
fn frames_rebuilds(frames: &Frames) -> Result<usize> {
    wait(frames.present.run(|state: &mut Option<Presenter>| {
        state.as_ref().map_or(0, |presenter| presenter.record.rebuilds.len())
    }))
}

/// The frame's workers' targets, which the present thread never holds: each is cleared on
/// the graphics queue by a worker's job and its point waited for by the driver.
struct Workers {
    device: Arc<Gpu>,
    targets: Vec<ImageHandle>,
    timeline: TimelineHandle,
    number: Arc<AtomicUsize>,
}

impl Workers {
    fn new(device: &Arc<Gpu>, format: Format) -> Result<Self> {
        let targets = (0..2)
            .map(|_| {
                device.create_image(&ImageDesc {
                    label: "worker target",
                    format,
                    extent: TARGET,
                    mips: 1,
                    layers: 1,
                    usage: ImageUsage::COLOUR,
                    memory: ImageMemory::Own,
                    sharing: Sharing::Exclusive,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let timeline = device.create_timeline(0)?;
        Ok(Self { device: Arc::clone(device), targets, timeline, number: Arc::default() })
    }

    /// Runs `pending`, a present call, to its end while the workers draw a target every 50
    /// ms, each job submitted by a worker and its point waited for here; returns the call
    /// and the instant each worker frame's point was reached.
    fn draw_while(
        &self,
        executor: &Executor,
        pending: impl Future<Output = Result<Result<Call>>>,
    ) -> Result<(Call, Vec<Instant>)> {
        use core::pin::pin;
        use core::task::{Context, Poll, Waker};
        let mut pending = pin!(pending);
        let mut context = Context::from_waker(Waker::noop());
        let mut drawn = Vec::new();
        let until = Instant::now() + PATIENCE * 2;
        loop {
            if let Poll::Ready(call) = pending.as_mut().poll(&mut context) {
                return Ok((call??, drawn));
            }
            if Instant::now() >= until {
                return Err(failed(format!("a present call passed {:?}", PATIENCE * 2)));
            }
            drawn.push(self.draw(executor)?);
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// One worker frame: a target cleared by a worker's job, which ends at its submit, and
    /// the submit's point waited for here; returns the instant it was reached. The job is
    /// waited for within the window tests' bound, so a submit held behind the present thread
    /// fails the case.
    fn draw(&self, executor: &Executor) -> Result<Instant> {
        let number = self.number.fetch_add(1, Ordering::Relaxed) as u64 + 1;
        let target = self.targets[number as usize % self.targets.len()];
        let device = Arc::clone(&self.device);
        let point = TimelinePoint { timeline: self.timeline, value: number };
        let job = executor.spawn(WorkerClass::FrameCritical, async move {
            let mut encoder = device.create_encoder(G, "worker frame")?;
            encoder.transition_images(&[image_to(
                target,
                on(ImageState::Undefined, G),
                on(ImageState::ColourAttachment, G),
            )]);
            clear(&mut *encoder, target, colour(number));
            let mut encoders = [encoder];
            device.submit(G, Submit { encoders: &mut encoders, waits: &[], signals: &[point] })?;
            let [encoder] = encoders;
            Ok::<_, lactose_core::Error>(encoder)
        });
        // The job ends at its submit: a worker never waits for the GPU or the present.
        let encoder = wait(job)??;
        if !self.device.wait_timeline(point, PATIENCE)? {
            return Err(failed(format!("a worker frame's submit, {point:?}, never ended")));
        }
        let at = Instant::now();
        drop(encoder);
        Ok(at)
    }

    fn finish(self) -> Result<()> {
        let number = self.number.load(Ordering::Relaxed) as u64;
        let point = TimelinePoint { timeline: self.timeline, value: number };
        if number > 0 && !self.device.wait_timeline(point, PATIENCE)? {
            return Err(failed("the workers' last submit never ended"));
        }
        Ok(())
    }
}
