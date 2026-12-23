//! The band's loop on Metal (decision 5.17 of the milestone 3 plan): the GPU kept at work
//! between the frames read, by dispatches that end before the next submit.

use std::sync::Arc;

use lactose_render_graph::RecordedFrame;
use lactose_rhi_api::{
    BufferDesc, BufferHandle, BufferUsage, Device, MemoryClass, QueueRole, Sharing, TimelinePoint,
};
use lactose_task::JobContext;

use super::band::{Pace, Serial, Submitted, idle_intervals};
use super::field::on;
use super::{PATIENCE, cooked};

/// The rounds of each of the five dispatches the filler is sized by.
pub const FILL_SIZING_ROUNDS: u32 = 4096;

/// The time the sizing scales its median to: the stage reading's filler, whose figure the
/// owner judged the band by (D170's third addendum). The dispatch sized to it read 0.148 to
/// 0.253 ms in the band's fourth reading on the M1, about 0.2 ms, with the GPU's clock at
/// the sizing, which follows the arrival. A sized dispatch that reads under a fifth of it
/// fails the test: its rounds do no work.
pub const FILL_AIM_MS: f64 = 0.25;

/// The most fillers the thread submits in one interval. The device keeps each queue's latest
/// 256 submits timed (`TIMED_MAX` in `lactose-rhi-metal`), and a frame is read after its
/// interval's fillers, each a submit on the frame's own graphics queue: past 256 less the
/// frame's own submits, one on each queue it uses, the frame's submit is let go and its read
/// fails. A host held up for about 50 ms reaches that at about 0.2 ms a filler. At 128 the
/// frame's submits stay far inside the window, and the bound is far above what an interval of
/// a quiet reading held: a median of 8 to 12 in the band's fourth reading. Once an interval
/// reaches it the thread waits for the host and the GPU idles, so a reading's line counts the
/// intervals that reached it.
pub const FILL_MOST: u32 = 128;

/// A filler's groups of 64 threads.
pub const FILL_GROUPS: u32 = 1024;

/// The fillers kept in flight.
pub const FILL_FLIGHT: usize = 4;

