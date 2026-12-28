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
use lactose_sim::{TICK_RATE_HZ, TimeScale};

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
/// The most measurements the reach is the mean of.
const REACH_MEASURED: f64 = 16.0;
/// The longest reach, in periods: a minute. What a server says must not move the lead past
/// what a tick can name.
const MOST_REACH: f64 = 3600.0;
/// The most input datagrams the spacing is the mean of.
const SPACINGS: f64 = 64.0;
/// The most ticks from one input datagram to the next that count: what a frame steps at most.
const MOST_SPACED: u32 = 4;
/// The most ticks of lead kept while the server runs slow: what the rate can bring back.
/// Without a bound a client over a long link was told to snap for as long as that lasted.
const MOST_KEPT: f64 = 4.0;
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
    /// margin the server reports settles here, for a client whose every tick leaves in a
    /// datagram of its own. One whose frames step several ticks, or whose datagrams leave
    /// further apart, is held further ahead ([`ClockEstimator::sent`]).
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
    /// The ticks the server runs in one period of [`TICK_RATE_HZ`]: the replicated scale.
    scale: f64,
    /// The smoothed round trip, in periods.
    round_trip: Option<f64>,
    reach: Reach,
    /// The smoothed ticks from the newest sample of one input datagram to the next one's, and
    /// how many it is the mean of.
    spacing: (f64, f64),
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
    /// Since when they say it is early past the limit, and the least of them since then.
    early: Option<(Instant, i8)>,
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
    /// The newest tick observed, and when.
    newest: Tick,
    heard: Instant,
    /// How many ticks of datagrams the mean is of, at most `TRANSIT_TICKS`.
    ticks: f64,
    /// Since when each transit was past the limit from the mean.
    drifted: Option<Instant>,
}

impl Received {
    fn new(now: Instant, tick: Tick) -> Self {
        Self { at: now, tick, fraction: 0.0, newest: tick, heard: now, ticks: 1.0, drifted: None }
    }

    /// The time at `now`, in ticks after `tick`, of a server that runs at `scale`.
    fn time(&self, now: Instant, scale: f64) -> f64 {
        self.fraction + periods_between(self.at, now) * scale
    }

    /// Has the time at `now` be `time` ticks after `tick`.
    fn set(&mut self, now: Instant, time: f64) {
        self.at = now;
        self.tick = after(self.tick, time);
        self.fraction = time - time.floor();
    }

    /// Moves the mean towards a datagram whose tick is `ahead` of the newest.
    fn observe(&mut self, now: Instant, tick: Tick, ahead: i32, limit: f64, scale: f64) {
        let time = self.time(now, scale);
        let error = f64::from(difference(tick, self.tick)) - time;
        self.ticks = (self.ticks + f64::from(ahead)).min(TRANSIT_TICKS);
        let gain = (f64::from(ahead) / self.ticks).min(1.0);
        let since = (periods_between(self.at, now) * scale).max(0.0);
        let least = -(since * TURNED_BACK).min(MOST_MOVED);
        let time = time + (error * gain).clamp(least, MOST_MOVED);
        self.set(now, time);
        (self.newest, self.heard) = (tick, now);
        self.drifted = if error.abs() > limit { Some(self.drifted.unwrap_or(now)) } else { None };
    }
}

/// How long after the received time's a tick is at the server when an input datagram that
/// leaves now arrives there, in periods: the round trip of a steady link, whatever its
/// asymmetry. A state datagram measures it as its round trip and how far its tick is ahead of
/// the received time, and what the way back did to that one datagram is in both and cancels:
/// so does a wait on a client that stood still, and a delay the received time has yet to follow.
#[derive(Clone, Copy, Debug, Default)]
struct Reach {
    mean: f64,
    /// How many measurements it is the mean of. None: the next replaces it.
    measured: f64,
}

impl Reach {
    fn measure(&mut self, periods: f64) {
        self.measured = (self.measured + 1.0).min(REACH_MEASURED);
        self.mean += (periods - self.mean) / self.measured;
    }
}

/// How far `tick` is after `other`, by wrapping difference: negative when it is before.
fn difference(tick: Tick, other: Tick) -> i32 {
    tick.0.wrapping_sub(other.0) as i32
}

/// The tick `ticks` after `tick`, rounded down.
fn after(tick: Tick, ticks: f64) -> Tick {
    Tick(tick.0.wrapping_add(ticks.floor() as i64 as u32))
}

