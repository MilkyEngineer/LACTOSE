//! What the remote sample and upload cost for 5,000 remote rows (`docs/verification.md`, the
//! row "Remote transform upload"; budget row `remote-upload-5k`), as steering: the schedule's
//! frame on a client world's snapshot, which samples every remote row in one batch call and
//! converts it, then the upload from the frame's job, with the network thread pushing a state
//! into every slot at 30 Hz beside it. Frames are paced at 144 Hz for ten seconds, and the
//! median and the 99th percentile are printed, never asserted, with those of the batch call
//! alone, made a second time after the frame on the same slots (not the batch call's share of
//! the frame's time):
//!
//! `cargo nextest run -p lactose-presentation --run-ignored only --cargo-profile release
//! --no-capture -E 'test(/cost::/)'`
//!
//! The renderer's `RemoteWriter::write` is not built yet, so the upload writes to a closure
//! that counts the rows: the ring's copy is not in the figure. The median varies between runs
//! on the M1, from about 0.26 to 1.8 ms, and the cause is not measured: paced on an otherwise
//! quiet machine the sample took about 1.8 ms, with a core kept busy beside it or unpaced about
//! 0.3 ms, and with other work on the machine about 0.45 ms. The network thread here
//! is a plain thread. `measure-m2` makes the recorded measurement: it runs the writer under
//! `ThreadClass::Network`, times the batch call inside the frame, and reports the reader's
//! retry rate.
//!
//! What the pose costs for 256 walkers, also steering, is the case `pose_of_256_walkers`,
//! described on it, and for 5,000 remote walkers the case `pose_of_5k_remote_walkers`.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::common;

use common::{Ignored, Scene, in_job, key, mesh};
use lactose_anim::{Condition, Phase, Transition};
use lactose_core::Tick;
use lactose_ecs::WorldKind;
use lactose_math::{Quat, Scalar, Vec3};
use lactose_net_api::{InterpolationSlot, RemoteSlot};
use lactose_net_host::InterpolationBuffer;
use lactose_net_host::interpolation::{
    PresentationTime, ReceivedPhase, ReceivedState, RemoteSample,
};
use lactose_present_api::snapshot_channel;
use lactose_presentation::{PresentView, RemotePhases, RemoteView, upload};
use lactose_renderer::BoneTransform;
use lactose_renderer::shader::SKIN_GROUP;

use crate::pose::remote::{Client, WALKER, WALKS, offset, received, schedule};
use crate::pose::world::{Characters, IDLE, Library, MESH, WALK, Walker, machine, machine_ref};

const REMOTE: u32 = 5_000;
const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 144);
const FRAMES: usize = 1_440;
const SEND_HZ: f64 = 30.0;

/// The state the network thread pushes for slot `n` at server tick `tick`.
fn state(tick: u32, n: u32) -> ReceivedState {
    let x = Scalar::from_f64(f64::from(n) + f64::from(tick) * 0.1);
    let position = Vec3::new(x, Scalar::ONE, Scalar::from_u32(n % 64));
    ReceivedState {
        tick: Tick(tick),
        teleported: Tick(0),
        position,
        rotation: Quat::IDENTITY,
        phase: ReceivedPhase::NONE,
    }
}

/// What one frame took: the schedule's frame and the upload; and, after them, the batch call
/// alone on the same slots, the interpolation buffer's share of the frame.
#[derive(Clone, Copy, Default)]
struct Timing {
    sample: Duration,
    upload: Duration,
    batch: Duration,
}

fn percentile(sorted: &[Duration], fraction: f64) -> Duration {
    let index = ((sorted.len() - 1) as f64 * fraction).round() as usize;
    sorted[index]
}

fn report(label: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let (median, p99) = (percentile(&times, 0.5), percentile(&times, 0.99));
    println!(
        "remote-upload-5k {label}: median {:.1} us, p99 {:.1} us, max {:.1} us",
        median.as_secs_f64() * 1e6,
        p99.as_secs_f64() * 1e6,
        times[times.len() - 1].as_secs_f64() * 1e6,
    );
}

