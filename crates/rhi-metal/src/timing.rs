//! The GPU time of a frame (`MetalDevice::gpu_time`) as numbers: each queue's submits seen to
//! end with their GPU intervals, and the decision a reading makes from them, the records and
//! the submits still kept, with no driver in it, so that its refusals are tested on every
//! target and under Miri.

use core::time::Duration;
use std::collections::VecDeque;

use lactose_core::{Error, ErrorKind, Result};
use lactose_rhi_api::{Rule, TimelinePoint};

use crate::records::Records;

/// The submits a queue keeps timed: a criterion's frame is read as it ends (decision 5.17 of
/// the milestone 3 plan), and three frames' submits are far within it.
pub(crate) const TIMED_MAX: usize = 256;

/// The submits of one queue a read has seen end, the latest [`TIMED_MAX`], in their stamps'
/// order, each with its GPU interval: numbers, not the command buffers, which are let go as
/// they are seen to end.
pub(crate) struct Timed {
    submits: VecDeque<TimedSubmit>,
    /// The latest GPU end of a submit let go past [`TIMED_MAX`]: a frame that starts before
    /// it may overlap a submit whose interval is no longer known.
    dropped_end: f64,
}

/// A submit seen to end: its signals, and the earliest GPU start and latest GPU end over the
/// command buffers of its encoders, in the host's seconds, `None` where it has none.
pub(crate) struct TimedSubmit {
    pub(crate) signals: Vec<TimelinePoint>,
    pub(crate) span: Option<(f64, f64)>,
}

impl Timed {
    pub(crate) const fn new() -> Self {
        Self { submits: VecDeque::new(), dropped_end: 0.0 }
    }

    /// Keeps a submit seen to end, letting the oldest go past [`TIMED_MAX`].
    pub(crate) fn keep(&mut self, submit: TimedSubmit) {
        if self.submits.len() == TIMED_MAX
            && let Some(dropped) = self.submits.pop_front()
            && let Some((_, end)) = dropped.span
        {
            self.dropped_end = self.dropped_end.max(end);
        }
        self.submits.push_back(submit);
    }
}

/// One command queue as a reading sees it, in one hold of the records.
pub(crate) struct QueueView<'a> {
    /// The queue's name, for a refusal.
    pub(crate) name: &'static str,
    /// The stamp the queue's own event has reached, read before the hold.
    pub(crate) passed: u64,
    /// The submits the queue keeps and no read has seen end, each one's stamp and signals, in
    /// their stamps' order.
    pub(crate) unended: Vec<(u64, &'a [TimelinePoint])>,
    pub(crate) timed: &'a Timed,
}

/// What a reading of a frame decided.
#[derive(Debug, PartialEq)]
pub(crate) enum Decision {
    Time(Option<Duration>),
    /// Every submit kept is past its queue's event and some are not yet seen to end: the
    /// caller waits for their command buffers, then reads again.
    Wait,
}

