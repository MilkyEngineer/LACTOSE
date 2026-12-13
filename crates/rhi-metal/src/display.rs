//! The display-time report as numbers: the record each presented drawable's handler writes
//! on a thread of Metal's, and what `Swapchain::display_times` makes of it, with no driver
//! in it, so that its rules are tested on every target and under Miri.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use lactose_rhi_api::{DisplayTime, PresentId};

use crate::lock;

/// The reports the record keeps between two drains: a caller that drains as each of its
/// presents begins holds a few; past it the oldest are let go.
pub(crate) const REPORTS_MAX: usize = 64;

/// The record the drawables' presented handlers write and `display_times` drains: each
/// present's id with its drawable's `presentedTime`, in the host clock's seconds, in the
/// order the handlers ran. Its lock is a leaf: neither side holds another lock or calls the
/// driver under it, and neither allocates under it once the record is made.
pub(crate) struct Reports {
    entries: Mutex<VecDeque<(u64, f64)>>,
}

impl Reports {
    pub(crate) fn new() -> Self {
        Self { entries: Mutex::new(VecDeque::with_capacity(REPORTS_MAX)) }
    }

    /// Records from present `id`'s handler that its drawable reached the display at
    /// `seconds`. A time that is not past zero is a present the display never took, which
    /// `presentedTime` gives as zero: left out. Past [`REPORTS_MAX`] the oldest is let go.
    pub(crate) fn record(&self, id: u64, seconds: f64) {
        if seconds.is_nan() || seconds <= 0.0 {
            return;
        }
        let mut entries = lock(&self.entries);
        if entries.len() == REPORTS_MAX {
            entries.pop_front();
        }
        entries.push_back((id, seconds));
    }

    /// Takes every entry, appending it to `into`.
    fn drain(&self, into: &mut Vec<(u64, f64)>) {
        into.extend(lock(&self.entries).drain(..));
    }
}

/// What a swapchain that reports keeps: the pairing of the host clock with `Instant`, the
/// greatest id handed out, and a drain's entries, kept for their capacity.
pub(crate) struct Timing {
    /// An `Instant` and the host clock's nanoseconds read within the pairing's bracket of it:
    /// each time is moved onto `Instant` by its distance from it.
    base: (Instant, u64),
    reported: u64,
    drained: Vec<(u64, f64)>,
}

impl Timing {
    pub(crate) fn new(base: (Instant, u64)) -> Self {
        Self { base, reported: 0, drained: Vec::with_capacity(REPORTS_MAX) }
    }

    /// `seconds` of the host clock as an `Instant`, if it is one.
    fn at(&self, seconds: f64) -> Option<Instant> {
        let nanos = (seconds * 1e9).round();
        if !nanos.is_finite() || nanos < 0.0 || nanos >= u64::MAX as f64 {
            return None;
        }
        // In range: checked above.
        let nanos = nanos as u64;
        let (instant, base) = self.base;
        if nanos >= base {
            instant.checked_add(Duration::from_nanos(nanos - base))
        } else {
            instant.checked_sub(Duration::from_nanos(base - nanos))
        }
    }

    /// Appends to `times` the reports `reports` holds of ids past the greatest handed out,
    /// each once, in increasing id; one that arrives after a greater id was handed out is
    /// left out. Allocates only while its own buffer or `times` grows.
    pub(crate) fn report(&mut self, reports: &Reports, times: &mut Vec<DisplayTime>) {
        self.drained.clear();
        reports.drain(&mut self.drained);
        self.drained.sort_unstable_by_key(|entry| entry.0);
        for &(id, seconds) in &self.drained {
            if id > self.reported
                && let Some(shown) = self.at(seconds)
            {
                times.push(DisplayTime { present: PresentId(id), shown });
                self.reported = id;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use lactose_rhi_api::{DisplayTime, PresentId};

    use super::{REPORTS_MAX, Reports, Timing};

    fn ids(times: &[DisplayTime]) -> Vec<u64> {
        times.iter().map(|time| time.present.0).collect()
    }

    /// A zero `presentedTime`, a present the display never took, is left out, and so is a
    /// time below zero or not a number; the times kept are moved onto `Instant` by their
    /// distance from the pairing.
    #[test]
    fn a_present_the_display_never_took_is_left_out() {
        let reports = Reports::new();
        let base = Instant::now();
        let mut timing = Timing::new((base, 10_000_000_000));
        reports.record(1, 0.0);
        reports.record(2, 10.5);
        reports.record(3, -1.0);
        reports.record(4, f64::NAN);
        reports.record(5, 9.75);
        let mut times = Vec::new();
        timing.report(&reports, &mut times);
        assert_eq!(ids(&times), [2, 5]);
        assert_eq!(times[0].shown, base + Duration::from_millis(500));
        assert_eq!(times[1].shown, base - Duration::from_millis(250));
    }

    /// The reports are handed out in increasing id, each once, after what the buffer held;
    /// one that arrives after a greater id was handed out is left out.
    #[test]
    fn reports_follow_their_ids_each_once() {
        let reports = Reports::new();
        let base = Instant::now();
        let mut timing = Timing::new((base, 0));
        let earlier = DisplayTime { present: PresentId(0), shown: base };
        let mut times = vec![earlier];
        for id in [3, 1, 2] {
            reports.record(id, f64::from(id as u32));
        }
        timing.report(&reports, &mut times);
        assert_eq!(ids(&times), [0, 1, 2, 3]);
        assert_eq!(times[0], earlier, "what the buffer held stays");
        reports.record(2, 2.0);
        reports.record(5, 5.0);
        reports.record(4, 4.0);
        times.truncate(1);
        timing.report(&reports, &mut times);
        assert_eq!(ids(&times), [0, 4, 5]);
        times.truncate(1);
        timing.report(&reports, &mut times);
        assert_eq!(ids(&times), [0], "nothing arrived");
    }

    /// Past the record's bound the oldest reports are let go, so a caller that never drains
    /// holds the record at its bound.
    #[test]
    fn the_record_keeps_the_latest_within_its_bound() {
        let reports = Reports::new();
        let mut timing = Timing::new((Instant::now(), 0));
        let most = REPORTS_MAX as u64;
        for id in 1..=most + 5 {
            reports.record(id, 1.0);
        }
        let mut times = Vec::new();
        timing.report(&reports, &mut times);
        assert_eq!(ids(&times), (6..=most + 5).collect::<Vec<_>>());
    }
}