/// A duration in periods of [`TICK_RATE_HZ`].
fn periods(duration: Duration) -> f64 {
    duration.as_secs_f64() * f64::from(TICK_RATE_HZ)
}

/// From `from` to `to`, negative when `to` is the earlier.
fn periods_between(from: Instant, to: Instant) -> f64 {
    match to.checked_duration_since(from) {
        Some(after) => periods(after),
        None => -periods(from.duration_since(to)),
    }
}

impl ClockEstimator {
    /// An estimator that has observed nothing.
    #[must_use]
    pub fn new(config: ClockConfig) -> Self {
        Self {
            config,
            received: None,
            scale: 1.0,
            round_trip: None,
            reach: Reach::default(),
            spacing: (1.0, 0.0),
            error: 0.0,
            ticks: 0.0,
            trim: 0.0,
            jitter: f64::from(config.target_margin).clamp(0.0, MOST_JITTER),
            late: None,
            early: None,
            snap: false,
            snaps: 0,
        }
    }

    /// The server runs at `scale` from tick `from` on, as a message that arrived at `now`
    /// says (`ServerMessage::TimeScale`, or a full frame for its own tick). Every tick this
    /// estimator speaks of is one of simulation time: at half speed the received time
    /// advances by thirty a second and the lead is half as many ticks, and while the scale is
    /// zero neither moves (architecture section 9.2).
    pub fn time_scale(&mut self, now: Instant, from: Tick, scale: TimeScale) {
        let scale = f64::from(scale.thousandths) / 1000.0;
        if scale == self.scale {
            return;
        }
        if let Some(received) = &mut self.received {
            // The ticks since `from` were counted at the scale before. A datagram of one of
            // them says where the server is; without one it is not past it.
            let time = if difference(received.newest, from) >= 0 {
                f64::from(difference(received.newest, received.tick))
                    + periods_between(received.heard, now) * scale
            } else {
                received.time(now, self.scale).min(f64::from(difference(from, received.tick)))
            };
            received.set(now, time);
        }
        self.scale = scale;
    }

    /// An input datagram left whose newest sample is `ticks` after that of the one before.
    /// The ticks between them waited for it, and if it is lost they wait as long again, so
    /// the margin aimed at is `target_margin` and twice what the mean of `ticks` has over one.
    pub fn sent(&mut self, ticks: u32) {
        let (mean, count) = &mut self.spacing;
        *count = (*count + 1.0).min(SPACINGS);
        *mean += (f64::from(ticks.clamp(1, MOST_SPACED)) - *mean) / *count;
    }

    /// The margin that the datagrams sent ask for, in ticks.
    fn spaced(&self) -> f64 {
        f64::from(self.config.target_margin) + 2.0 * (self.spacing.0 - 1.0)
    }

    /// What the lead keeps, while the server runs slow, of the ticks that full speed takes for
    /// the same way: the return to it is told a flight late.
    fn kept(&self) -> f64 {
        (self.reach.mean * (1.0 - self.scale)).clamp(0.0, MOST_KEPT)
    }

