//! The swapchain over the layer's drawables: an acquire that takes the next drawable with no
//! lock held, an image handle of its own for each drawable from its acquire to its present,
//! a present that is the present role's submit with `presentDrawable:` on its last command
//! buffer, made once its walk of the records finds it released, and the display times its
//! drawables' presented handlers report (the README, "The swapchain").

use core::ptr::NonNull;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_core::Result;
use lactose_rhi_api::{
    Acquired, DisplayTime, Extent, Format, ImageHandle, ImageUsage, PresentId, Presented,
    QueueRole, Rule, Submit, Swapchain, TimelinePoint,
};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLCommandBuffer, MTLDrawable};
use objc2_quartz_core::CAMetalDrawable;

use crate::device::{ImageObj, Shared, TEXTURE_SIDE_MAX, alive, lost};
use crate::display::{Reports, Timing};
use crate::raw::Mtl;
use crate::records::ImageRec;
use crate::submit::{self, Staging};
use crate::surface::{DRAWABLES, Surface};

/// The bound of a present's wait for its submit's release and of a `resize`'s wait for the
/// swapchain's presents: `nextDrawable`'s own, which bounds an acquire.
const BOUND: Duration = Duration::from_secs(1);

/// The format of every swapchain's images: the layer's pixel format.
const FORMAT: Format = Format::Bgra8Unorm;

/// The widest bracket of two `Instant` reads that the host clock's read between them is
/// paired within, if one of `PAIRING_TRIES` is: the pairing's error is half the bracket.
const PAIRING: Duration = Duration::from_micros(10);
const PAIRING_TRIES: usize = 100;

/// A drawable the layer gave, used by the thread that holds the swapchain alone.
pub(crate) struct Drawable(Retained<ProtocolObject<dyn CAMetalDrawable>>);

// SAFETY: a drawable is used by one thread at a time: the swapchain's, which `Swapchain`'s
// `Send` and not `Sync` makes one, through `&mut self`. Its count is atomic, and Metal releases
// presented drawables on threads of its own (`SAFETY.md`, "The drawable").
unsafe impl Send for Drawable {}

/// The acquired drawable and the image handle the caller names it by.
struct Acquisition {
    image: ImageHandle,
    drawable: Drawable,
}

pub(crate) struct MetalSwapchain {
    shared: Arc<Shared>,
    /// The surface it presents to, counted for the swapchain's life, so that no frame takes the
    /// device's lock on it. The drop gives it up before the swapchain's hold of the device, so
    /// that the device's count is the last.
    surface: Option<Arc<Surface>>,
    /// The extent its drawables are made at; 0×0 until the layer's drawables are first
    /// sized.
    extent: Extent,
    /// Made or resized at an empty surface: `Stale` from `acquire` until a `resize` finds the
    /// surface not empty.
    stale: bool,
    usage: ImageUsage,
    acquired: Option<Acquisition>,
    /// The id of the last present taken.
    presented: Option<PresentId>,
    /// The stamp of the last present on the present queue.
    last: u64,
    /// Where the swapchain reports display times from: `None` on a layer no window shows,
    /// whose drawables are never displayed.
    timing: Option<(Arc<Reports>, Timing)>,
}

impl MetalSwapchain {
    /// Makes the device's swapchain, sizing the layer's drawables to `extent`, clamped to
    /// the largest texture.
    pub(crate) fn new(shared: &Arc<Shared>, extent: Extent) -> Result<Self> {
        if extent.width == 0 || extent.height == 0 {
            return Err(Rule::Bounds.refuse("a swapchain extent with a zero dimension"));
        }
        let surface = shared.surface().expect("a swapchain is made on a surface alone");
        {
            let mut records = shared.records();
            alive(&records)?;
            if records.swapchain {
                return Err(Rule::Swapchain.refuse("a second swapchain for a device that has one"));
            }
            records.swapchain = true;
        }
        let timing = if surface.shown { host_clock() } else { None };
        let mut made = Self {
            shared: shared.hold(),
            surface: Some(surface),
            extent: Extent { width: 0, height: 0 },
            stale: true,
            usage: ImageUsage::COLOUR,
            acquired: None,
            presented: None,
            last: 0,
            timing: timing.map(|base| (Arc::new(Reports::new()), Timing::new(base))),
        };
        made.size(extent);
        Ok(made)
    }

