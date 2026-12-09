//! The device on threads as an executor's workers use it: each test's work runs on a thread
//! of its own, which has no autorelease pool, as a worker has none, and fails naming the step
//! that has not returned within its bound rather than hanging. Metal blocks a thread that asks
//! a queue for a command buffer past the queue's bound until one is released; what Metal
//! returns autoreleased is released on such a thread only by the pools the backend makes.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use lactose_core::ErrorKind;
use lactose_rhi_api::{
    BufferCopy, BufferDesc, BufferHandle, BufferUsage, Device, Encoder, MemoryClass, QueueRole,
    Sharing, Submit, TimelinePoint,
};
use lactose_rhi_metal::MetalDevice;

use crate::{Counting, request};

/// The rounds each test of a bare thread runs: past the queue's bound of 256 command buffers,
/// and past Metal's default of 64, at which each blocked before the backend made its pools.
const ROUNDS: usize = 300;

/// The bound of one round, or of one step, of a test.
const BOUND: Duration = Duration::from_secs(20);

fn device(sink: &Arc<Counting>) -> MetalDevice {
    MetalDevice::new(request(Arc::clone(sink) as _)).expect("a Metal device of the required set")
}

fn buffer(device: &MetalDevice) -> BufferHandle {
    device
        .create_buffer(&BufferDesc {
            label: "threads",
            size: 256,
            usage: BufferUsage::COPY_SOURCE.union(BufferUsage::COPY_DESTINATION),
            memory: MemoryClass::Device,
            sharing: Sharing::Concurrent,
        })
        .expect("a buffer")
}

const WORD: [BufferCopy; 1] = [BufferCopy { source_offset: 0, destination_offset: 0, size: 4 }];

/// An encoder of `role` that recorded one copy, which makes its command buffer.
fn copying(
    device: &MetalDevice,
    role: QueueRole,
    from: BufferHandle,
    to: BufferHandle,
) -> Box<dyn Encoder> {
    let mut encoder = device.create_encoder(role, "threads").expect("an encoder");
    encoder.copy_buffer(from, to, &WORD);
    encoder
}

/// Runs `work` on a thread of its own, with no autorelease pool, and waits for each step it
/// counts at most [`BOUND`]; fails naming the step that has not returned. A blocked thread
/// is left blocked: the process, one a test, ends with the test.
fn on_a_bare_thread<T: Send + 'static>(
    what: &str,
    work: impl FnOnce(&dyn Fn()) -> T + Send + 'static,
) -> T {
    let (steps, stepped) = mpsc::channel::<()>();
    let (done, finished) = mpsc::channel::<T>();
    std::thread::spawn(move || {
        let step = move || {
            let _ = steps.send(());
        };
        let out = work(&step);
        let _ = done.send(out);
    });
    let mut count = 0usize;
    loop {
        if let Ok(out) = finished.try_recv() {
            return out;
        }
        match stepped.recv_timeout(BOUND) {
            Ok(()) => count += 1,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return finished.recv_timeout(BOUND).unwrap_or_else(|_| {
                    panic!("{what}: the thread ended with no result after {count} steps")
                });
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                panic!("{what}: step {count} has not returned after {BOUND:?}")
            }
        }
    }
}

