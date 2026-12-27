//! The client's clock estimator (architecture sections 9.2 and 11): from the server ticks
//! stamped on state datagrams, the round trips its input datagrams measure and the margin
//! the server reports, the `ClockEstimate` the timer root paces the prediction world by.
//! A plain value: its only time is the instants it is given.

#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use lactose_core::Tick;
use lactose_net_host::clock::{ClockEstimate, MAX_RATE_ADJUST_THOUSANDTHS};
use lactose_net_host::interpolation::PresentationTime;
use lactose_sim::TICK_RATE_HZ;

/// The ticks of datagrams the mean transit is smoothed over: a little over a second.
const TRANSIT_TICKS: f64 = 64.0;
/// The most one observation moves the received time or the round trip, in ticks.
pub(crate) const MOST_MOVED: f64 = 0.25;
/// The share of the time since the last observation by which the received time may go back
/// on top of that, so that datagrams which arrive together after a gap, however many, do
/// not turn it back between two frames.
const TURNED_BACK: f64 = 0.25;
/// The share of a new measurement in the smoothed round trip.
const ROUND_TRIP_GAIN: f64 = 1.0 / 16.0;
/// The ticks of datagrams the margin's error is smoothed over.
const MARGIN_TICKS: f64 = 32.0;
/// The rate a tick of smoothed error asks for, in thousandths.
const PROPORTIONAL: f64 = 15.0;
/// The rate a tick of smoothed error adds with each tick it lasts, in thousandths: what
/// settles on the difference between the two ends' clocks.
const INTEGRAL: f64 = 1.0 / 30.0;
/// The most smoothed error, in ticks, that feeds the trim and the jitter margin. A larger one
/// is of a clock that starts or was moved: the proportional part brings it in, and the two
/// would be wound up by the time it has.
const MOST_LASTING: f64 = 1.0;
/// What a tick of error adds to the jitter margin with each tick it lasts.
const JITTER: f64 = 1.0 / 256.0;
/// The most ticks of jitter margin: what the server's queue reaches ahead.
const MOST_JITTER: f64 = 8.0;
/// For how many ticks of the server the client has been late past the limit when its clock
/// snaps: longer than a burst of losses, and counted in the datagrams' own ticks, since those
/// that waited out a stall of the client arrive together and tell all of it.
const LATE_TICKS: i32 = 8;
/// For how long, in ticks of the client's own time, anything else has been past the limit
/// when its clock snaps: longer than a server takes to run the ticks it owes.
const DRIFT_TICKS: f64 = 16.0;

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
    /// A margin of two ticks and a snap at four.
    fn default() -> Self {
        Self { target_margin: 2, snap_ticks: 4 }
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
    /// The margin it carried, or `None` if it tells nothing of the client's ticks as they
    /// run now ([`InputSender::margin`](crate::input::InputSender::margin)). A `None`
    /// also says that the client has moved its clock, which ends a snap.
    pub margin: Option<i8>,
}

/// The estimator of one connection. A few words of state, cloned by the network half for
/// the session half after each observation.
#[derive(Clone, Debug)]
pub struct ClockEstimator {
    config: ClockConfig,
    received: Option<Received>,
    /// The smoothed round trip, in ticks.
    round_trip: Option<f64>,
    /// The smoothed error of the margin, in ticks: positive while the client is late.
    error: f64,
    /// How many ticks of datagrams `error` is of, at most `MARGIN_TICKS`.
    ticks: f64,
    /// The part of the rate that stands when the error is gone, in thousandths.
    trim: f64,
    /// The ticks of lead on top of half the round trip.
    jitter: f64,
    /// Since when the margins say that the client is late past the limit, in the server's
    /// ticks.
    late: Option<Tick>,
    /// Since when they say it is early past the limit.
    early: Option<Instant>,
    snap: bool,
    snaps: u32,
}

/// The server time of what arrives.
#[derive(Clone, Copy, Debug)]
struct Received {
    /// The instant of the newest observation, at which the time is `tick` and `fraction`.
    at: Instant,
    tick: Tick,
    fraction: f64,
    /// The newest tick observed.
    newest: Tick,
    /// How many ticks of datagrams the mean is of, at most `TRANSIT_TICKS`.
    ticks: f64,
    /// Since when each transit was past the limit from the mean.
    drifted: Option<Instant>,
}

