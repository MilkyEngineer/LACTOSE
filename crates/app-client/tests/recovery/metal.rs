//! The recovery on native Metal, on `MetalDevice::headless` devices the maker's closure makes:
//! a run lost by the GPU's watchdog recovers and reads back a control run's frames; a present
//! answered `Stale` or refused (row 237's client half); and a present lost to the watchdog
//! (row 237's Metal layer). The Metal step of `cargo xtask gpu` runs them, by the prefix
//! `recovery::metal::`, with the shaders it cooked.
//!
//! Each loss is one gated submit: a graphics submit of no encoders that waits on a point
//! nothing signals, which the watchdog fails, the device's only command buffer then unended
//! (`lactose-rhi-metal`'s README, "Loss"), so the lost device's drop leaks nothing. The run's
//! frames are waited for before it.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use lactose_app::ShownError;
use lactose_app_client::Backend;
use lactose_core::{ErrorKind, Result};
use lactose_rhi_api::{
    Acquired, DeviceRequest, DisplayTime, Extent, Format, ImageHandle, PresentId, Presented,
    QueueRole, Submit, Swapchain, TimelinePoint,
};
use lactose_rhi_metal::MetalDevice;

use super::{
    Device, E1, Recovering, a_stale_present_resizes_and_a_refused_one_is_skipped,
    first_after_recovery, later_after_recovery, on_device, read_after_recovery,
};
use crate::support::lock;

/// The bound of the wait for a gated submit's point: past the watchdog's, about five seconds
/// on the M1 (`lactose-rhi-metal`'s README, "Loss").
const LOSS_BOUND: Duration = Duration::from_secs(20);

fn open(request: DeviceRequest) -> Result<Arc<dyn Device>> {
    Ok(Arc::new(MetalDevice::headless(request)?))
}

/// A run whose swapchains are Metal's own, within [`super::Watched`].
fn run() -> Recovering {
    on_device(Backend::Metal, None, open, |_, swapchain| swapchain)
}

/// Loses `device` to the GPU's watchdog: a graphics submit of no encoders that waits on a point
/// nothing signals, and a wait past the watchdog's for the point it signals. Returns that point
/// and the time from the submit to the loss.
fn watchdog(device: &dyn Device) -> (TimelinePoint, Duration) {
    let (gate, done) = (device.create_timeline(0), device.create_timeline(0));
    let gate = TimelinePoint { timeline: gate.expect("a timeline"), value: 1 };
    let done = TimelinePoint { timeline: done.expect("a timeline"), value: 1 };
    let start = Instant::now();
    let none: &mut [Box<dyn lactose_rhi_api::Encoder>] = &mut [];
    let submitted = device
        .submit(QueueRole::Graphics, Submit { encoders: none, waits: &[gate], signals: &[done] });
    submitted.expect("the gated submit");
    let waited = device.wait_timeline(done, LOSS_BOUND);
    let lost = start.elapsed();
    let kind = waited.as_ref().err().map(lactose_core::Error::kind);
    assert_eq!(kind, Some(ErrorKind::DeviceLost), "the wait for the gated point: {waited:?}");
    assert!(device.is_lost(), "the watchdog loses the device");
    (done, lost)
}

/// Loses the run's device through a clone of it the test holds, dropped before the step after
/// it, and steps: the step fails with `DeviceLost`, the world kept.
fn lose(run: &mut Recovering) -> ShownError {
    let clone = Arc::clone(run.device.as_ref().expect("the run's device"));
    let (_, lost) = watchdog(&*clone);
    println!("measured: the watchdog lost the run's device {lost:?} after its gated submit");
    drop(clone);
    run.lost_step()
}

/// Section 5(b) of the recovery: a run lost to the watchdog after three frames, made again
/// through a maker of headless Metal devices, against a control run that lost nothing, at the
/// same ticks. The first frame after the recovery is a first frame
/// ([`first_after_recovery`]); from the second, the fixed-frame readback is the control's, its
/// pixels byte for byte among it, and the control's frame draws something. Neither run's
/// devices said anything.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn the_frames_from_the_second_after_the_watchdog_s_loss_are_a_control_run_s() {
    let (first, control, tick) = read_after_recovery(run, lose, 1);
    first_after_recovery("Metal", &first, &control, tick);
    for steps in 2..=3 {
        let (recovered, control, tick) = read_after_recovery(run, lose, steps);
        let at = format!("Metal, frame {steps} after the recovery, tick {tick:?}");
        later_after_recovery(&at, &recovered, &control);
        assert!(recovered.pixels == control.pixels, "{at}: the pixels");
        let drawn = control.pixels.iter().any(|pixel| *pixel != control.pixels[0]);
        assert!(drawn, "{at}: the control's frame is one colour");
    }
}

/// The same over the client's scene and two cooked regions with a block and a tile each
/// ([`super::grounded`]), streamed from their pack: from the second frame after the recovery
/// the readback is the control's, its pixels byte for byte among it. The control's frame shows
/// the ground, lit, beside the four emissive colours of the blocks' meshes and the clear
/// colour.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn the_frames_after_a_recovery_over_packs_are_a_control_run_s_on_metal() {
    let run = || on_device(Backend::Metal, Some("recovery_metal"), open, |_, swapchain| swapchain);
    for steps in 2..=3 {
        let (recovered, control, tick) = read_after_recovery(run, lose, steps);
        let at = format!("Metal, frame {steps} after the recovery, tick {tick:?}");
        later_after_recovery(&at, &recovered, &control);
        assert!(recovered.pixels == control.pixels, "{at}: the pixels");
        let colours: BTreeSet<_> = control.pixels.iter().collect();
        println!("{at}: {} colours", colours.len());
        assert!(colours.len() > 6, "{at}: the ground is lit: {colours:?}");
    }
}

