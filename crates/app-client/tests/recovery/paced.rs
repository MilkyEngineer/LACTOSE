//! The recovery on the paced path the binary runs, on `lactose-rhi-null`: frames through
//! `Shown::frame` on a frame-critical root, as `src/run.rs`'s `paced` drives them, the device
//! lost between two frames or during one, `ShownKept::Shown` handed back across the root's
//! join, [`recover`] off the workers, then paced frames again on the new device. The tests of
//! `recovery.rs` drive `Shown::step`; these hold what the binary's loop meets.
//!
//! `run_on`'s loop itself, and the binary's maker closure on a window, are not reached here
//! (`README.md`, "What proves it").

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lactose_app::{
    CookedWorld, PresentSide, Rendered, Shown, ShownError, ShownKept, Stopped, Workers,
    WorldConfig, start_executor,
};
use lactose_app_client::{
    CookedShaders, DeviceMaker, FIXED_SAMPLE, Frames, Lost, Unrecovered, Wired, recover, wire,
};
use lactose_core::{ErrorKind, Tick};
use lactose_input_host::LatestSample;
use lactose_platform::PresentThread;
use lactose_rhi_api::{Capabilities, Device, Extent};
use lactose_rhi_null::Control;
use lactose_task::{Executor, WorkerClass};

use super::{Made, null_maker};
use crate::null::{E1, layouts};
use crate::support::{Said, bounded, null_shaders, warnings};

/// A null maker, its sink and record, and an executor with `frame_workers` frame workers.
struct Fixture {
    said: Arc<Said>,
    made: Rc<RefCell<Made>>,
    devices: DeviceMaker<'static>,
    executor: Executor,
}

/// A run's wiring and its device, as the binary's loop holds them between roots.
struct Run {
    shown: Shown,
    present: PresentThread<Box<dyn PresentSide>>,
    frames: Frames,
    input: Arc<LatestSample>,
    device: Arc<dyn Device>,
}

impl Fixture {
    fn new(capabilities: Capabilities, frame_workers: u32) -> Self {
        let said = Arc::new(Said::default());
        let made = Rc::new(RefCell::new(Made::default()));
        let devices = null_maker(capabilities, &said, &made);
        let workers = Workers { frame_workers: Some(frame_workers), ..Workers::default() };
        let executor = start_executor(workers).expect("an executor");
        Self { said, made, devices, executor }
    }

    /// The first device, wired as `run_on` wires it with no scene.
    fn wire(&mut self) -> Run {
        let (device, swapchain) = self.devices.first().expect("the first device");
        let platform = Arc::clone(self.executor.platform());
        let wired = wire(
            &self.executor,
            &*platform,
            &device,
            swapchain,
            &null_shaders(),
            None,
            CookedWorld::empty(),
            WorldConfig::shown(),
            None,
        );
        let Wired { shown, present, frames, input, barrier } = wired.expect("wired");
        drop(barrier);
        Run { shown, present, frames, input, device }
    }

    /// The control of the device made last.
    fn control(&self) -> Control {
        self.made.borrow().controls.last().cloned().expect("a control")
    }

    /// Whether no device the maker made is left, as the run held it or as null made it.
    fn no_device_left(&self) -> bool {
        let made = self.made.borrow();
        made.weak.iter().all(|(run, null)| run.upgrade().is_none() && null.upgrade().is_none())
    }

    /// `recover` over the run a root failed with `failure`, with `shaders`, as `run_on` calls
    /// it; the new wiring where it recovered.
    fn recover(
        &mut self,
        failure: ShownError,
        rest: Rest,
        shaders: &CookedShaders,
    ) -> core::result::Result<Run, Box<Unrecovered>> {
        assert_eq!(failure.error.kind(), ErrorKind::DeviceLost, "{:?}", failure.error);
        let ShownKept::Shown(shown) = failure.kept else {
            panic!("the paced loss kept less than the world: {failure:?}");
        };
        let Rest { present, frames, input, device } = rest;
        let lost = Lost { error: failure.error, shown, present, frames, input, device };
        let platform = Arc::clone(self.executor.platform());
        let (wired, device) =
            recover(&self.executor, &*platform, lost, &mut self.devices, shaders, None, None)
                .map_err(Box::new)?;
        let Wired { shown, present, frames, input, barrier } = wired;
        drop(barrier);
        Ok(Run { shown, present, frames, input, device })
    }