impl Received {
    fn new(now: Instant, tick: Tick) -> Self {
        Self { at: now, tick, fraction: 0.0, newest: tick, ticks: 1.0, drifted: None }
    }

    /// The time at `now`, in ticks after `tick`.
    fn time(&self, now: Instant) -> f64 {
        self.fraction + ticks_between(self.at, now)
    }

    /// Moves the mean towards a datagram whose tick is `ahead` of the newest.
    fn observe(&mut self, now: Instant, tick: Tick, ahead: i32, limit: f64) {
        let time = self.time(now);
        let error = f64::from(difference(tick, self.tick)) - time;
        self.ticks = (self.ticks + f64::from(ahead)).min(TRANSIT_TICKS);
        let gain = (f64::from(ahead) / self.ticks).min(1.0);
        let since = ticks_between(self.at, now).max(0.0);
        let least = -(since * TURNED_BACK).min(MOST_MOVED);
        let time = time + (error * gain).clamp(least, MOST_MOVED);
        self.at = now;
        self.tick = after(self.tick, time);
        self.fraction = time - time.floor();
        self.newest = tick;
        self.drifted = if error.abs() > limit { Some(self.drifted.unwrap_or(now)) } else { None };
    }
}

/// The least jitter margin: the margin asked for.
fn least_jitter(config: ClockConfig) -> f64 {
    f64::from(config.target_margin).clamp(0.0, MOST_JITTER)
}

/// How far `tick` is after `other`, by wrapping difference: negative when it is before.
fn difference(tick: Tick, other: Tick) -> i32 {
    tick.0.wrapping_sub(other.0) as i32
}

/// The tick `ticks` after `tick`, rounded down.
fn after(tick: Tick, ticks: f64) -> Tick {
    Tick(tick.0.wrapping_add(ticks.floor() as i64 as u32))
}

/// From `from` to `to` in ticks, negative when `to` is the earlier.
fn ticks_between(from: Instant, to: Instant) -> f64 {
    let ticks = |duration: Duration| duration.as_secs_f64() * f64::from(TICK_RATE_HZ);
    match to.checked_duration_since(from) {
        Some(after) => ticks(after),
        None => -ticks(from.duration_since(to)),
    }
}

impl ClockEstimator {
    /// An estimator that has observed nothing.
    #[must_use]
    pub fn new(config: ClockConfig) -> Self {
        Self {
            config,
            received: None,
            round_trip: None,
            error: 0.0,
            ticks: 0.0,
            trim: 0.0,
            jitter: least_jitter(config),
            late: None,
            early: None,
            snap: false,
            snaps: 0,
        }
    }

    /// Takes what a datagram that arrived at `now` told. Datagrams may be observed out of
    /// tick order; one not after the newest observed tells nothing.
    pub fn observe(&mut self, now: Instant, sample: ClockSample) {
        let limit = f64::from(self.config.snap_ticks);
        let ahead = match &mut self.received {
            None => {
                self.received = Some(Received::new(now, sample.tick));
                1
            }
            Some(received) => {
                let ahead = difference(sample.tick, received.newest);
                if ahead <= 0 {
                    return;
                }
                received.observe(now, sample.tick, ahead, limit);
                ahead
            }
        };
        if let Some(measured) = sample.round_trip {
            let measured = measured.as_secs_f64() * f64::from(TICK_RATE_HZ);
            let round_trip = self.round_trip.get_or_insert(measured);
            *round_trip +=
                ((measured - *round_trip) * ROUND_TRIP_GAIN).clamp(-MOST_MOVED, MOST_MOVED);
        }
        let snap = self.steer(now, sample, ahead, limit);
        let received = self.received.as_mut().expect("observed above");
        let lasted = |since: Option<Instant>| {
            since.is_some_and(|since| ticks_between(since, now) >= DRIFT_TICKS)
        };
        let moved = lasted(received.drifted);
        if moved || self.early.is_some() && snap && received.drifted.is_some() {
            *received = Received::new(now, sample.tick);
        }
        if moved || snap {
            self.snap = true;
            self.snaps = self.snaps.wrapping_add(1);
            (self.error, self.ticks) = (0.0, 0.0);
            self.late = None;
            self.early = None;
        }
    }