#[test]
#[ignore = "a measurement, run by hand in release: timings are reported"]
fn remote_upload_of_5k_rows() {
    let mut scene = Scene::new(WorldKind::Client, Tick(1), 4);
    let (mut writer, reader) = InterpolationBuffer::split(REMOTE);
    let mut slots = Vec::new();
    for n in 1..=REMOTE {
        let slot = writer.allocate().unwrap();
        slots.push(slot);
        writer.push(slot, state(1, n)).unwrap();
        let row = (RemoteSlot { slot }, mesh(u64::from(n)));
        scene.world_mut().spawn(key(u64::from(n)), common::REGION, row).unwrap();
    }
    scene.publish();
    let executor = scene.executor.clone();
    // The frame's half: the snapshot's reader, which acquires the same pair every frame since
    // nothing is published again, and the schedule.
    let snapshot = std::mem::replace(&mut scene.reader, snapshot_channel().1);
    let presentation = std::mem::take(&mut scene.presentation);

    // The network thread: a state for every slot at 30 Hz.
    let begun = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    let slots: Arc<[InterpolationSlot]> = slots.into();
    let network = {
        let (stop, slots) = (Arc::clone(&stop), Arc::clone(&slots));
        std::thread::spawn(move || {
            let mut tick = 1;
            while !stop.load(Ordering::Relaxed) {
                tick += 1;
                let due = begun + Duration::from_secs_f64(f64::from(tick - 1) / SEND_HZ);
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                for (n, &slot) in (1..).zip(slots.iter()) {
                    writer.push(slot, state(tick, n)).unwrap();
                }
            }
        })
    };

    let shared = Arc::new(Mutex::new((snapshot, presentation, reader)));
    let written = Arc::new(AtomicUsize::new(0));
    let mut timings = Vec::with_capacity(FRAMES);
    for frame in 0..FRAMES {
        let due = begun + FRAME * frame as u32;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        // Two send intervals behind the newest state, as the clock estimate would place it.
        let server = (begun.elapsed().as_secs_f64() * SEND_HZ - 2.0).max(1.0);
        let at = PresentationTime {
            tick: Tick(server as u32),
            fraction: (server.fract() * 65536.0) as u16,
        };
        let timing = Arc::new(Mutex::new(Timing::default()));
        let (shared, written, timing_out, slots) =
            (Arc::clone(&shared), Arc::clone(&written), Arc::clone(&timing), Arc::clone(&slots));
        in_job(&executor, move |ctx| {
            let mut held = shared.lock().expect("unpoisoned");
            let (snapshot, presentation, reader) = &mut *held;
            let pair = snapshot.acquire().expect("published");
            let started = Instant::now();
            let remote = RemoteView { buffer: reader, at };
            let view = PresentView { fraction: 0.5, focus: None, boom: None, remote: Some(remote) };
            let shown = presentation.frame(&pair, &view, &mut Ignored);
            let sampled = started.elapsed();
            assert_eq!(presentation.remote().len() + shown.missing, REMOTE as usize);
            let started = Instant::now();
            upload(ctx, presentation.remote(), |batch| {
                written.fetch_add(batch.len(), Ordering::Relaxed);
            });
            let uploaded = started.elapsed();
            let mut samples = vec![RemoteSample::MISSING; slots.len()];
            let started = Instant::now();
            reader.sample_batch(&slots, at, &mut samples);
            let batch = started.elapsed();
            *timing_out.lock().expect("unpoisoned") =
                Timing { sample: sampled, upload: uploaded, batch };
        });
        timings.push(*timing.lock().expect("unpoisoned"));
    }
    stop.store(true, Ordering::Relaxed);
    network.join().expect("the network thread");
    assert_eq!(written.load(Ordering::Relaxed), FRAMES * REMOTE as usize);

    println!("remote-upload-5k: {FRAMES} frames at 144 Hz, {REMOTE} remote rows, 4 frame workers");
    report("sample", timings.iter().map(|t| t.sample).collect());
    report("upload", timings.iter().map(|t| t.upload).collect());
    report("frame", timings.iter().map(|t| t.sample + t.upload).collect());
    report(
        "batch call alone, a second call after the frame",
        timings.iter().map(|t| t.batch).collect(),
    );
}

// ---- The pose ----

/// The walkers the pose's case poses, a quarter of them blending.
const WALKERS: u64 = 256;