    /// The surface it presents to.
    fn surface(&self) -> &Surface {
        self.surface.as_deref().expect("the surface is given up at the drop alone")
    }

    /// The queue the present role is served by.
    fn queue(&self) -> usize {
        self.shared.queue_of(QueueRole::Present)
    }

    /// Sizes the drawables to `extent`, clamped, where the surface is not empty; otherwise
    /// leaves the swapchain stale with the drawables it had, none for a new one.
    fn size(&mut self, extent: Extent) {
        let extent = Extent {
            width: extent.width.min(TEXTURE_SIDE_MAX),
            height: extent.height.min(TEXTURE_SIDE_MAX),
        };
        let copies = self.shared.copies();
        if self.surface().resize(extent, copies) {
            self.extent = extent;
            self.stale = false;
            self.usage = if copies {
                ImageUsage::COLOUR
                    .union(ImageUsage::COPY_SOURCE)
                    .union(ImageUsage::COPY_DESTINATION)
            } else {
                ImageUsage::COLOUR
            };
        } else {
            self.stale = true;
        }
    }

    /// Gives up the acquired drawable unpresented, if any: its handle is stale from now on,
    /// and the layer takes the drawable back as its last count goes.
    fn give_up(&mut self) {
        if let Some(acquisition) = self.acquired.take() {
            self.forget(acquisition.image);
        }
    }

    /// Forgets an acquired drawable's handle: in the records, then in the table.
    fn forget(&self, image: ImageHandle) {
        self.shared.records().images.remove(image);
        self.shared.images.remove(image);
    }

    /// Waits within `deadline` for the swapchain's own presents: `Some(true)` once the present
    /// queue has completed the last, `Some(false)` for a loss.
    fn presents_done(&self, deadline: Instant) -> Option<bool> {
        self.shared.wait_queue(self.queue(), self.last, Some(deadline))
    }
}

/// An `Instant` and the host clock a drawable's `presentedTime` is on, `CLOCK_UPTIME_RAW`: the
/// clock of `mach_absolute_time` and of `CACurrentMediaTime`, and `Instant`'s on macOS. The
/// clock is read between two `Instant`s, again until they are within `PAIRING` or for
/// `PAIRING_TRIES` reads, and the narrowest read is paired with its bracket's midpoint.
fn host_clock() -> Option<(Instant, u64)> {
    let mut best: Option<(Duration, Instant, u64)> = None;
    for _ in 0..PAIRING_TRIES {
        let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        let before = Instant::now();
        // SAFETY: a read of a clock into a local.
        let read = unsafe { libc::clock_gettime(libc::CLOCK_UPTIME_RAW, &mut time) };
        let after = Instant::now();
        if read != 0 {
            return None;
        }
        let seconds = u64::try_from(time.tv_sec).ok()?;
        let nanos = u64::try_from(time.tv_nsec).ok()?;
        let clock = seconds.checked_mul(1_000_000_000)?.checked_add(nanos)?;
        let bracket = after.saturating_duration_since(before);
        if best.is_none_or(|(narrowest, ..)| bracket < narrowest) {
            best = Some((bracket, before + bracket / 2, clock));
        }
        if bracket <= PAIRING {
            break;
        }
    }
    best.map(|(_, instant, clock)| (instant, clock))
}

impl Swapchain for MetalSwapchain {
    fn format(&self) -> Format {
        FORMAT
    }

    fn extent(&self) -> Extent {
        self.extent
    }

    fn image_count(&self) -> u32 {
        if self.extent.width == 0 { 0 } else { DRAWABLES as u32 }
    }