    /// The run stopped, its present thread and render side ended, the world shut down and the
    /// executor with it; nothing said.
    fn stop(self, run: Run) {
        let Run { shown, present, device, .. } = run;
        let stopped = bounded(&self.executor, shown.stop(), "the stop").expect("stopped");
        drop(bounded(&self.executor, present.stop(), "the present thread's stop"));
        let Stopped { server, render } = stopped;
        drop(render);
        server.shutdown();
        drop(device);
        let said = self.said.count.load(Ordering::Relaxed);
        self.executor.shutdown();
        assert_eq!(said, 0, "the devices said something");
    }
}

/// What a run keeps beside its world while a root has the world.
struct Rest {
    present: PresentThread<Box<dyn PresentSide>>,
    frames: Frames,
    input: Arc<LatestSample>,
    device: Arc<dyn Device>,
}

/// What a paced frame joined with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Frame {
    Drew,
    Hidden,
    Other,
}

/// How a root of paced frames loses its device.
enum Lose {
    /// Not at all.
    Never,
    /// Through the control before the frame of this index.
    Before(usize, Control),
    /// From another thread, this long after the root starts, wherever its frame then is.
    After(Duration, Control),
}

/// Paced frames of `run` on a frame-critical root, as `paced` runs them: at the extents
/// `plan` gives frame by frame, or at E1 until one fails where `plan` is empty; the device lost
/// as `lose` says. Stops at the first failure. Gives each frame's outcome, the world or the
/// failure, and the rest of the run.
fn paced(
    executor: &Executor,
    run: Run,
    plan: &[Option<Extent>],
    lose: Lose,
) -> (Vec<Frame>, core::result::Result<Shown, ShownError>, Rest) {
    let Run { shown, present, frames, input, device } = run;
    let (before, loser): (Option<(usize, Control)>, Option<JoinHandle<bool>>) = match lose {
        Lose::Never => (None, None),
        Lose::Before(at, control) => (Some((at, control)), None),
        Lose::After(after, control) => {
            let loser = std::thread::spawn(move || {
                std::thread::sleep(after);
                control.lose()
            });
            (None, Some(loser))
        }
    };
    let plan = plan.to_vec();
    let latch = Arc::clone(&input);
    let on = executor.clone();
    let root = async move {
        let (mut shown, mut frames) = (shown, frames);
        let mut deadline = Instant::now();
        let mut seen = Vec::new();
        for at in 0.. {
            let extent = match plan.get(at) {
                Some(extent) => *extent,
                None if plan.is_empty() => Some(E1),
                None => break,
            };
            assert!(at < 100_000, "no loss seen");
            assert!(on.sleep_until(deadline).await.is_ok(), "the executor shut down");
            if let Some((_, control)) = before.as_ref().filter(|(lose_at, _)| *lose_at == at) {
                assert!(control.lose(), "the device was there to lose");
            }
            latch.publish(FIXED_SAMPLE);
            let mut next = |tick: Tick| Some(frames.next(tick));
            match shown.frame(&on, Instant::now(), &mut next, extent).await {
                Ok((stepped, output)) => {
                    shown = stepped;
                    deadline = output.world.next_deadline;
                    seen.push(match (extent, output.joined) {
                        (_, Some(Rendered::Drew { .. })) => Frame::Drew,
                        (None, _) => Frame::Hidden,
                        (Some(_), _) => Frame::Other,
                    });
                }
                Err(failure) => return (seen, Err(failure), frames),
            }
        }
        (seen, Ok(shown), frames)
    };
    let joined = bounded(executor, executor.spawn(WorkerClass::FrameCritical, root), "the root");
    if let Some(loser) = loser {
        assert!(loser.join().expect("the loser"), "the device was there to lose");
    }
    let (seen, result, frames) = joined.expect("the root joined");
    (seen, result, Rest { present, frames, input, device })
}