/// The band's loop on Metal (decision 5.17 of the milestone 3 plan): `pace.warm` of frames,
/// then `pace.frames` and one more, whose submit closes the last one's interval, each
/// prepared and recorded by `moved` while the one before it is on the GPU, and submitted by
/// `sent`, which returns its point and the points of its submits. From each frame's
/// submit `fillers` keep the GPU at work; once the next frame is recorded and that frame has
/// completed, the wait is added, the filler thread is stopped, the dispatches it left in
/// flight are waited for, the frame's GPU time is read, and the next frame is submitted. The
/// warm-up runs the same loop with no wait added. A frame of the warm-up that reads no time
/// fails the test, as does any frame whose read is refused; one read after it is counted in
/// [`Serial::untimed`], which the caller holds to zero.
pub fn filled<R>(
    rig: &mut R,
    ctx: &mut JobContext<'_>,
    fillers: &mut Fillers,
    pace: Pace,
    moved: &dyn Fn(&mut R, &mut JobContext<'_>) -> RecordedFrame,
    sent: &dyn Fn(&mut R, RecordedFrame) -> Submitted,
) -> Serial {
    use std::time::{Duration, Instant};

    let metal = Arc::clone(&fillers.metal);
    // The frame on the GPU: its point and the points of its submits.
    let mut before: Option<(TimelinePoint, Vec<TimelinePoint>)> = None;
    // The frame before read, if any, with the fillers it held, and `recorded` submitted.
    let mut step = |rig: &mut R, recorded: RecordedFrame, gap: Duration| {
        let read = before.take().map(|(point, points)| {
            assert!(metal.wait_timeline(point, PATIENCE).expect("a wait"), "a frame");
            let completed = Instant::now();
            while completed.elapsed() < gap {
                core::hint::spin_loop();
            }
            let held = fillers.halt();
            let time = metal.gpu_time(&points).expect("a reading");
            (time.map(|time| time.as_secs_f64() * 1e3), held)
        });
        let (point, points) = sent(rig, recorded);
        let submitted = Instant::now();
        before = Some((point, points));
        fillers.fill(point);
        (read, submitted)
    };
    let started = Instant::now();
    let mut warmed = 0;
    while started.elapsed() < pace.warm {
        let recorded = moved(rig, ctx);
        let (read, _) = step(rig, recorded, Duration::ZERO);
        assert!(read.is_none_or(|(time, _)| time.is_some()), "a frame of the warm-up overlapped");
        warmed += 1;
    }
    let mut recorded = moved(rig, ctx);
    let (mut times, mut held, mut submits, mut prepared) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for sent in 0..=pace.frames {
        let (read, submitted) = step(rig, recorded, pace.gap);
        submits.push(submitted);
        if sent > 0 {
            let (time, count) = read.expect("the frame before");
            times.push(time);
            held.push(count);
        }
        if sent == pace.frames {
            break;
        }
        let began = Instant::now();
        recorded = moved(rig, ctx);
        prepared.push(began.elapsed().as_secs_f64() * 1e3);
    }
    fillers.halt();
    let (point, _) = before.expect("a frame");
    assert!(metal.wait_timeline(point, PATIENCE).expect("a wait"), "a frame");
    let idle = idle_intervals(&times, &submits);
    let untimed = times.iter().filter(|time| time.is_none()).count();
    let times = times.into_iter().flatten().collect();
    Serial { warmed, times, untimed, idle, prepared, held }
}

/// The filler's pipeline: `shaders/measure/filler.slang`'s compute stage.
pub fn filler_pipeline(device: &dyn Device) -> lactose_rhi_api::ComputePipelineHandle {
    use lactose_rhi_api::{ComputePipelineDesc, StageDesc};

    let shader = cooked("measure/filler.cs_main");
    let stage = StageDesc { shader: &shader, constants: &[] };
    let desc = ComputePipelineDesc { label: "filler", stage };
    device.create_compute_pipeline(&desc).expect("the filler's pipeline")
}

/// The fillers of the band's loop on Metal (decision 5.17 of the milestone 3 plan): a thread
/// that, from a frame's submit until the host stops it, keeps [`FILL_FLIGHT`] dispatches of
/// the filler in flight on the graphics queue, each waiting for that frame's completion, and
/// at most [`FILL_MOST`] for one frame. Each dispatch is [`FILL_GROUPS`] groups running
/// `rounds` rounds, sized once, when the fillers start, by `MetalDevice::gpu_time`: five
/// dispatches of [`FILL_SIZING_ROUNDS`], each submitted alone, their median scaled to
/// [`FILL_AIM_MS`]. A sizing that reads no time, or a sized dispatch under a fifth of
/// [`FILL_AIM_MS`], fails the test. No filler is timed once the loop runs.
pub struct Fillers {
    pub metal: Arc<lactose_rhi_metal::MetalDevice>,
    pub thread: std::thread::JoinHandle<Dispatches>,
    /// The frame the thread fills next; dropped, the thread ends.
    pub go: std::sync::mpsc::Sender<TimelinePoint>,
    /// The fillers the thread submitted for a frame, and those it left in flight.
    pub done: std::sync::mpsc::Receiver<(u32, Vec<TimelinePoint>)>,
    pub stop: Arc<std::sync::atomic::AtomicBool>,
    /// Whether the thread is filling a frame.
    pub filling: bool,
    /// The rounds of each dispatch.
    pub rounds: u32,
    /// The time of a dispatch of `rounds`, read at the sizing, in ms.
    pub sized: f64,
}

impl Fillers {
    /// The filler sized and its thread started, waiting for a frame.
    pub fn start(
        metal: &Arc<lactose_rhi_metal::MetalDevice>,
        pipeline: lactose_rhi_api::ComputePipelineHandle,
    ) -> Self {
        use std::sync::atomic::AtomicBool;
        use std::sync::mpsc;

        let mut dispatches = Dispatches::new(metal, pipeline);
        let mut seen: Vec<f64> = (0..5).map(|_| dispatches.read(FILL_SIZING_ROUNDS)).collect();
        seen.sort_by(f64::total_cmp);
        let rounds = (f64::from(FILL_SIZING_ROUNDS) * FILL_AIM_MS / seen[2]).round() as u32;
        assert!(rounds > 0, "{FILL_SIZING_ROUNDS} rounds read {} ms", seen[2]);
        let sized = dispatches.read(rounds);
        assert!(
            sized > FILL_AIM_MS / 5.0,
            "{rounds} rounds read {sized} ms, under a fifth of {FILL_AIM_MS} ms: the filler's \
             rounds do no work"
        );
        let (go, gone) = mpsc::channel();
        let (came, done) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let halted = Arc::clone(&stop);
        let thread =
            std::thread::spawn(move || keep_filling(dispatches, rounds, &halted, &gone, &came));
        Self { metal: Arc::clone(metal), thread, go, done, stop, filling: false, rounds, sized }
    }

    /// The thread set to fill from the submit that signals `frame` until it is stopped.
    pub fn fill(&mut self, frame: TimelinePoint) {
        assert!(!self.filling, "one frame filled at a time");
        self.go.send(frame).expect("the filler thread");
        self.filling = true;
    }

    /// The thread stopped and the dispatches it left in flight waited for: how many it
    /// submitted for the frame.
    pub fn halt(&mut self) -> u32 {
        use std::sync::atomic::Ordering;

        assert!(self.filling, "a frame being filled");
        self.stop.store(true, Ordering::Release);
        let (count, flight) = self.done.recv().expect("the filler thread");
        self.stop.store(false, Ordering::Release);
        self.filling = false;
        for point in flight {
            assert!(self.metal.wait_timeline(point, PATIENCE).expect("a wait"), "a filler");
        }
        count
    }

    /// The thread ended and what it made destroyed.
    pub fn end(mut self) {
        if self.filling {
            self.halt();
        }
        let Self { thread, go, .. } = self;
        drop(go);
        thread.join().expect("the filler thread").destroy();
    }
}

/// The filler thread: for each frame `gone` names, dispatches of `rounds` submitted, each
/// waiting for the frame's completion, [`FILL_FLIGHT`] kept in flight until `stop`, and at
/// most [`FILL_MOST`]; then the count submitted and those still in flight sent back, unwaited.
/// It ends, handing back what it holds, when `gone` closes.
pub fn keep_filling(
    mut dispatches: Dispatches,
    rounds: u32,
    stop: &std::sync::atomic::AtomicBool,
    gone: &std::sync::mpsc::Receiver<TimelinePoint>,
    came: &std::sync::mpsc::Sender<(u32, Vec<TimelinePoint>)>,
) -> Dispatches {
    use std::collections::VecDeque;
    use std::sync::atomic::Ordering;

    while let Ok(frame) = gone.recv() {
        let mut flight = VecDeque::with_capacity(FILL_FLIGHT);
        let mut count = 0;
        loop {
            while flight.len() < FILL_FLIGHT && count < FILL_MOST && !stop.load(Ordering::Acquire) {
                flight.push_back(dispatches.submit(rounds, Some(frame)));
                count += 1;
            }
            if count == FILL_MOST {
                while !stop.load(Ordering::Acquire) {
                    std::thread::sleep(std::time::Duration::from_micros(100));
                }
            }
            if stop.load(Ordering::Acquire) {
                break;
            }
            let oldest = flight.pop_front().expect("a filler in flight");
            assert!(dispatches.metal.wait_timeline(oldest, PATIENCE).expect("a wait"), "a filler");
        }
        came.send((count, flight.into())).expect("the host");
    }
    dispatches
}

/// The filler's dispatches on the graphics queue: their timeline, and [`FILL_FLIGHT`]
/// encoders, each with a buffer of its own that its dispatch reaches and never writes,
/// recorded in turn. A slot is recorded again only once its last dispatch has completed,
/// which the thread's [`FILL_FLIGHT`] in flight and the host's wait for them keep.
pub struct Dispatches {
    pub metal: Arc<lactose_rhi_metal::MetalDevice>,
    pub pipeline: lactose_rhi_api::ComputePipelineHandle,
    pub timeline: lactose_rhi_api::TimelineHandle,
    pub value: u64,
    pub slots: Vec<(Box<dyn lactose_rhi_api::Encoder>, BufferHandle)>,
    pub next: usize,
}

impl Dispatches {
    pub fn new(
        metal: &Arc<lactose_rhi_metal::MetalDevice>,
        pipeline: lactose_rhi_api::ComputePipelineHandle,
    ) -> Self {
        let slots = (0..FILL_FLIGHT)
            .map(|_| {
                let encoder =
                    metal.create_encoder(QueueRole::Graphics, "filler").expect("an encoder");
                let desc = BufferDesc {
                    label: "filler",
                    size: 256,
                    usage: BufferUsage::DEVICE_ADDRESS,
                    memory: MemoryClass::Device,
                    sharing: Sharing::Exclusive,
                };
                (encoder, metal.create_buffer(&desc).expect("a buffer"))
            })
            .collect();
        let timeline = metal.create_timeline(0).expect("a timeline");
        Self { metal: Arc::clone(metal), pipeline, timeline, value: 0, slots, next: 0 }
    }

    /// A dispatch of `rounds` submitted on the graphics queue, waiting for `after` where
    /// given: the point its submit signals.
    pub fn submit(&mut self, rounds: u32, after: Option<TimelinePoint>) -> TimelinePoint {
        use lactose_rhi_api::{
            BufferReach, BufferState, BufferTransition, ComputePass, PassReach, Submit,
        };

        let (encoder, buffer) = &mut self.slots[self.next];
        let buffer = *buffer;
        self.next = (self.next + 1) % FILL_FLIGHT;
        encoder.reset().expect("a reset");
        let (from, to) = (on(BufferState::Undefined), on(BufferState::ShaderWrite));
        encoder.transition_buffers(&[BufferTransition { buffer, from, to }]);
        let reach = [BufferReach { buffer, state: BufferState::ShaderWrite }];
        let reach = PassReach { slots: &[], buffers: &reach };
        encoder.begin_compute_pass(&ComputePass { label: "filler", reach });
        encoder.bind_compute_pipeline(self.pipeline);
        encoder.push_address(0, buffer, 0);
        // `rounds`, then the stage's `zero`.
        let mut push = [0_u8; 8];
        push[..4].copy_from_slice(&rounds.to_le_bytes());
        encoder.push_bytes(8, &push);
        encoder.dispatch([FILL_GROUPS, 1, 1]);
        encoder.end_pass();
        self.value += 1;
        let point = TimelinePoint { timeline: self.timeline, value: self.value };
        let encoders = std::slice::from_mut(encoder);
        let submit = Submit { encoders, waits: after.as_slice(), signals: &[point] };
        self.metal.submit(QueueRole::Graphics, submit).expect("the filler's submit");
        point
    }

    /// The time of a dispatch of `rounds` submitted alone, in ms.
    pub fn read(&mut self, rounds: u32) -> f64 {
        let point = self.submit(rounds, None);
        assert!(self.metal.wait_timeline(point, PATIENCE).expect("a wait"), "a filler");
        let time = self.metal.gpu_time(&[point]).expect("the filler's reading");
        let time = time.expect("the filler's sizing reads a time").as_secs_f64() * 1e3;
        assert!(time > 0.0, "the filler's sizing reads a time");
        time
    }

    /// The encoders dropped, and the buffers and the timeline destroyed: every dispatch has
    /// completed.
    pub fn destroy(self) {
        let Self { metal, timeline, slots, .. } = self;
        for (encoder, buffer) in slots {
            drop(encoder);
            metal.destroy_buffer(buffer).expect("a destroy");
        }
        metal.destroy_timeline(timeline).expect("a destroy");
    }
}