    fn acquire(&mut self) -> Result<Acquired> {
        objc2::rc::autoreleasepool(|_| {
            alive(&self.shared.records())?;
            if self.acquired.is_some() {
                return Err(Rule::Swapchain
                    .refuse("an acquire while the acquired image is not yet presented"));
            }
            if self.stale {
                return Ok(Acquired::Stale);
            }
            #[cfg(feature = "swapchain-copies")]
            if let Some(hook) = self.shared.acquire_hook() {
                hook();
            }
            // With no lock held: `nextDrawable` blocks until a drawable is free, for about a
            // second at most while `allowsNextDrawableTimeout` is true, and then returns nil.
            // SAFETY: a call of a live layer, whose device and size are set.
            let Some(drawable) = (unsafe { self.surface().layer().nextDrawable() }) else {
                return Ok(Acquired::None);
            };
            // SAFETY: a property read of a live drawable.
            let texture = unsafe { drawable.texture() };
            let object = ImageObj::drawable(Mtl::new(texture), FORMAT, self.extent, self.usage);
            let image = {
                let mut records = self.shared.records();
                alive(&records)?;
                records.images.insert(ImageRec { swapchain: true, ..ImageRec::new(None) })?
            };
            self.shared.images.insert(image, Arc::new(object));
            self.acquired = Some(Acquisition { image, drawable: Drawable(drawable) });
            Ok(Acquired::Image(image))
        })
    }

    fn present(&mut self, image: ImageHandle, mut submit: Submit<'_>) -> Result<Presented> {
        let deadline = Instant::now() + BOUND;
        let shared = Arc::clone(&self.shared);
        #[cfg(feature = "swapchain-copies")]
        let hook = shared.present_hook();
        objc2::rc::autoreleasepool(|_| {
            loop {
                alive(&shared.records())?;
                if self.acquired.as_ref().is_none_or(|acquired| acquired.image != image) {
                    return Err(Rule::Swapchain
                        .refuse("a present of an image that is not the acquired one"));
                }
                let point = match submit::stage(&shared, QueueRole::Present, &mut submit, true)? {
                    Staging::Staged(staged) => {
                        let seq = staged.seq();
                        let id = self.presented.map_or(1, |PresentId(last)| last + 1);
                        let acquisition = self.acquired.take().expect("checked acquired above");
                        let drawable = &acquisition.drawable.0;
                        let presented: &ProtocolObject<dyn MTLDrawable> =
                            ProtocolObject::from_ref(&**drawable);
                        let reports = self.timing.as_ref().map(|(reports, _)| Arc::clone(reports));
                        // The handler is added and the drawable presented on the submit's last
                        // command buffer before its commit, which Metal requires of both.
                        let sent = submit::send(staged, &mut submit, |last| {
                            if let Some(reports) = reports {
                                report(presented, reports, id);
                            }
                            last.presentDrawable(presented);
                            #[cfg(feature = "swapchain-copies")]
                            if let Some(hook) = &hook {
                                hook();
                            }
                        });
                        self.forget(acquisition.image);
                        self.last = seq;

                        sent?;
                        self.presented = Some(PresentId(id));
                        return Ok(Presented::Shown);
                    }
                    Staging::Undecided(point) => point,
                };
                // The wait is made with no lock held: the submit that signals the point may
                // need its queue's.
                if Instant::now() >= deadline || !wait_point(&shared, point, deadline)? {
                    return Err(Rule::Pending.refuse(format!(
                        "a present whose submit is not released within the bound: it waits for \
                         {} on a timeline nothing has signalled or promised by a released submit",
                        point.value
                    )));
                }
            }
        })
    }

    fn resize(&mut self, extent: Extent) -> Result<()> {
        let deadline = Instant::now() + BOUND;
        objc2::rc::autoreleasepool(|_| {
            alive(&self.shared.records())?;
            if extent.width == 0 || extent.height == 0 {
                return Err(Rule::Bounds.refuse("a swapchain extent with a zero dimension"));
            }
            match self.presents_done(deadline) {
                Some(true) => {}
                Some(false) => return Err(lost()),
                None => {
                    return Err(
                        Rule::Pending.refuse("a resize while a present is pending past the bound")
                    );
                }
            }
            // The acquired drawable is given up before the size is set, as a driver gives up
            // its images on Vulkan (`lactose-rhi-api`'s `resize`).
            self.give_up();
            self.size(extent);
            Ok(())
        })
    }

    fn last_present(&self) -> Option<PresentId> {
        self.presented
    }

    fn display_times(&mut self, times: &mut Vec<DisplayTime>) -> bool {
        let Some((reports, timing)) = &mut self.timing else { return false };
        timing.report(reports, times);
        true
    }
}