/// On each layout with `frame_workers` frame workers: 40 paced frames, the device lost before
/// the 21st, which fails with `DeviceLost` and the world kept; the recovery, every clone of
/// the lost device gone and the `LatestSample` kept; then 40 paced frames on the new device,
/// which draw, and nothing said.
fn a_paced_loss_recovers(frame_workers: u32) {
    for (layout, capabilities) in layouts() {
        let mut fixture = Fixture::new(capabilities, frame_workers);
        let run = fixture.wire();
        let input = Arc::clone(&run.input);
        let lose = Lose::Before(20, fixture.control());
        let (seen, result, rest) = paced(&fixture.executor, run, &[Some(E1); 40], lose);
        assert!(seen.contains(&Frame::Drew), "{layout}: frames drawn before the loss: {seen:?}");
        let Err(failure) = result else { panic!("{layout}: no frame failed on a lost device") };
        let run = fixture.recover(failure, rest, &null_shaders());
        let Ok(run) = run else { panic!("{layout}/{frame_workers}: not recovered") };
        assert!(Arc::ptr_eq(&run.input, &input), "{layout}: the `LatestSample` kept");
        assert_eq!(fixture.made.borrow().gone, [true], "{layout}: the lost device let go");
        let (seen, result, rest) = paced(&fixture.executor, run, &[Some(E1); 40], Lose::Never);
        let shown = result.unwrap_or_else(|failure| panic!("{layout}: {:?}", failure.error));
        assert!(seen.contains(&Frame::Drew), "{layout}: frames drawn on the new device");
        let Rest { present, frames, input, device } = rest;
        fixture.stop(Run { shown, present, frames, input, device });
    }
}

#[test]
fn a_paced_loss_recovers_and_paced_frames_draw_with_one_frame_worker() {
    a_paced_loss_recovers(1);
}

#[test]
fn a_paced_loss_recovers_and_paced_frames_draw_with_two_frame_workers() {
    a_paced_loss_recovers(2);
}

/// On each layout with `frame_workers` frame workers: four losses, each from another thread
/// between 0.2 and 50.2 ms into a root of paced frames, at a moment `seed` chooses. Each fails
/// a frame with `DeviceLost` and the world kept; the first three recover, every lost device
/// gone at its maker's call; the fourth gives `Unrecovered`, not stuck, with the world and
/// the lost device's last reference, after which no device is left; nothing said.
fn losses_at_any_moment(frame_workers: u32, seed: u64) {
    const MULTIPLIER: u64 = 6_364_136_223_846_793_005;
    let mut state = seed.wrapping_mul(MULTIPLIER).wrapping_add(1);
    let mut below = move |bound: u64| {
        state = state.wrapping_mul(MULTIPLIER).wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) % bound
    };
    for (layout, capabilities) in layouts() {
        let mut fixture = Fixture::new(capabilities, frame_workers);
        let mut run = fixture.wire();
        for loss in 0..4 {
            let after = Duration::from_micros(200 + below(50_000));
            let at = format!("{layout}/{frame_workers}/seed {seed}/loss {loss} after {after:?}");
            let lose = Lose::After(after, fixture.control());
            let (_, result, rest) = paced(&fixture.executor, run, &[], lose);
            let Err(failure) = result else { unreachable!("{at}: the root ends on a failure") };
            match fixture.recover(failure, rest, &null_shaders()) {
                Ok(recovered) => {
                    assert!(loss < 3, "{at}: a fourth recovery");
                    let gone = fixture.made.borrow().gone.clone();
                    assert_eq!(gone.len(), loss + 1, "{at}");
                    assert!(gone.iter().all(|gone| *gone), "{at}: a lost device kept: {gone:?}");
                    run = recovered;
                }
                Err(unrecovered) => {
                    assert_eq!(loss, 3, "{at}: unrecovered {:?}", unrecovered.error);
                    assert!(!unrecovered.stuck, "{at}");
                    let device = unrecovered.device.expect("the lost device handed back");
                    assert_eq!(Arc::strong_count(&device), 1, "{at}: the last reference");
                    unrecovered.server.expect("the world").shutdown();
                    drop(device);
                    assert!(fixture.no_device_left(), "{at}: a device left");
                    assert_eq!(fixture.devices.recoveries(), 3, "{at}");
                    assert_eq!(fixture.said.count.load(Ordering::Relaxed), 0, "{at}");
                    fixture.executor.shutdown();
                    break;
                }
            }
        }
    }
}

#[test]
fn losses_at_any_moment_of_a_paced_frame_recover_three_times_and_the_fourth_ends_the_run() {
    for seed in 0..8 {
        for frame_workers in [1, 2, 4] {
            losses_at_any_moment(frame_workers, seed);
        }
    }
}