/// The flag that starts a blending walker's transition, and the trigger that enters each
/// walker's state again at its spread phase.
const BLEND: u8 = 0;
const SPREAD: u8 = 0;

/// What the pose costs for 256 walkers of 64 joints, as steering with no budget: a quarter
/// of them blending between the two looping clips over a blend longer than the run, their
/// phases spread over the clips; 1,440 frames paced at 144 Hz, ten seconds of a 60 Hz world,
/// on one frame worker and on four. The median and the 99th percentile of the pose, and of
/// the pose with the hand-over to a closure that counts the bones, are printed, never
/// asserted, with the palette bytes a frame and `skin`'s arithmetic for the frame's palettes:
/// the device's cost is `skin`'s.
///
/// `cargo nextest run -p lactose-presentation --run-ignored only --cargo-profile release
/// --no-capture -E 'test(/cost::pose/)'`
#[test]
#[ignore = "a measurement, run by hand in release: timings are reported"]
fn pose_of_256_walkers() {
    let walker = Walker::cooked();
    for workers in [1, 4] {
        let mut world = Characters::new(workers, Library::walker(&walker.character));
        for n in 0..WALKERS {
            let (state, target) = if n % 2 == 0 { (WALK, IDLE) } else { (IDLE, WALK) };
            let phase = u32::try_from(n).expect("few").wrapping_mul(0x9E37_79B9);
            let transition = |to, condition, blend_ticks, phase| Transition {
                from: Some(state),
                to,
                conditions: vec![condition],
                blend_ticks,
                keep_phase: false,
                entry_phase: Phase(phase),
            };
            let mut transitions = Vec::new();
            if n % 4 == 0 {
                let flag = Condition::Flag { bit: BLEND, set: true };
                transitions.push(transition(target + 3, flag, u16::MAX, phase ^ 0x5555_5555));
            }
            transitions.push(transition(state, Condition::Trigger(SPREAD), 0, phase));
            let reference = machine_ref(&format!("cost/walker-{n}.machine"));
            world.machine(&walker, reference, machine(1.0, state, transitions));
            world.spawn(key(n + 1), reference, Some(MESH));
            world.params(key(n + 1), |params| params.trigger(SPREAD));
        }
        // The first tick enters each walker's state, the second enters it again at its phase,
        // the third starts the blends.
        world.advance(2);
        for n in (0..WALKERS).step_by(4) {
            world.params(key(n + 1), |params| params.set_flag(BLEND, true));
        }
        world.advance(1);
        let blending = (1..=WALKERS).filter(|&n| world.state(key(n)).blend().is_some()).count();
        assert_eq!(blending as u64, WALKERS / 4);

        let mut pose = Vec::with_capacity(FRAMES);
        let mut handed = Vec::with_capacity(FRAMES);
        let mut ticks = 0u32;
        let start = Instant::now();
        for frame in 0..FRAMES {
            let due = start + FRAME * u32::try_from(frame).expect("few");
            while Instant::now() < due {
                std::thread::yield_now();
            }
            let time = frame as f64 * 60.0 / 144.0;
            let fraction = time.fract() as f32;
            while ticks < time.floor() as u32 {
                world.advance(1);
                ticks += 1;
            }
            let (counts, posed, total, bones) = world.in_frame(move |ctx, frame, poses, rigs| {
                let started = Instant::now();
                let counts = poses.pose(ctx, frame, fraction, rigs, None);
                let posed = started.elapsed();
                let mut bones = 0usize;
                let counted = poses.hand_over(|_, _, palette| {
                    bones += palette.len();
                    Ok(())
                });
                counted.expect("a counting closure");
                (counts, posed, started.elapsed(), bones)
            });
            assert_eq!(u64::from(counts.posed), WALKERS);
            assert_eq!(bones * size_of::<BoneTransform>(), 786_432, "the palette bytes a frame");
            pose.push(posed);
            handed.push(total);
        }
        println!("pose-256: {FRAMES} frames at 144 Hz, {WALKERS} walkers, {workers} frame workers");
        times("pose-256 pose", pose);
        times("pose-256 pose and hand-over", handed);
    }
    let vertices = walker.mesh.vertices.len() as u64;
    let groups = vertices.div_ceil(u64::from(SKIN_GROUP));
    println!(
        "pose-256: palette bytes a frame {}; skin: {WALKERS} dispatches of {groups} groups of \
         {SKIN_GROUP} ({vertices} vertices), {} output bytes",
        WALKERS * 64 * size_of::<BoneTransform>() as u64,
        WALKERS * vertices * 32
    );
}