/// Waits until `point` is reached or `deadline` passes: `false` at the deadline. A timeline
/// destroyed meanwhile is no wait: the next walk refuses it.
///
/// A point reached is folded into the records, as `wait_timeline` folds one, so that the next
/// walk finds it decided: a point whose promise has completed is decided by its timeline's
/// known value alone, and without the fold the walk would find it undecided again, and the
/// present would turn without waiting until another reader folded it.
fn wait_point(shared: &Shared, point: TimelinePoint, deadline: Instant) -> Result<bool> {
    let Some(object) = shared.timelines.resolve(point.timeline) else { return Ok(true) };
    match shared.wait_event(&object.event, point.value, Some(deadline)) {
        Some(true) => {
            let mut records = shared.records();
            // A timeline destroyed and its handle's slot reused since the resolve is another
            // timeline, which this wait says nothing of.
            if shared
                .timelines
                .resolve(point.timeline)
                .is_some_and(|now| Arc::ptr_eq(&now, &object))
            {
                records.fold_timeline(point.timeline, point.value);
                records.settle();
            }
            Ok(true)
        }
        Some(false) => Err(lost()),
        None => Ok(false),
    }
}

/// A drawable's presented handler, as `addPresentedHandler:` takes it.
type Handler = block2::Block<dyn Fn(NonNull<ProtocolObject<dyn MTLDrawable>>)>;

/// Adds the handler that records `drawable`'s `presentedTime` as present `id`'s, on a thread
/// of Metal's once the display has taken it or let it go. It holds the record alone, never
/// the drawable.
fn report(drawable: &ProtocolObject<dyn MTLDrawable>, reports: Arc<Reports>, id: u64) {
    let handler = block2::RcBlock::new(move |shown: NonNull<ProtocolObject<dyn MTLDrawable>>| {
        // SAFETY: Metal passes the live drawable the handler was added to, for the call.
        let seconds = unsafe { shown.as_ref().presentedTime() };
        reports.record(id, seconds);
    });
    let block: *const Handler = &*handler;
    // SAFETY: a live drawable, not yet presented; Metal copies the block, which holds what it
    // captures by its own counts, and calls it once, on a thread of its own: it touches the
    // record under its leaf lock alone (`SAFETY.md`, "The handler").
    unsafe { drawable.addPresentedHandler(block.cast_mut()) };
}

impl Drop for MetalSwapchain {
    fn drop(&mut self) {
        // A present's submit is waited for by the device's last holder, as an encoder's is;
        // the drawable it presents is Core Animation's from its commit.
        objc2::rc::autoreleasepool(|_| self.give_up());
        self.shared.records().swapchain = false;
        self.surface = None;
        self.shared.let_go();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use lactose_rhi_api::{
        Acquired, Device, DeviceRequest, Extent, HEAP_SLOTS_DEFAULT, ImageHandle, Message,
        MessageSink, Presented, QueuePath, SAMPLERS_DEFAULT, Submit, Swapchain, SwapchainDesc,
    };

    use crate::MetalDevice;
    use crate::surface::DRAWABLES;

    const DESC: SwapchainDesc = SwapchainDesc { extent: Extent { width: 64, height: 64 } };

    struct Silent;

    impl MessageSink for Silent {
        fn message(&self, message: &Message<'_>) {
            panic!("the device sent {message:?}");
        }
    }

    fn headless() -> MetalDevice {
        MetalDevice::headless(DeviceRequest {
            adapter: std::env::var("LACTOSE_GPU_ADAPTER").ok(),
            surface: None,
            heap_slots: HEAP_SLOTS_DEFAULT,
            samplers: SAMPLERS_DEFAULT,
            pipeline_cache: Vec::new(),
            messages: Arc::new(Silent),
        })
        .expect("a headless Metal device")
    }

    /// The next drawable: a layer no window shows is never stale.
    fn acquire(swapchain: &mut dyn Swapchain) -> ImageHandle {
        loop {
            match swapchain.acquire().expect("an acquire") {
                Acquired::Image(image) => return image,
                Acquired::None => {}
                Acquired::Stale => panic!("a layer no window shows is stale"),
            }
        }
    }

    /// The swapchain's image count is the drawable cap the layer holds, read back from it.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn the_layer_holds_the_drawable_cap_the_swapchain_reports() {
        let device = headless();
        let swapchain = device.create_swapchain(&DESC).expect("a swapchain");
        let surface = device.shared().surface().expect("a headless device's layer");
        assert_eq!(surface.drawables(), DRAWABLES, "the cap, read back from the layer");
        assert_eq!(swapchain.image_count() as usize, surface.drawables());
    }

