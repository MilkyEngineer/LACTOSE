//! What a serial loop of frames reads, on either backend (decision 5.17 of the milestone 3
//! plan).

use lactose_rhi_api::TimelinePoint;

/// What a reading's frames read, in ms.
pub struct Serial {
    /// The frames the warm-up submitted.
    pub warmed: usize,
    /// Each frame's GPU time.
    pub times: Vec<f64>,
    /// Each frame's idle interval: from its submit to the next frame's, less its GPU time.
    pub idle: Vec<f64>,
    /// The host's preparation of each frame after the first.
    pub prepared: Vec<f64>,
    /// The fillers each frame's interval held, in the filled loop.
    pub held: Vec<u32>,
}

/// A frame submitted in [`filled`]: its point, and the points of its submits.
pub type Submitted = (TimelinePoint, Vec<TimelinePoint>);

/// Each frame's idle interval, from its time and the submits of it and of the frame after it.
pub fn idle_intervals(times: &[f64], submits: &[std::time::Instant]) -> Vec<f64> {
    times
        .iter()
        .zip(submits.windows(2))
        .map(|(time, pair)| (pair[1] - pair[0]).as_secs_f64() * 1e3 - time)
        .collect()
}

/// How long a filled loop warms up, the frames it then reads, and the wait added between each
/// one's completion and the next one's submit.
#[derive(Clone, Copy)]
pub struct Pace {
    pub warm: std::time::Duration,
    pub frames: usize,
    pub gap: std::time::Duration,
}