/// Encoders that recorded a copy, dropped unsubmitted on one thread: each drop releases its
/// command buffer and gives back its place in the queue's bound.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn encoders_dropped_unsubmitted_on_a_bare_thread_release_their_command_buffers() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let device = on_a_bare_thread("an encoder dropped unsubmitted", move |step| {
        let (from, to) = (buffer(&device), buffer(&device));
        for _ in 0..ROUNDS {
            drop(copying(&device, QueueRole::Graphics, from, to));
            step();
        }
        device
    });
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// One encoder that records a copy and is reset unsubmitted, again and again on one thread.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn encoder_reset_unsubmitted_on_a_bare_thread_releases_its_command_buffer() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let device = on_a_bare_thread("an encoder reset unsubmitted", move |step| {
        let (from, to) = (buffer(&device), buffer(&device));
        let mut encoder = copying(&device, QueueRole::Graphics, from, to);
        for _ in 0..ROUNDS {
            encoder.reset().expect("a reset");
            encoder.copy_buffer(from, to, &WORD);
            step();
        }
        drop(encoder);
        device
    });
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// Submits refused by their checks on one thread, an encoder submitted again with no reset,
/// then a submit that is taken: each refused submit releases the head it made.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn refused_submits_on_a_bare_thread_release_their_heads() {
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let device = on_a_bare_thread("a refused submit", move |step| {
        let (from, to) = (buffer(&device), buffer(&device));
        let timeline = device.create_timeline(0).expect("a timeline");
        let mut encoders = [copying(&device, QueueRole::Graphics, from, to)];
        let first = TimelinePoint { timeline, value: 1 };
        let submit = |encoders: &mut [Box<dyn Encoder>], point| {
            device.submit(QueueRole::Graphics, Submit { encoders, waits: &[], signals: &[point] })
        };
        submit(&mut encoders, first).expect("the first submit");
        assert!(device.wait_timeline(first, BOUND).expect("the wait"));
        for _ in 0..ROUNDS {
            let refused = submit(&mut encoders, TimelinePoint { timeline, value: 2 });
            assert!(refused.is_err(), "a second submit with no reset was taken");
            step();
        }
        let mut fresh = [copying(&device, QueueRole::Graphics, from, to)];
        let second = TimelinePoint { timeline, value: 2 };
        submit(&mut fresh, second).expect("the submit after the refusals");
        assert!(device.wait_timeline(second, BOUND).expect("the wait"));
        drop((encoders, fresh));
        device
    });
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// The queue's bound of 256 command buffers: 255 encoders' and a submit's head held by a
/// submit that waits for a point the host has not signalled, after which one more encoder's
/// recording, its submit and an empty submit are refused `ResourceExhausted` at once, where
/// Metal would block. Once the point is signalled and the submit completes, the places are
/// given back and the refused encoder, reset, records and is submitted.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn command_buffers_past_the_queue_bound_are_refused_without_blocking() {
    const HELD: usize = 255;
    let sink = Arc::new(Counting::default());
    let device = device(&sink);
    let device = on_a_bare_thread("the queue's bound", move |step| {
        let (from, to) = (buffer(&device), buffer(&device));
        let gate = device.create_timeline(0).expect("a timeline");
        let done = device.create_timeline(0).expect("a timeline");
        let mut held: Vec<Box<dyn Encoder>> =
            (0..HELD).map(|_| copying(&device, QueueRole::Graphics, from, to)).collect();
        step();
        let first = TimelinePoint { timeline: done, value: 1 };
        // The watchdog fails a submit held about five seconds (one held 2 s survives): from
        // here to the host's signal the steps make no wait.
        device
            .submit(
                QueueRole::Graphics,
                Submit {
                    encoders: &mut held,
                    waits: &[TimelinePoint { timeline: gate, value: 1 }],
                    signals: &[first],
                },
            )
            .expect("the submit of 255 encoders and its head");
        let mut past = [copying(&device, QueueRole::Graphics, from, to)];
        let second = TimelinePoint { timeline: done, value: 2 };
        let refused = device.submit(
            QueueRole::Graphics,
            Submit { encoders: &mut past, waits: &[], signals: &[second] },
        );
        let empty = device.submit(
            QueueRole::Graphics,
            Submit { encoders: &mut [], waits: &[], signals: &[second] },
        );
        device.signal_timeline(TimelinePoint { timeline: gate, value: 1 }).expect("the signal");
        step();
        let kinds = [refused.map_err(|e| e.kind()), empty.map_err(|e| e.kind())];
        assert_eq!(kinds, [Err(ErrorKind::ResourceExhausted); 2], "past the bound");
        assert!(device.wait_timeline(first, BOUND).expect("the wait"), "the held submit");
        // The places are given back once each command buffer has ended, which follows the
        // point by as long as the last takes to end after its signal: a submit may be
        // refused until then, and never blocks.
        let mut encoders = past;
        let start = Instant::now();
        loop {
            encoders[0].reset().expect("a reset");
            encoders[0].copy_buffer(from, to, &WORD);
            let taken = device.submit(
                QueueRole::Graphics,
                Submit { encoders: &mut encoders, waits: &[], signals: &[second] },
            );
            match taken {
                Ok(()) => break,
                Err(e) if e.kind() == ErrorKind::ResourceExhausted && start.elapsed() < BOUND => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(e) => panic!("the submit once the places are given back: {e}"),
            }
        }
        assert!(device.wait_timeline(second, BOUND).expect("the wait"));
        assert!(!device.is_lost());
        drop((held, encoders));
        device
    });
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}