/// The frames of the remote walkers' case, each posed both ways.
const REMOTE_FRAMES: usize = 200;

/// What the pose costs for 5,000 remote walkers, as steering with no budget: each at a
/// tick of its walk, sampled six ticks behind its newest state. None blends, by either way of
/// posing, so the two pose the same joints of the same clip and differ by the rule alone. Every
/// frame poses the one pair twice, by the snapshots alone and by the samples, in alternating
/// order, on one frame worker and on four, one frame after another with no pacing: a frame this
/// large on one worker is longer than 144 Hz has. The median and the 99th percentile of each
/// are printed, and the median of the second less the first within a frame, never asserted.
///
/// `cargo nextest run -p lactose-presentation --run-ignored only --cargo-profile release
/// --no-capture -E 'test(/cost::pose_of_5k/)'`
#[test]
#[ignore = "a measurement, run by hand in release: timings are reported"]
fn pose_of_5k_remote_walkers() {
    let walker = Walker::cooked();
    // The blend into the walk has ended before the first state told.
    let (first, ticks) = (WALKS + 10, 160);
    let rows = schedule(&walker, first + ticks + 8);
    for workers in [1, 4] {
        let mut client = Client::new(&walker, workers, REMOTE);
        for n in 0..REMOTE {
            let told = |ago: u32| rows[(first + n % ticks + 8 - ago) as usize];
            assert!(told(8).in_state(WALK) && told(8).blend().is_none());
            let slot = client.remote(key(u64::from(n) + 1), WALKER, told(0));
            for ago in [8, 4, 0] {
                client.push(slot, 20 - ago, received(&told(ago)), false);
            }
        }
        client.world.advance(2);
        let mut presentation = client.presentation.take().expect("between frames");
        let mut taken = [Vec::new(), Vec::new()];
        for frame in 0..REMOTE_FRAMES {
            let reader = client.reader.clone();
            let (kept, posed) = client.world.in_frame(move |ctx, pair, poses, rigs| {
                let at = PresentationTime { tick: Tick(14), fraction: 1 << 15 };
                let remote = Some(RemoteView { buffer: &reader, at });
                let view = PresentView { fraction: 0.5, focus: None, boom: None, remote };
                presentation.frame(pair, &view, &mut Ignored);
                let samples = presentation.phases();
                let remote = RemotePhases { samples, of: offset("state"), phase: offset("phase") };
                let mut posed = [Duration::ZERO; 2];
                for turn in 0..2 {
                    let way = (frame + turn) % 2;
                    let remote = (way == 1).then_some(remote);
                    let started = Instant::now();
                    let counts = poses.pose(ctx, pair, 0.5, rigs, remote);
                    posed[way] = started.elapsed();
                    assert_eq!(counts.posed, REMOTE);
                }
                (presentation, posed)
            });
            presentation = kept;
            for (taken, posed) in taken.iter_mut().zip(posed) {
                taken.push(posed);
            }
        }
        println!("pose-5k: {REMOTE_FRAMES} frames, {REMOTE} remote walkers, {workers} workers");
        let [snapshots, samples] = taken;
        let mut more: Vec<f64> = snapshots
            .iter()
            .zip(&samples)
            .map(|(by_snapshot, by_sample)| by_sample.as_secs_f64() - by_snapshot.as_secs_f64())
            .collect();
        more.sort_unstable_by(f64::total_cmp);
        println!("pose-5k by the samples, more: median {:.1} us", more[more.len() / 2] * 1e6);
        times("pose-5k by the snapshots", snapshots);
        times("pose-5k by the samples", samples);
    }
}

fn times(label: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let (median, p99) = (percentile(&times, 0.5), percentile(&times, 0.99));
    println!(
        "{label}: median {:.1} us, p99 {:.1} us, max {:.1} us",
        median.as_secs_f64() * 1e6,
        p99.as_secs_f64() * 1e6,
        times[times.len() - 1].as_secs_f64() * 1e6,
    );
}
