//! The client's clock estimator (architecture sections 9.2 and 11): from the server ticks
//! stamped on state datagrams, the round trips its input datagrams measure and the margin
//! the server reports, the `ClockEstimate` the timer root paces the prediction world by.
//! A plain value: its only time is the instants it is given.

use std::time::{Duration, Instant};

use lactose_core::Tick;
use lactose_net_host::ClockEstimate;

/// What an estimator is built with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ClockConfig {
    /// By how many ticks the client's newest sample should reach the server ahead of the
    /// tick that consumes it: the jitter window. The estimator steers the lead until the
    /// margin the server reports settles here.
    pub target_margin: i8,
    /// The drift, in ticks, past which the estimate says `snap`: more than the rate
    /// adjustment recovers within the catch-up cap.
    pub snap_ticks: u32,
}

impl Default for ClockConfig {
    /// A margin of two ticks and a snap at thirty.
    fn default() -> Self {
        Self { target_margin: 2, snap_ticks: 30 }
    }
}

/// What one state datagram tells the estimator. Every state datagram that parses is
/// observed, whether or not it is staged.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ClockSample {
    /// The datagram's tick.
    pub tick: Tick,
    /// The round trip its header measured
    /// ([`InputSender::round_trip`](crate::input::InputSender::round_trip)), if it
    /// measured one.
    pub round_trip: Option<Duration>,
    /// The margin it carried.
    pub margin: i8,
}

/// The estimator of one connection. A few words of state, cloned by the network half for
/// the session half after each observation.
#[derive(Clone, Debug)]
pub struct ClockEstimator {
    config: ClockConfig,
}

impl ClockEstimator {
    /// An estimator that has observed nothing.
    #[must_use]
    pub fn new(config: ClockConfig) -> Self {
        todo!()
    }

    /// Takes what a datagram that arrived at `now` told. Datagrams may be observed out of
    /// tick order; one older than the newest observed moves the server tick back by
    /// nothing.
    pub fn observe(&mut self, now: Instant, sample: ClockSample) {
        todo!()
    }

    /// The estimate at `now`, or `None` before the first observation. A function of the
    /// observations and of the differences between the instants given: `server_tick`
    /// advances between observations at the tick rate; `lead_ticks` is half the smoothed
    /// round trip plus a jitter margin that rises while the reported margin is under the
    /// target and falls while it is over; `rate_thousandths` stays within
    /// `MAX_RATE_ADJUST_THOUSANDTHS` of 1000; `snap` is set while the drift is past
    /// `snap_ticks`.
    #[must_use]
    pub fn estimate(&self, now: Instant) -> Option<ClockEstimate> {
        todo!()
    }

    /// The smoothed round trip, or `None` before one was measured: what the reliable
    /// channel times its resends by.
    #[must_use]
    pub fn round_trip(&self) -> Option<Duration> {
        todo!()
    }
}
