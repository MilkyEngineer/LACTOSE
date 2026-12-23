//! What a serial loop of frames reads, on either backend (decision 5.17 of the milestone 3
//! plan).

use lactose_rhi_api::TimelinePoint;

/// What a reading's frames read, in ms.
pub struct Serial {
    /// The frames the warm-up submitted.
    pub warmed: usize,
    /// The GPU time of each frame that read one.
    pub times: Vec<f64>,
    /// The frames that read none: on Metal another submit's interval overlapped the frame's,
    /// under Vulkan the queue kept no timestamp. A reading with one is no reading of the frame.
    pub untimed: usize,
    /// The idle interval of each frame that read a time: from its submit to the next frame's,
    /// less its GPU time.
    pub idle: Vec<f64>,
    /// The host's preparation of each frame after the first.
    pub prepared: Vec<f64>,
    /// The fillers each frame's interval held, in the filled loop.
    pub held: Vec<u32>,
}

/// A frame submitted in [`filled`]: its point, and the points of its submits.
pub type Submitted = (TimelinePoint, Vec<TimelinePoint>);

/// The idle interval of each frame that read a time, from that time and the submits of the
/// frame and of the one after it.
pub fn idle_intervals(times: &[Option<f64>], submits: &[std::time::Instant]) -> Vec<f64> {
    times
        .iter()
        .zip(submits.windows(2))
        .filter_map(|(time, pair)| Some((pair[1] - pair[0]).as_secs_f64() * 1e3 - (*time)?))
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