/// Row 237's client half on Metal ([`a_stale_present_resizes_and_a_refused_one_is_skipped`]).
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn a_stale_present_resizes_and_a_refused_one_is_skipped_on_metal() {
    a_stale_present_resizes_and_a_refused_one_is_skipped(run(), "Metal");
}

/// What a [`LostAtPresent`] saw at the present it lost.
#[derive(Debug)]
struct AtPresent {
    /// The time from the gated submit to the loss.
    lost: Duration,
    /// What the present answered.
    answered: core::result::Result<Presented, ErrorKind>,
    /// The swapchain's last present id before the present and after it.
    ids: [Option<PresentId>; 2],
}

/// Metal's swapchain, whose next present once `armed` waits on a point a gated graphics submit
/// promises. Metal commits a present only once its waits are released; one behind the gated
/// submit would wait its one-second bound and be refused `Pending` (`lactose-rhi-metal`,
/// `src/swapchain.rs`), so the loss is awaited before the present is passed on: the present
/// then meets a lost device.
struct LostAtPresent {
    inner: Box<dyn Swapchain>,
    device: Weak<dyn Device>,
    armed: Arc<AtomicBool>,
    seen: Arc<Mutex<Option<AtPresent>>>,
}

impl Swapchain for LostAtPresent {
    fn format(&self) -> Format {
        self.inner.format()
    }

    fn extent(&self) -> Extent {
        self.inner.extent()
    }

    fn image_count(&self) -> u32 {
        self.inner.image_count()
    }

    fn acquire(&mut self) -> Result<Acquired> {
        self.inner.acquire()
    }

    fn present(&mut self, image: ImageHandle, submit: Submit<'_>) -> Result<Presented> {
        if !self.armed.swap(false, Ordering::AcqRel) {
            return self.inner.present(image, submit);
        }
        let device = self.device.upgrade().expect("the device presents");
        let (gated, lost) = watchdog(&*device);
        drop(device);
        let waits: Vec<_> = submit.waits.iter().copied().chain([gated]).collect();
        let before = self.inner.last_present();
        let submit = Submit { encoders: submit.encoders, waits: &waits, signals: submit.signals };
        let presented = self.inner.present(image, submit);
        let answered = presented.as_ref().map(|answer| *answer).map_err(|error| error.kind());
        let ids = [before, self.inner.last_present()];
        *lock(&self.seen) = Some(AtPresent { lost, answered, ids });
        presented
    }

    fn resize(&mut self, extent: Extent) -> Result<()> {
        self.inner.resize(extent)
    }

    fn last_present(&self) -> Option<PresentId> {
        self.inner.last_present()
    }

    fn display_times(&mut self, into: &mut Vec<DisplayTime>) -> bool {
        self.inner.display_times(into)
    }
}

/// Row 237's Metal layer: a present whose submit waits on a point a gated graphics submit
/// promises, made once the watchdog has failed that submit, returns `DeviceLost` and takes no
/// id; the policy stops the run at the next step with `DeviceLost`, the world kept; the run
/// recovers, and the frames after it are drawn and presented `Shown`. No device said anything.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn a_present_lost_to_the_watchdog_stops_the_run_and_the_recovered_run_presents() {
    let armed = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(Mutex::new(None));
    let mut run = on_device(Backend::Metal, None, open, {
        let (armed, seen) = (Arc::clone(&armed), Arc::clone(&seen));
        move |device, inner| {
            let device = Arc::downgrade(device);
            let (armed, seen) = (Arc::clone(&armed), Arc::clone(&seen));
            Box::new(LostAtPresent { inner, device, armed, seen })
        }
    });
    for _ in 0..3 {
        assert_eq!(run.settled(Some(E1)), "drawn");
    }
    armed.store(true, Ordering::Release);
    assert_eq!(run.settled(Some(E1)), "drawn", "the frame whose present is lost");
    let at = lock(&seen).take().expect("the armed present was made");
    println!("measured: the watchdog's loss at a present, {:?} after its gated submit", at.lost);
    assert_eq!(at.answered, Err(ErrorKind::DeviceLost), "the present: {at:?}");
    assert_eq!(at.ids[0], at.ids[1], "the lost present took no id");
    let watch = Arc::clone(run.made.borrow().watches.last().expect("a device"));
    assert!(lock(&watch.answers).iter().all(|answer| *answer == Presented::Shown));

    let failure = run.lost_step();
    assert!(run.recover(failure).is_ok(), "recovered");
    assert_eq!(run.devices.recoveries(), 1);
    for _ in 0..3 {
        assert_eq!(run.settled(Some(E1)), "drawn", "on the new device");
    }
    let watch = Arc::clone(run.made.borrow().watches.last().expect("a device"));
    assert_eq!(lock(&watch.answers)[..], [Presented::Shown; 3], "the new device's presents");
    assert_eq!(run.made.borrow().gone, [true], "every clone of the lost device");
    assert_eq!(run.said.count.load(Ordering::Relaxed), 0, "{:?}", lock(&run.said.texts));
    run.stop();
}