/// Four threads submit at once, two to each queue, each with a ring of three encoders it
/// reuses after a wait for the submit that last took each; the compute threads wait, at
/// each submit, for the latest point a graphics thread has promised, a cross-queue wait
/// where it is not yet reached. No submit is refused and the device is not lost.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn submits_from_four_threads_on_both_queues_complete() {
    const EACH: u64 = 500;
    let sink = Arc::new(Counting::default());
    let device = Arc::new(device(&sink));
    let shared = Arc::clone(&device);
    let started = Instant::now();
    let unmet = on_a_bare_thread("four submitting threads", move |step| {
        let device = &*shared;
        let (from, to) = (buffer(device), buffer(device));
        let timelines: Vec<_> =
            (0..4).map(|_| device.create_timeline(0).expect("a timeline")).collect();
        let promised: [AtomicU64; 4] = Default::default();
        let unmet = AtomicUsize::new(0);
        let rounds = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for at in 0..4usize {
                let (timelines, promised, unmet, rounds) = (&timelines, &promised, &unmet, &rounds);
                scope.spawn(move || {
                    let role = if at < 2 { QueueRole::Graphics } else { QueueRole::Compute };
                    let mut ring: Vec<Option<Box<dyn Encoder>>> = (0..3).map(|_| None).collect();
                    for value in 1..=EACH {
                        let slot = (value % 3) as usize;
                        let encoder = match ring[slot].take() {
                            Some(mut old) => {
                                let point =
                                    TimelinePoint { timeline: timelines[at], value: value - 3 };
                                assert!(
                                    device.wait_timeline(point, BOUND).expect("the wait"),
                                    "thread {at}: point {} not reached",
                                    value - 3
                                );
                                old.reset().expect("a reset");
                                old.copy_buffer(from, to, &WORD);
                                old
                            }
                            None => copying(device, role, from, to),
                        };
                        let mut waits = Vec::new();
                        if at >= 2 {
                            let other = at - 2;
                            let promise = promised[other].load(Ordering::SeqCst);
                            if promise > 0 {
                                let timeline = timelines[other];
                                if device.timeline_value(timeline).expect("a value") < promise {
                                    unmet.fetch_add(1, Ordering::Relaxed);
                                }
                                waits.push(TimelinePoint { timeline, value: promise });
                            }
                        }
                        let signal = TimelinePoint { timeline: timelines[at], value };
                        let mut encoders = [encoder];
                        device
                            .submit(
                                role,
                                Submit {
                                    encoders: &mut encoders,
                                    waits: &waits,
                                    signals: &[signal],
                                },
                            )
                            .unwrap_or_else(|e| panic!("thread {at}, submit {value}: {e}"));
                        promised[at].store(value, Ordering::SeqCst);
                        let [encoder] = encoders;
                        ring[slot] = Some(encoder);
                        rounds.fetch_add(1, Ordering::Relaxed);
                    }
                    let last = TimelinePoint { timeline: timelines[at], value: EACH };
                    assert!(device.wait_timeline(last, BOUND).expect("the wait"));
                });
            }
            // The steps the bound is held to: a round of any thread within each bound.
            let mut seen = 0;
            while seen < 4 * EACH as usize {
                std::thread::sleep(Duration::from_millis(100));
                let now = rounds.load(Ordering::Relaxed);
                if now > seen {
                    seen = now;
                    step();
                }
                if device.is_lost() {
                    break;
                }
            }
        });
        unmet.load(Ordering::Relaxed)
    });
    eprintln!(
        "4 x {EACH} submits in {:?}; {unmet} cross-queue waits on a point not yet reached",
        started.elapsed()
    );
    assert!(!device.is_lost(), "the device was lost");
    let Ok(device) = Arc::try_unwrap(device) else { panic!("the device is held elsewhere") };
    drop(device);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
}