    /// A device with a surface serves the present role with a queue of its own: each present's
    /// submit is stamped there and none on the graphics queue. A layer no window shows has no
    /// source of display times.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn presents_are_submitted_on_the_present_queue_alone() {
        let device = headless();
        assert_eq!(device.capabilities().queues.present, QueuePath::Own);
        let mut swapchain = device.create_swapchain(&DESC).expect("a swapchain");
        for _ in 0..3 {
            let image = acquire(&mut *swapchain);
            let none = Submit { encoders: &mut [], waits: &[], signals: &[] };
            assert_eq!(swapchain.present(image, none).expect("a present"), Presented::Shown);
        }
        let mut times = Vec::new();
        assert!(!swapchain.display_times(&mut times), "a layer no window shows reports none");
        let records = device.shared().records();
        assert_eq!(records.queues[2].received, 3, "each present on the present queue");
        assert_eq!(records.queues[0].received, 0, "none on the graphics queue");
    }

    /// A nil `nextDrawable` is `Acquired::None`, never `Stale`, and the next acquire asks
    /// again with no rebuild. The layer returns nil at once with its device taken away; the
    /// timeout's nil, after a second with no drawable free, is not made on the M1, whose
    /// layer vends past its cap (the README, "The swapchain").
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn a_nil_drawable_is_none_and_the_next_acquire_gives_an_image() {
        let device = headless();
        let mut swapchain = device.create_swapchain(&DESC).expect("a swapchain");
        let image = acquire(&mut *swapchain);
        let none = Submit { encoders: &mut [], waits: &[], signals: &[] };
        assert_eq!(swapchain.present(image, none).expect("a present"), Presented::Shown);
        let surface = device.shared().surface().expect("a headless device's layer");
        let layer = surface.layer();
        // SAFETY: a property set of a live layer, which no other thread uses: with no device
        // the layer makes no drawable, and `nextDrawable` returns nil.
        unsafe { layer.setDevice(None) };
        let got = swapchain.acquire().expect("an acquire");
        assert!(matches!(got, Acquired::None), "with the layer's device taken away: {got:?}");
        // SAFETY: as the set above; the device is the live `MTLDevice` the layer was made for,
        // which the layer retains.
        unsafe { layer.setDevice(Some(&*device.shared().device)) };
        let again = swapchain.acquire().expect("an acquire");
        assert!(matches!(again, Acquired::Image(_)), "with the device given back: {again:?}");
    }

    /// The layer's colour space is sRGB, so that Core Animation matches the images' sRGB
    /// encoding to the display's, as MoltenVK does for `SRGB_NONLINEAR`.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn the_layer_is_colour_matched_from_srgb() {
        let device = headless();
        let surface = device.shared().surface().expect("a headless device's layer");
        assert!(surface.srgb(), "the layer's colour space, read back, is not sRGB");
    }

    /// What a leaked device's unended present keeps once the surface is dropped (D195), which
    /// Apple does not document. A drawable does not keep its layer, which goes with the surface;
    /// a present's command buffer, here one held by a wait, keeps its drawable until it has
    /// ended, and lets it go then, though the buffer itself is still counted, as a leaked
    /// device counts it for good.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn an_unended_present_keeps_its_drawable_and_not_its_layer() {
        use std::time::{Duration, Instant};

        use objc2::Message;
        use objc2::rc::{Weak, autoreleasepool};
        use objc2::runtime::ProtocolObject;
        use objc2_metal::{
            MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandQueue, MTLDrawable, MTLSharedEvent,
        };
        use objc2_quartz_core::CATransaction;

        use crate::raw::{Event, as_event};
        use crate::surface::Surface;

        /// Whether the object goes, within ten seconds. This thread has no run loop, and the
        /// implicit transaction a new layer opens on it holds the layer until a flush.
        fn gone<T: Message>(object: &Weak<T>) -> bool {
            let until = Instant::now() + Duration::from_secs(10);
            loop {
                CATransaction::flush();
                if autoreleasepool(|_| object.load().is_none()) {
                    return true;
                }
                if Instant::now() >= until {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        let device = headless();
        let timeline = device.create_timeline(0).expect("a timeline");
        let gate = device.shared().timelines.resolve(timeline).expect("the timeline's event");
        let event: &Event = &gate.event;
        let (buffer, layer, drawable) = autoreleasepool(|_| {
            let surface = Surface::headless(&device.shared().device);
            assert!(surface.resize(DESC.extent, false), "the drawables are sized");
            // SAFETY: a call of a live layer, whose device and size are set.
            let drawable = unsafe { surface.layer().nextDrawable() }.expect("a drawable");
            let buffer = device.shared().raw_queues[2].commandBuffer().expect("a command buffer");
            buffer.encodeWaitForEvent_value(as_event(event), 1);
            let presented: &ProtocolObject<dyn MTLDrawable> = ProtocolObject::from_ref(&*drawable);
            buffer.presentDrawable(presented);
            buffer.commit();
            (buffer, Weak::new(surface.layer()), Weak::new(&*drawable))
        });
        assert!(gone(&layer), "a drawable keeps its layer");
        assert_ne!(buffer.status(), MTLCommandBufferStatus::Completed, "the wait held nothing");
        let kept = autoreleasepool(|_| drawable.load().is_some());
        assert!(kept, "an unended present does not keep its drawable");
        // SAFETY: a host signal of a live event to a value past the one it holds.
        unsafe { event.setSignaledValue(1) };
        // SAFETY: a committed buffer; a wait blocks this thread alone.
        unsafe { buffer.waitUntilCompleted() };
        assert_eq!(buffer.status(), MTLCommandBufferStatus::Completed);
        assert!(gone(&drawable), "a present that has ended keeps its drawable while counted");
    }

    /// A present whose submit waits, through a graphics submit H, for a point x whose promise,
    /// a compute submit C, has completed with nothing reading x since, sleeps until H's other
    /// wait, a host point signalled 500 ms in, is reached: its walk finds x undecided once,
    /// and the wait that finds x reached folds it. Without the fold the walk finds x undecided
    /// at each turn and the present thread turns on the CPU for the whole wait.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn a_present_behind_a_completed_promise_sleeps_until_its_point() {
        use std::time::Duration;

        use lactose_rhi_api::{QueueRole, TimelinePoint};

        /// The calling thread's CPU time.
        fn cpu() -> Duration {
            let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
            // SAFETY: a read of the calling thread's clock into a local.
            let read = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) };
            assert_eq!(read, 0, "the thread's clock is read");
            Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
        }

        let device = headless();
        let mut swapchain = device.create_swapchain(&DESC).expect("a swapchain");
        let timeline = || device.create_timeline(0).expect("a timeline");
        let (c, x, g, t) = (timeline(), timeline(), timeline(), timeline());
        let at = |timeline, value| TimelinePoint { timeline, value };
        let compute = Submit { encoders: &mut [], waits: &[at(c, 1)], signals: &[at(x, 1)] };
        device.submit(QueueRole::Compute, compute).expect("C");
        let graphics =
            Submit { encoders: &mut [], waits: &[at(x, 1), at(g, 1)], signals: &[at(t, 1)] };
        device.submit(QueueRole::Graphics, graphics).expect("H");
        device.signal_timeline(at(c, 1)).expect("c");
        // C completes on the compute queue, read from the queue's own event: a wait for x would
        // fold x into the records, and the walk would find it decided.
        let completed = std::time::Instant::now() + Duration::from_secs(2);
        while device.shared().read_queues()[1].is_none_or(|value| value < 1) {
            assert!(std::time::Instant::now() < completed, "C did not complete within 2 s");
            std::thread::sleep(Duration::from_millis(1));
        }
        let image = acquire(&mut *swapchain);
        let (presented, cpu) = std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(500));
                device.signal_timeline(at(g, 1)).expect("g");
            });
            let before = cpu();
            let waits = [at(t, 1)];
            let presented =
                swapchain.present(image, Submit { encoders: &mut [], waits: &waits, signals: &[] });
            (presented, cpu() - before)
        });
        assert_eq!(presented.expect("a present"), Presented::Shown);
        assert!(
            cpu < Duration::from_millis(100),
            "the present thread was on the CPU for {cpu:?} of a wait of 500 ms"
        );
    }
}