    /// The margin aimed at, in ticks.
    fn target(&self) -> f64 {
        self.spaced() + self.kept()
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
                received.observe(now, sample.tick, ahead, limit, self.scale);
                ahead
            }
        };
        let snap = self.steer(now, sample, ahead, limit);
        let received = self.received.as_mut().expect("observed above");
        // How far the datagram's own transit is from the mean.
        let off = f64::from(difference(sample.tick, received.tick)) - received.fraction;
        if let Some(measured) = sample.round_trip {
            let measured = periods(measured);
            let round_trip = self.round_trip.get_or_insert(measured);
            *round_trip +=
                ((measured - *round_trip) * ROUND_TRIP_GAIN).clamp(-MOST_MOVED, MOST_MOVED);
            if self.scale > 0.0 {
                self.reach.measure((measured + off / self.scale).clamp(0.0, MOST_REACH));
            }
        }
        if received.drifted.is_some_and(|since| periods_between(since, now) >= DRIFT_TICKS) {
            // The server's time at which a datagram arrives there is what it was.
            if self.scale > 0.0 {
                self.reach.mean = (self.reach.mean - off / self.scale).clamp(0.0, MOST_REACH);
            }
            *received = Received::new(now, sample.tick);
        }
        if snap {
            self.snap = true;
            self.snaps = self.snaps.wrapping_add(1);
            (self.error, self.ticks) = (0.0, 0.0);
            (self.late, self.early) = (None, None);
        }
    }

    /// Steers by the margin, and answers whether it says to snap.
    fn steer(&mut self, now: Instant, sample: ClockSample, ahead: i32, limit: f64) -> bool {
        let Some(margin) = sample.margin else {
            (self.snap, self.late, self.early) = (false, None, None);
            (self.error, self.ticks) = (0.0, 0.0);
            return false;
        };
        let target = self.target();
        let error = target - f64::from(margin);
        if error.abs() <= limit {
            (self.snap, self.late, self.early) = (false, None, None);
            let ticks = f64::from(ahead).min(MARGIN_TICKS);
            self.ticks = (self.ticks + ticks).min(MARGIN_TICKS);
            self.error += (error - self.error) * ticks / self.ticks;
            let most = f64::from(MAX_RATE_ADJUST_THOUSANDTHS);
            let lasting = if self.error.abs() <= MOST_LASTING { self.error * ticks } else { 0.0 };
            self.trim = (self.trim + lasting * INTEGRAL).clamp(-most, most);
            let least = self.spaced().clamp(0.0, MOST_JITTER);
            self.jitter = (self.jitter + lasting * JITTER).clamp(least, MOST_JITTER);
            return false;
        }
        // Decided, and not yet taken: a client that takes it tells of no margin from before.
        if self.snap {
            return false;
        }
        if self.late.is_none() && self.early.is_none() {
            // What the link did to begin a drift is in what is measured from here on.
            self.reach.measured = 0.0;
        }
        if error > 0.0 {
            self.early = None;
            difference(sample.tick, *self.late.get_or_insert(sample.tick)) >= LATE_TICKS
        } else {
            self.late = None;
            let (since, least) = self.early.get_or_insert((now, margin));
            if margin < *least {
                // A server that runs the ticks it owes takes a margin down with it.
                (*since, *least) = (now, margin);
            }
            periods_between(*since, now) >= DRIFT_TICKS
        }
    }

    /// The estimate at `now`, or `None` before the first observation. A function of the
    /// observations and of the differences between the instants given: `server_tick` is
    /// [`received_time`](Self::received_time) plus half [`round_trip`](Self::round_trip),
    /// rounded to a tick, so the mean transit of the datagrams observed anchors it and the
    /// newest one's does not (D204), and it advances between observations at the tick
    /// rate; `lead_ticks` is from there to the server's tick when an input datagram that
    /// leaves now arrives, which is the other half of the round trip, and a jitter margin
    /// that rises while the reported margin is under the one aimed at, and falls while it is
    /// over, to that and no lower, so a client moved by it lands on the margin aimed at;
    /// `rate_thousandths` stays within `MAX_RATE_ADJUST_THOUSANDTHS` of 1000; `snap` is set
    /// once the client has been late or early by more than `snap_ticks` for long enough,
    /// until a margin is within it again or there is none to tell.
    #[must_use]
    pub fn estimate(&self, now: Instant) -> Option<ClockEstimate> {
        let received = self.received?;
        // Where the round trip fell and its mean has yet to follow, no more than the reach:
        // the lead is not negative.
        let half = (self.round_trip.unwrap_or(0.0) / 2.0).min(self.reach.mean) * self.scale;
        // A client moved by this lead is to land on the margin aimed at, which the jitter margin
        // follows only from a margin within the limit on.
        let jitter = self.jitter.max(self.spaced().clamp(0.0, MOST_JITTER));
        let most = f64::from(MAX_RATE_ADJUST_THOUSANDTHS);
        let adjust = (self.trim + self.error * PROPORTIONAL).clamp(-most, most);
        Some(ClockEstimate {
            server_tick: after(received.tick, received.time(now, self.scale) + half + 0.5),
            lead_ticks: (self.reach.mean * self.scale - half + self.kept() + jitter) as f32,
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
    /// from one frame to the next. It steps where every transit for sixteen ticks was more
    /// than `snap_ticks` from the mean: a delay that changed, or a server that stood still.
    /// That is no `snap`, which is of the client's clock and which the margins decide, so a
    /// reader is ready for a step, either way, at any frame. It is `server_tick` less half
    /// the round trip with the fraction kept, on a link of any asymmetry.
    #[must_use]
    pub fn received_time(&self, now: Instant) -> Option<PresentationTime> {
        let received = self.received?;
        let time = received.time(now, self.scale);
        let fraction = ((time - time.floor()) * 65536.0) as u16;
        Some(PresentationTime { tick: after(received.tick, time), fraction })
    }

    /// How many times a snap was decided, wrapping: what tells one from the next.
    pub(crate) fn snaps(&self) -> u32 {
        self.snaps
    }
}