    /// Steers by the margin, and answers whether it says to snap.
    fn steer(&mut self, now: Instant, sample: ClockSample, ahead: i32, limit: f64) -> bool {
        let Some(margin) = sample.margin else {
            (self.snap, self.late, self.early) = (false, None, None);
            (self.error, self.ticks) = (0.0, 0.0);
            return false;
        };
        let error = f64::from(self.config.target_margin) - f64::from(margin);
        if error.abs() <= limit {
            (self.snap, self.late, self.early) = (false, None, None);
            let ticks = f64::from(ahead).min(MARGIN_TICKS);
            self.ticks = (self.ticks + ticks).min(MARGIN_TICKS);
            self.error += (error - self.error) * ticks / self.ticks;
            let most = f64::from(MAX_RATE_ADJUST_THOUSANDTHS);
            let lasting = if self.error.abs() <= MOST_LASTING { self.error * ticks } else { 0.0 };
            self.trim = (self.trim + lasting * INTEGRAL).clamp(-most, most);
            self.jitter =
                (self.jitter + lasting * JITTER).clamp(least_jitter(self.config), MOST_JITTER);
            return false;
        }
        // One drift is one snap, for as long as the client has not taken it.
        if self.snap {
            return false;
        }
        if error > 0.0 {
            self.early = None;
            difference(sample.tick, *self.late.get_or_insert(sample.tick)) >= LATE_TICKS
        } else {
            self.late = None;
            ticks_between(*self.early.get_or_insert(now), now) >= DRIFT_TICKS
        }
    }

    /// The estimate at `now`, or `None` before the first observation. A function of the
    /// observations and of the differences between the instants given: `server_tick` is
    /// [`received_time`](Self::received_time) plus half [`round_trip`](Self::round_trip),
    /// rounded to a tick, so the mean transit of the datagrams observed anchors it and the
    /// newest one's does not (D204), and it advances between observations at the tick
    /// rate; `lead_ticks` is half the smoothed round trip plus a jitter margin that rises while the reported margin is under the
    /// target and falls while it is over; `rate_thousandths` stays within
    /// `MAX_RATE_ADJUST_THOUSANDTHS` of 1000; `snap` is set once the drift has been past
    /// `snap_ticks` for long enough to be one, until a margin is within it again or there
    /// is none to tell.
    #[must_use]
    pub fn estimate(&self, now: Instant) -> Option<ClockEstimate> {
        let received = self.received?;
        let half = self.round_trip.unwrap_or(0.0) / 2.0;
        let most = f64::from(MAX_RATE_ADJUST_THOUSANDTHS);
        let adjust = (self.trim + self.error * PROPORTIONAL).clamp(-most, most);
        Some(ClockEstimate {
            server_tick: after(received.tick, received.time(now) + half + 0.5),
            lead_ticks: (half + self.jitter) as f32,
            rate_thousandths: (1000.0 + adjust).round() as u32,
            snap: self.snap,
        })
    }

    /// The smoothed round trip, or `None` before one was measured: what the reliable
    /// channel times its resends by. It is the smoothed mean of the round trips observed,
    /// each with the server's `held` taken off already, and the value `estimate` adds half
    /// of (D204).
    #[must_use]
    pub fn round_trip(&self) -> Option<Duration> {
        let seconds = self.round_trip? / f64::from(TICK_RATE_HZ);
        Some(Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX))
    }

    /// The server time of the state a datagram arriving at `now` would carry, or `None`
    /// before the first observation: `now` in ticks less the mean transit, a datagram's
    /// transit being its arrival less its tick, smoothed over a second or more of the
    /// datagrams observed in tick order. It is what a frame samples the interpolation
    /// buffer behind (D204), and the mean is the point: over a model link a frame six
    /// ticks behind it found a state on either side of its time in 97% of frames with
    /// sixteen entities near, and six ticks behind the least transit in 75%. It keeps its
    /// fraction, advances with `now` at the tick rate, and moves by a quarter of a tick at
    /// the most at an observation, so that at sixty frames a second it never goes back
    /// from one frame to the next; it steps only where the estimate says `snap`. It is
    /// `server_tick` less half the round trip with the fraction kept, on a link of any
    /// asymmetry.
    #[must_use]
    pub fn received_time(&self, now: Instant) -> Option<PresentationTime> {
        let received = self.received?;
        let time = received.time(now);
        let fraction = ((time - time.floor()) * 65536.0) as u16;
        Some(PresentationTime { tick: after(received.tick, time), fraction })
    }

    /// How many times a snap was decided, wrapping: what tells one from the next.
    pub(crate) fn snaps(&self) -> u32 {
        self.snaps
    }
}