/// On each layout: ten shown frames, ten hidden with the device lost before the fourth of
/// them, ten shown. No hidden frame meets the loss, which fails a shown frame after them
/// with `DeviceLost` and the world kept, and the run recovers. On the new device five
/// hidden frames, the device lost before the third, and ten shown: the loss fails a shown
/// frame before any draws, and the run recovers again. The third device's frames start
/// hidden, five, and the ten shown after them draw; both lost devices let go, nothing said.
#[test]
fn a_loss_while_hidden_fails_a_later_frame_and_a_recovery_while_hidden_draws_once_shown() {
    for (layout, capabilities) in layouts() {
        let mut fixture = Fixture::new(capabilities, 2);
        let run = fixture.wire();
        let plan = [[Some(E1); 10], [None; 10], [Some(E1); 10]].concat();
        let lose = Lose::Before(13, fixture.control());
        let (seen, result, rest) = paced(&fixture.executor, run, &plan, lose);
        let Err(failure) = result else { panic!("{layout}: the loss failed no frame: {seen:?}") };
        // Holds only while frame 9's render task is past `submit` when the device is lost
        // before frame 13. A task starved that long keeps frame 9 in flight: frames 10 to 12
        // report `Busy` (`lactose-app`'s `shown.rs`), frame 13 joins it and a hidden frame
        // meets the loss, which is right, but fails this. The review held it in 218 runs,
        // under load and beside a workspace nextest.
        assert!(seen.len() >= 20, "{layout}: a hidden frame met the loss: {seen:?}");
        let run = fixture.recover(failure, rest, &null_shaders());
        let Ok(run) = run else { panic!("{layout}: not recovered") };
        let plan = [vec![None; 5], vec![Some(E1); 10]].concat();
        let lose = Lose::Before(2, fixture.control());
        let (seen, result, rest) = paced(&fixture.executor, run, &plan, lose);
        let Err(failure) = result else { panic!("{layout}: the second loss failed no frame") };
        assert!(seen.len() >= 5, "{layout}: a hidden frame met the loss: {seen:?}");
        assert!(!seen.contains(&Frame::Drew), "{layout}: {seen:?}");
        let run = fixture.recover(failure, rest, &null_shaders());
        let Ok(run) = run else { panic!("{layout}: not recovered the second time") };
        let (seen, result, rest) = paced(&fixture.executor, run, &plan, Lose::Never);
        let shown = result.unwrap_or_else(|failure| panic!("{layout}: {:?}", failure.error));
        assert_eq!(seen[..5], [Frame::Hidden; 5], "{layout}");
        assert!(seen[5..].contains(&Frame::Drew), "{layout}: drawn once shown: {seen:?}");
        assert_eq!(fixture.made.borrow().gone, [true, true], "{layout}");
        let Rest { present, frames, input, device } = rest;
        fixture.stop(Run { shown, present, frames, input, device });
    }
}

/// A paced loss recovered with `shaders`, which the render side or the present side cannot be
/// made with: `Unrecovered`, not stuck, holds the world and the new device's last reference,
/// the lost device let go and no recovery counted; once both are let go no device is left.
fn sides_that_fail(layout: &str, capabilities: Capabilities, shaders: &CookedShaders) {
    let mut fixture = Fixture::new(capabilities, 2);
    let run = fixture.wire();
    let lose = Lose::Before(4, fixture.control());
    let (_, result, rest) = paced(&fixture.executor, run, &[Some(E1); 10], lose);
    let Err(failure) = result else { panic!("{layout}: no frame failed on a lost device") };
    let (recovered, _) = warnings(|| fixture.recover(failure, rest, shaders));
    let Err(unrecovered) = recovered else { panic!("{layout}: recovered with bad shaders") };
    assert_eq!(unrecovered.error.kind(), ErrorKind::InvalidData, "{layout}");
    assert!(!unrecovered.stuck, "{layout}");
    assert_eq!(fixture.devices.recoveries(), 0, "{layout}");
    assert_eq!(fixture.made.borrow().gone, [true], "{layout}: the lost device let go");
    let device = unrecovered.device.expect("the new device handed back");
    assert_eq!(Arc::strong_count(&device), 1, "{layout}: the new device's last reference");
    unrecovered.server.expect("the world").shutdown();
    drop(device);
    assert!(fixture.no_device_left(), "{layout}: a device left");
    fixture.executor.shutdown();
}

#[test]
fn a_recovery_whose_sides_cannot_be_made_hands_back_the_world_and_the_new_device() {
    for (layout, capabilities) in layouts() {
        let mut render = null_shaders();
        render.fragment = render.scatter.clone();
        sides_that_fail(layout, capabilities, &render);
        let mut present = null_shaders();
        present.present_vertex = present.scatter.clone();
        sides_that_fail(layout, capabilities, &present);
    }
}