/// One reading of `frame`'s GPU time over `queues`, in their order, by the rules of
/// `MetalDevice::gpu_time`, in that order: an empty frame; a lost device; a submit stamped
/// and not yet kept; a point no submit signals; a submit not past its queue's event; one past
/// it and not seen to end; then the time, refused where a submit let go may overlap it and
/// `None` where a kept one does.
pub(crate) fn decide(
    frame: &[TimelinePoint],
    records: &Records,
    queues: &[QueueView<'_>],
) -> Result<Decision> {
    if frame.is_empty() {
        return Err(Error::new(ErrorKind::InvalidData, "the GPU time of a frame of no points"));
    }
    if records.lost {
        return Err(Error::new(ErrorKind::DeviceLost, "the Metal device is lost"));
    }
    // Stamped under its queue's lock and the records', then committed, then kept and received
    // in one later hold: between them its command buffers may run and are in neither list.
    let names = queues.iter().map(|queue| queue.name).chain(["present"]);
    for (rec, name) in records.queues.iter().zip(names) {
        if rec.received + 1 < rec.next {
            return Err(Rule::Pending.refuse(format!(
                "the GPU time of a frame while a submit on the {name} queue is being made, \
                 whose interval the frame's may overlap"
            )));
        }
    }
    let ours = |signals: &[TimelinePoint]| signals.iter().any(|point| frame.contains(point));
    let submits = || queues.iter().flat_map(|queue| &queue.timed.submits);
    for point in frame {
        let kept = queues.iter().flat_map(|queue| &queue.unended).any(|(_, s)| s.contains(point))
            || submits().any(|submit| submit.signals.contains(point));
        if !kept {
            return Err(Error::new(
                ErrorKind::NotFound,
                format!("no submit the device keeps signals {point:?}"),
            ));
        }
    }
    for queue in queues {
        let name = queue.name;
        if let Some((_, signals)) = queue.unended.iter().find(|(seq, _)| *seq > queue.passed) {
            return Err(Rule::Pending.refuse(if ours(signals) {
                format!("the GPU time of a frame whose submit on the {name} queue is pending")
            } else {
                format!(
                    "the GPU time of a frame while another submit on the {name} queue is \
                     pending, whose interval the frame's may overlap"
                )
            }));
        }
    }
    if queues.iter().any(|queue| !queue.unended.is_empty()) {
        return Ok(Decision::Wait);
    }
    let Some((start, end)) = submits()
        .filter(|submit| ours(&submit.signals))
        .filter_map(|submit| submit.span)
        .reduce(|(start, end), (s, e)| (start.min(s), end.max(e)))
    else {
        return Ok(Decision::Time(Some(Duration::ZERO)));
    };
    if queues.iter().any(|queue| queue.timed.dropped_end > start) {
        return Err(Error::new(
            ErrorKind::NotFound,
            format!(
                "the GPU time of a frame read past the {TIMED_MAX} submits a queue keeps timed: \
                 one let go ended after the frame began"
            ),
        ));
    }
    let overlapped = submits()
        .filter(|submit| !ours(&submit.signals))
        .filter_map(|submit| submit.span)
        .any(|(s, e)| s < end && start < e);
    if overlapped {
        return Ok(Decision::Time(None));
    }
    Ok(Decision::Time(Some(Duration::try_from_secs_f64(end - start).unwrap_or_default())))
}

#[cfg(test)]
mod tests {
    use core::time::Duration;

    use lactose_core::ErrorKind;
    use lactose_rhi_api::{CacheStart, Rule, TimelinePoint};

    use super::{Decision, QueueView, TIMED_MAX, Timed, TimedSubmit, decide};
    use crate::records::{Records, TimelineRec};

    /// A device's records and timed submits, with each queue's kept submits by stamp.
    struct Device {
        records: Records,
        timed: [Timed; 2],
        unended: [Vec<(u64, Vec<TimelinePoint>)>; 2],
        passed: [u64; 2],
    }

    impl Device {
        fn new() -> Self {
            Self {
                records: Records::new(4, 4, CacheStart::Empty),
                timed: [Timed::new(), Timed::new()],
                unended: [Vec::new(), Vec::new()],
                passed: [0, 0],
            }
        }

        /// A point of a new timeline.
        fn point(&mut self) -> TimelinePoint {
            let timeline = self.records.timelines.insert(TimelineRec { known: 0, mark: None });
            TimelinePoint { timeline: timeline.expect("a timeline"), value: 1 }
        }

        /// A submit on `queue`, stamped, made and kept, signalling `signals`.
        fn submit(&mut self, queue: usize, signals: &[TimelinePoint]) -> u64 {
            let seq = self.records.stamp(queue, &[], signals);
            self.records.received(queue, seq, false);
            self.unended[queue].push((seq, signals.to_vec()));
            seq
        }

        /// The queue's event passes every kept submit and a read sees each end, over `span`.
        fn ended(&mut self, queue: usize, span: Option<(f64, f64)>) {
            for (seq, signals) in self.unended[queue].drain(..) {
                self.passed[queue] = seq;
                self.timed[queue].keep(TimedSubmit { signals, span });
            }
        }

        fn read(&self, frame: &[TimelinePoint]) -> lactose_core::Result<Decision> {
            let queues: Vec<QueueView<'_>> = (0..2)
                .map(|queue| QueueView {
                    name: ["graphics", "compute"][queue],
                    passed: self.passed[queue],
                    unended: self.unended[queue].iter().map(|(s, p)| (*s, &p[..])).collect(),
                    timed: &self.timed[queue],
                })
                .collect();
            decide(frame, &self.records, &queues)
        }
    }

    fn time(millis: u64) -> Decision {
        Decision::Time(Some(Duration::from_millis(millis)))
    }

    fn pending(read: lactose_core::Result<Decision>) -> bool {
        read.is_err_and(|error| Rule::of(&error) == Some(Rule::Pending))
    }

    fn kind(read: lactose_core::Result<Decision>) -> Option<ErrorKind> {
        read.err().map(|error| error.kind())
    }

    #[test]
    fn a_frame_reads_its_submits_span() {
        let mut device = Device::new();
        let (first, second) = (device.point(), device.point());
        device.submit(0, &[first]);
        device.ended(0, Some((1.0, 1.25)));
        device.submit(1, &[second]);
        device.ended(1, Some((1.5, 2.0)));
        assert_eq!(device.read(&[first]).unwrap(), time(250));
        assert_eq!(device.read(&[first, second]).unwrap(), time(1000));
    }

    #[test]
    fn a_frame_of_no_points_is_refused() {
        let device = Device::new();
        assert_eq!(kind(device.read(&[])), Some(ErrorKind::InvalidData));
    }

    #[test]
    fn a_frame_on_a_lost_device_is_refused() {
        let mut device = Device::new();
        let point = device.point();
        device.submit(0, &[point]);
        device.ended(0, Some((1.0, 2.0)));
        device.records.lost = true;
        assert_eq!(kind(device.read(&[point])), Some(ErrorKind::DeviceLost));
    }

    #[test]
    fn a_frame_beside_a_submit_stamped_and_not_kept_is_pending() {
        for queue in 0..2 {
            let mut device = Device::new();
            let point = device.point();
            device.submit(0, &[point]);
            device.ended(0, Some((1.0, 2.0)));
            // Stamped, its command buffers committed, not yet kept or received.
            device.records.stamp(queue, &[], &[]);
            assert!(pending(device.read(&[point])), "stamped on queue {queue}");
        }
        // The frame's own submit, stamped and not kept, is pending, not unknown.
        let mut device = Device::new();
        let point = device.point();
        device.records.stamp(1, &[], &[point]);
        assert!(pending(device.read(&[point])));
    }

    #[test]
    fn a_point_no_submit_signals_is_not_found() {
        let mut device = Device::new();
        let (signalled, other) = (device.point(), device.point());
        device.submit(0, &[signalled]);
        device.ended(0, Some((1.0, 2.0)));
        assert_eq!(kind(device.read(&[signalled, other])), Some(ErrorKind::NotFound));
    }

    #[test]
    fn a_frame_beside_a_pending_submit_on_either_queue_is_pending() {
        for queue in 0..2 {
            let mut device = Device::new();
            let point = device.point();
            device.submit(0, &[point]);
            device.ended(0, Some((1.0, 2.0)));
            device.submit(queue, &[]);
            assert!(pending(device.read(&[point])), "pending on queue {queue}");
        }
        let mut device = Device::new();
        let point = device.point();
        device.submit(1, &[point]);
        assert!(pending(device.read(&[point])), "the frame's own");
    }

    #[test]
    fn a_frame_of_submits_past_their_event_and_not_seen_to_end_waits() {
        let mut device = Device::new();
        let point = device.point();
        let seq = device.submit(1, &[point]);
        device.passed[1] = seq;
        assert_eq!(device.read(&[point]).unwrap(), Decision::Wait);
    }

    #[test]
    fn a_frame_of_no_timed_work_reads_zero() {
        let mut device = Device::new();
        let point = device.point();
        device.submit(0, &[point]);
        device.ended(0, None);
        assert_eq!(device.read(&[point]).unwrap(), Decision::Time(Some(Duration::ZERO)));
    }

    #[test]
    fn a_frame_another_submit_overlaps_reads_none_on_either_queue() {
        for queue in 0..2 {
            let mut device = Device::new();
            let point = device.point();
            device.submit(0, &[point]);
            device.ended(0, Some((1.0, 2.0)));
            device.submit(queue, &[]);
            device.ended(queue, Some((1.5, 2.5)));
            assert_eq!(device.read(&[point]).unwrap(), Decision::Time(None), "queue {queue}");
        }
        // Submits that touch the frame's interval at its ends do not overlap it.
        let mut device = Device::new();
        let point = device.point();
        device.submit(1, &[]);
        device.ended(1, Some((0.5, 1.0)));
        device.submit(0, &[point]);
        device.ended(0, Some((1.0, 2.0)));
        device.submit(1, &[]);
        device.ended(1, Some((2.0, 3.0)));
        assert_eq!(device.read(&[point]).unwrap(), time(1000));
    }

    #[test]
    fn the_oldest_point_is_not_found_past_the_window_on_either_queue() {
        for queue in 0..2 {
            let mut device = Device::new();
            let oldest = device.point();
            device.submit(queue, &[oldest]);
            device.ended(queue, Some((1.0, 1.5)));
            let mut kept = oldest;
            for at in 1..=TIMED_MAX {
                kept = device.point();
                device.submit(queue, &[kept]);
                let start = 2.0 + at as f64;
                device.ended(queue, Some((start, start + 0.5)));
            }
            assert_eq!(kind(device.read(&[oldest])), Some(ErrorKind::NotFound), "queue {queue}");
            assert_eq!(device.read(&[kept]).unwrap(), time(500), "queue {queue}");
        }
    }

    #[test]
    fn a_frame_a_submit_let_go_may_overlap_is_not_found() {
        let mut device = Device::new();
        let point = device.point();
        device.submit(0, &[point]);
        device.ended(0, Some((10.0, 10.01)));
        // The other queue's earliest submit overlaps the frame; once 256 later ones are kept,
        // its interval is let go, and the frame is refused, not read as overlapped.
        device.submit(1, &[]);
        device.ended(1, Some((9.0, 10.005)));
        for at in 0..TIMED_MAX - 1 {
            device.submit(1, &[]);
            let start = 20.0 + at as f64;
            device.ended(1, Some((start, start + 0.001)));
        }
        assert_eq!(device.read(&[point]).unwrap(), Decision::Time(None), "256 kept");
        device.submit(1, &[]);
        device.ended(1, Some((300.0, 300.001)));
        assert_eq!(kind(device.read(&[point])), Some(ErrorKind::NotFound), "past the window");
        // One let go that ended before the frame began costs nothing.
        let mut device = Device::new();
        let point = device.point();
        for at in 0..=TIMED_MAX {
            device.submit(1, &[]);
            let start = at as f64;
            device.ended(1, Some((start, start + 0.001)));
        }
        device.submit(0, &[point]);
        device.ended(0, Some((1000.0, 1000.5)));
        assert_eq!(device.read(&[point]).unwrap(), time(500));
    }
}
