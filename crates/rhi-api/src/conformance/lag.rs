//! A lag sized by time on the device under test. The device tests of `lactose-rhi-vulkan`,
//! `lactose-render-graph` and `lactose-renderer` hold work in flight behind a shader's rounds
//! of a dependent multiply-add, and check that the lag held. A count of rounds sized on one
//! GPU is no time on another: the M1 takes 2^25 of `store.slang`'s rounds in about a second,
//! an RTX 4070 Laptop GPU about a tenth of one, and GPU-assisted validation slows them
//! sixteen times there. A test times the rounds on its own device first, under its own
//! validation, and asks for a time.
//!
//! The rate is the slope of two runs, one of twice the other's rounds, so that a cost every
//! run pays (the submit, a validator's work there, the wake from the wait) and a first run's
//! own (a queue's first submit) cancel, and the lag is the work's time alone. Both runs are
//! made twice and the shorter of each kept, and their difference must itself reach a third
//! of the 50 ms the later run was accepted at, or the doubling goes on: a stall the host
//! makes in one run is in neither shorter time, and a run accepted only for a stall, early
//! where the work is a few milliseconds, gives a difference too small to size a lag from.
//! A stall in both of the shorter run's times is in its shorter time, and shortens the
//! difference by itself; the run of half the shorter one's rounds is made twice too, and the
//! rate is the longer of the two slopes, above the shorter run and twice the one below it,
//! so that such a stall, which lengthens the slope below by twice itself, errs the lag
//! short. Nor is the rate slower than the least time a round of any run of 1 ms or more: the
//! host's time holds the work's, so that floor lengthens only a lag shorter than its work,
//! where a run accepted for a stall, and stalled again when made again, sized a second's lag
//! at a few hundredths of one. A lag errs long only where the host stalls all four times of
//! the two lower runs, the lowest more: past 2 s for the longest lag, both of the shorter
//! run's by more than a quarter of its work (about 8 ms on the M1) and both of the lowest by
//! more than that and an eighth of the work again (about 12 ms). On a loaded M1, a stall in
//! the later run alone had halved a lag; in an early run, before the hold, it could size one
//! past 2 s, and in both times of the shorter run, before the slope below it, it did.

use std::fmt;
use std::time::{Duration, Instant};

use super::kit::PATIENCE;
use crate::{
    BufferDesc, BufferReach, BufferState, BufferTransition, BufferUsage, ComputePass,
    ComputePipelineHandle, Device, MemoryClass, PassReach, QueueRole, Sharing, StateOn, Submit,
    TimelinePoint,
};

/// The least time the later run of the two the rate is taken from must take, so that the
/// host's jitter of a few milliseconds is a small part of their difference.
const TIMED: Duration = Duration::from_millis(50);

/// How much longer than the run before it the later run must take: a run that grew less
/// than this with twice the rounds is mostly a cost that is not the work's, such as a slow
/// first submit, and the timing goes on.
const GROWTH: f64 = 1.5;

/// The run that ends the timing whether or not it grew: past it a run comes nearer the 2 s
/// after which Windows resets a GPU that has not finished its work. Its rate is its own
/// rounds against its whole time, which counts the host's share as the work's, so the lag is
/// short rather than long. The first run, which has no run before it to grow on, is made once
/// more at its own rounds where it reaches this, and ends the timing only if the shorter of
/// its two times does, so that a stall in it alone does not size the lag. The remake is no
/// more work than a run that has ended.
const LONGEST_RUN: Duration = Duration::from_millis(400);

/// The least time of a run the floor on a rate counts, so that the clock's resolution is no
/// part of a run's time a round that matters.
const FLOORED: Duration = Duration::from_millis(1);

/// The rounds [`LagRate::store`] times from: about 2 ms on the M1.
const STORE_FIRST: u32 = 1 << 16;

/// The variable that names the rounds a timed run starts from in place of the caller's, so
/// that a run can start from a lag far too short on any machine. `cargo xtask gpu` clears
/// it.
const FIRST_VARIABLE: &str = "LACTOSE_LAG_FIRST_ROUNDS";

/// How fast a lagging work's rounds run on the device under test: `rounds` more of them took
/// `took` longer, from one run to a run of twice its rounds, each timed by the host from its
/// submit to the end of its wait. Printed as `R rounds in T`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LagRate {
    rounds: u32,
    took: Duration,
}

/// The rounds of a lag that last a time at a [`LagRate`] ([`LagRate::lag`]), with what they
/// were sized from, for a check of the lag to print. Printed as `N rounds for T at R rounds
/// in T'`, and where the rounds a word holds were too few, with what they last.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Lag {
    rounds: u32,
    lasting: Duration,
    rate: LagRate,
    capped: bool,
}

impl LagRate {
    /// The longest lag a test asks for: under the 2 s after which Windows resets a GPU that
    /// has not finished its work, with a margin for a rate timed at a higher clock than the
    /// lag runs at.
    pub const LONGEST: Duration = Duration::from_millis(1500);

    /// Times `run`, which submits the work at the rounds it is given, waits for it and
    /// returns the host's time from the submit to the wait's end: from `first` rounds, or
    /// the rounds `LACTOSE_LAG_FIRST_ROUNDS` names, doubled until a run takes 50 ms and 1.5
    /// times the run before it. Both are then run again, and where the difference of the
    /// shorter time of each is at least a third of 50 ms, the run of half the earlier's
    /// rounds is run again too, and the rate is the longer of that difference and twice the
    /// difference below it, of the earlier run's shorter time and the half run's; otherwise
    /// the doubling goes on from the later run's shorter time. A run of 400 ms that is not
    /// such a run ends the timing at its own rate, and so does a run past `u32::MAX / 2`
    /// rounds; the first run, where it takes 400 ms, is made again first, and its shorter
    /// time is the one that ends the timing or is doubled from. The rate is no slower than
    /// the least time a round of any run of 1 ms or more. Prints each run and the rate.
    ///
    /// # Panics
    ///
    /// Where `first` is zero, or `LACTOSE_LAG_FIRST_ROUNDS` is set and is not a count of
    /// rounds above zero.
    pub fn time(first: u32, mut run: impl FnMut(u32) -> Duration) -> Self {
        assert!(first > 0, "a lag is timed from one round or more");
        let first = match std::env::var(FIRST_VARIABLE) {
            Ok(text) => match text.parse::<u32>() {
                Ok(rounds) if rounds > 0 => rounds,
                _ => panic!("{FIRST_VARIABLE}={text}: not a count of rounds above zero"),
            },
            Err(std::env::VarError::NotPresent) => first,
            Err(std::env::VarError::NotUnicode(text)) => {
                panic!("{FIRST_VARIABLE}={text:?}: not a count of rounds above zero")
            }
        };
        let rate = Self::time_from(first, |rounds| {
            let took = run(rounds);
            eprintln!("a lag's timing run: {rounds} rounds in {took:?}");
            took
        });
        eprintln!("a lag's rounds timed from {first}: {rate}");
        rate
    }

    fn time_from(first: u32, mut run: impl FnMut(u32) -> Duration) -> Self {
        // The host's time holds the work's, so the least time a round of any run is never
        // under the work's own: a rate no slower than it is never a lag longer than the work.
        let mut least: Option<Self> = None;
        let rate = Self::slope_from(first, |rounds| {
            let took = run(rounds);
            let timed = Self { rounds, took };
            if took >= FLOORED && least.is_none_or(|least| timed.faster_than(least)) {
                least = Some(timed);
            }
            took
        });
        match least {
            Some(least) if least.faster_than(rate) => {
                let nanos =
                    least.took.as_nanos() * u128::from(rate.rounds) / u128::from(least.rounds);
                let took = Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX));
                Self { rounds: rate.rounds, took }
            }
            _ => rate,
        }
    }

    /// Whether this rate's time a round is less than `other`'s.
    fn faster_than(self, other: Self) -> bool {
        self.took.as_nanos() * u128::from(other.rounds)
            < other.took.as_nanos() * u128::from(self.rounds)
    }

    fn slope_from(first: u32, mut run: impl FnMut(u32) -> Duration) -> Self {
        let mut rounds = first;
        // The times of the two runs before this one: of half its rounds, and of a quarter.
        let mut before: Option<Duration> = None;
        let mut earlier: Option<Duration> = None;
        loop {
            let mut took = run(rounds);
            let mut prior = before;
            if before.is_none() && took >= LONGEST_RUN {
                // The first run has no run before it to show that its time is its work's: a
                // stall the host made in it would end the timing at its rate. It is made once
                // more, at rounds whose work has already ended once, and the shorter stands.
                took = took.min(run(rounds));
            }
            if let Some(before) = before
                && took >= TIMED
                && took >= before.mul_f64(GROWTH)
            {
                let short = before.min(run(rounds / 2));
                let long = took.min(run(rounds));
                if long > short && long - short >= TIMED / 3 {
                    // A stall in both of the shorter run's times shortens the slope above it
                    // by the stall and lengthens twice the slope below it by twice that, so
                    // the longer of the two errs short. The run below is made again, so that
                    // one stall in it does not make that slope the shorter.
                    let earlier = (rounds >= 4).then(|| {
                        let again = run(rounds / 4);
                        earlier.map_or(again, |earlier: Duration| earlier.min(again))
                    });
                    let below = earlier.filter(|&earlier| short > earlier);
                    let work = below
                        .map_or(long - short, |earlier| (long - short).max((short - earlier) * 2));
                    return Self { rounds: rounds / 2, took: work };
                }
                // The run was accepted for a stall the host made in it or the run before:
                // made again, the two differ by less than the acceptance implied, a
                // difference the host's jitter is too large a part of. The timing goes on
                // from the later run's shorter time.
                took = long;
                prior = Some(short);
            }
            if took >= LONGEST_RUN || rounds > u32::MAX / 2 {
                return Self { rounds, took };
            }
            earlier = prior;
            before = Some(took);
            rounds *= 2;
        }
    }

    /// Times one invocation of `store.slang`, whose pipeline `store` is, on `role`'s queue of
    /// `device`, each run a submit of its own, as a test's lagging dispatch is. The queue
    /// must have nothing pending that waits on the caller.
    ///
    /// # Panics
    ///
    /// Where a call a run makes fails, or a run is not seen to end within 20 s.
    pub fn store(device: &dyn Device, store: ComputePipelineHandle, role: QueueRole) -> Self {
        let timeline = device.create_timeline(0).expect("the lag rate's timeline");
        let on = |state| StateOn { state, queue: role };
        let mut value = 0;
        let rate = Self::time(STORE_FIRST, |rounds| {
            value += 1;
            let scratch = device
                .create_buffer(&BufferDesc {
                    label: "lag rate",
                    size: 4,
                    usage: BufferUsage::DEVICE_ADDRESS,
                    memory: MemoryClass::Device,
                    sharing: Sharing::Exclusive,
                })
                .expect("the lag rate's buffer");
            let mut encoder = device.create_encoder(role, "lag rate").expect("an encoder");
            encoder.transition_buffers(&[BufferTransition {
                buffer: scratch,
                from: on(BufferState::Undefined),
                to: on(BufferState::ShaderWrite),
            }]);
            let declared = [BufferReach { buffer: scratch, state: BufferState::ShaderWrite }];
            encoder.begin_compute_pass(&ComputePass {
                label: "lag rate",
                reach: PassReach { slots: &[], buffers: &declared },
            });
            encoder.bind_compute_pipeline(store);
            // `store.slang`'s block: one word of 7, after `rounds` rounds.
            encoder.push_address(0, scratch, 0);
            encoder.push_bytes(8, &1u32.to_le_bytes());
            encoder.push_bytes(12, &rounds.to_le_bytes());
            encoder.push_bytes(16, &7u32.to_le_bytes());
            encoder.dispatch([1, 1, 1]);
            encoder.end_pass();
            let point = TimelinePoint { timeline, value };
            // An encoder's drop waits for its submit: it is kept until the point is reached.
            let mut encoders = [encoder];
            let start = Instant::now();
            let submit = Submit { encoders: &mut encoders, waits: &[], signals: &[point] };
            device.submit(role, submit).expect("the lag rate's submit");
            let ended = device.wait_timeline(point, PATIENCE).expect("the lag rate's wait");
            let took = start.elapsed();
            assert!(ended, "the lag rate's run of {rounds} rounds did not end in {PATIENCE:?}");
            drop(encoders);
            device.destroy_buffer(scratch).expect("the lag rate's buffer destroyed");
            took
        });
        device.destroy_timeline(timeline).expect("the lag rate's timeline destroyed");
        rate
    }

    /// The lag of the rounds that last `lasting` at this rate: at least one round, and at
    /// most `u32::MAX`, the most a push block's word holds, which it says where it binds.
    ///
    /// # Panics
    ///
    /// Where `lasting` is past [`LONGEST`](Self::LONGEST).
    pub fn lag(self, lasting: Duration) -> Lag {
        assert!(
            lasting <= Self::LONGEST,
            "a lag of {lasting:?} is past the longest a test asks for, {:?}",
            Self::LONGEST
        );
        let wanted = self.rounds_for(lasting);
        let rounds = u32::try_from(wanted).unwrap_or(u32::MAX).max(1);
        let lag = Lag { rounds, lasting, rate: self, capped: wanted > u128::from(u32::MAX) };
        if lag.capped {
            eprintln!("a lag's rounds capped: {lag}");
        }
        lag
    }

    fn rounds_for(self, lasting: Duration) -> u128 {
        (u128::from(self.rounds) * lasting.as_nanos()).div_ceil(self.took.as_nanos().max(1))
    }
}

impl fmt::Display for LagRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} rounds in {:?}", self.rounds, self.took)
    }
}

impl Lag {
    /// The rounds to push.
    #[must_use]
    pub fn rounds(self) -> u32 {
        self.rounds
    }

    /// Whether the rounds a word holds were too few for the time asked, so the lag is
    /// shorter.
    #[must_use]
    pub fn capped(self) -> bool {
        self.capped
    }
}

impl fmt::Display for Lag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} rounds for {:?} at {}", self.rounds, self.lasting, self.rate)?;
        if self.capped {
            let wanted = self.rate.rounds_for(self.lasting);
            let lasting = self.lasting.mul_f64(f64::from(u32::MAX) / wanted as f64);
            write!(f, ", the most a word holds: about {lasting:?}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device whose rounds take `picoseconds` each, every run paying `each` more and the
    /// first run `first` more again.
    fn device(picoseconds: u64, each: Duration, first: Duration) -> impl FnMut(u32) -> Duration {
        let mut cold = true;
        move |rounds| {
            let extra = if std::mem::take(&mut cold) { first } else { Duration::ZERO };
            each + extra + Duration::from_nanos(u64::from(rounds) * picoseconds / 1000)
        }
    }

    /// The work of `lag`'s rounds on a device of `picoseconds` a round.
    fn work(lag: Lag, picoseconds: u64) -> Duration {
        Duration::from_nanos(u64::from(lag.rounds()) * picoseconds / 1000)
    }

    /// The rate [`LagRate::time_from`] times from `run` on a device of `picoseconds` a round,
    /// checked against the rate the same runs give without the floor: where the floor binds,
    /// it lengthens a lag, and to no more than the work of the time asked.
    fn floored(first: u32, picoseconds: u64, mut run: impl FnMut(u32) -> Duration) -> LagRate {
        let mut runs = Vec::new();
        let rate = LagRate::time_from(first, |rounds| {
            let took = run(rounds);
            runs.push((rounds, took));
            took
        });
        let mut again = runs.iter();
        let slope = LagRate::slope_from(first, |rounds| {
            let &(made, took) = again.next().expect("the same runs");
            assert_eq!(made, rounds, "the same runs");
            took
        });
        if rate != slope {
            for lasting in [Duration::from_secs(1), LagRate::LONGEST] {
                let (lag, unfloored) = (rate.lag(lasting), slope.lag(lasting));
                assert!(lag.rounds() >= unfloored.rounds(), "{lag} against {unfloored}");
                let most = lasting + Duration::from_micros(1);
                assert!(work(lag, picoseconds) <= most, "{lag} against {unfloored}");
            }
        }
        rate
    }

    /// The M1's rate under either driver, about 30 ns a round, and a GPU a hundred times it.
    const M1: u64 = 30_000;
    const HUNDREDFOLD: u64 = 300;

    #[test]
    fn a_run_too_short_to_time_is_doubled_until_it_is_timed() {
        let mut tried = Vec::new();
        let mut run = device(M1, Duration::ZERO, Duration::ZERO);
        let rate = LagRate::time_from(1, |rounds| {
            tried.push(rounds);
            run(rounds)
        });
        assert_eq!(tried.first(), Some(&1));
        let (doubled, again) = tried.split_at(tried.len() - 3);
        assert!(doubled.windows(2).all(|pair| pair[1] == 2 * pair[0]), "{tried:?}");
        let last = doubled.last().copied().expect("a run");
        assert_eq!(again, [last / 2, last, last / 4], "the last three runs made again");
        assert_eq!(rate.rounds, last / 2, "the rate is the last two runs' difference");
        assert!(rate.took >= TIMED / 2 && rate.took < TIMED, "{rate:?}");
    }

    #[test]
    fn a_rate_timed_from_one_round_sizes_a_lag_as_one_timed_from_the_usual_start() {
        let second = Duration::from_secs(1);
        let fast = |first| {
            LagRate::time_from(first, device(HUNDREDFOLD, Duration::ZERO, Duration::ZERO))
                .lag(second)
        };
        let (usual, short) = (fast(STORE_FIRST), fast(1));
        assert!(!usual.capped() && !short.capped(), "{usual} and {short}");
        for lag in [usual, short] {
            let work = work(lag, HUNDREDFOLD);
            assert!(work.abs_diff(second) <= second / 100, "{lag}: {work:?} of work");
        }
    }

    #[test]
    fn a_cost_of_every_run_or_of_the_first_does_not_shorten_the_lag() {
        let second = Duration::from_secs(1);
        let costly = Duration::from_millis(60);
        for picoseconds in [M1, HUNDREDFOLD] {
            for (each, first) in [(costly, Duration::ZERO), (Duration::ZERO, costly)] {
                let lag = LagRate::time_from(STORE_FIRST, device(picoseconds, each, first));
                let lag = lag.lag(second);
                let work = work(lag, picoseconds);
                let what = format!("{picoseconds} ps a round, {each:?} a run, {first:?} first");
                assert!(work.abs_diff(second) <= second / 50, "{what}: {lag}, {work:?} of work");
            }
        }
    }

    /// As a loaded M1 did: one run 34 ms longer than its work, the later of the two the
    /// rate is taken from, or the earlier.
    #[test]
    fn a_stall_in_one_run_does_not_move_the_lag() {
        let second = Duration::from_secs(1);
        for stalled in [1 << 20, 1 << 21] {
            let mut run = device(M1, Duration::ZERO, Duration::ZERO);
            let mut stall = Some(Duration::from_millis(34));
            let rate = LagRate::time_from(STORE_FIRST, |rounds| {
                let took = run(rounds);
                if rounds == stalled { took + stall.take().unwrap_or_default() } else { took }
            });
            let lag = rate.lag(second);
            let work = work(lag, M1);
            assert!(work.abs_diff(second) <= second / 50, "{stalled}: {lag}, {work:?} of work");
        }
    }

    /// As the review's model found the defect: on a GPU ten times the M1, a 55 ms stall in
    /// the 2^17 run ends the doubling there, and both times the 2^16 run is made the host
    /// takes 0.1 ms more, half its work. Their difference would size a lag twice too long,
    /// past 2 s for the longest; the timing goes on instead.
    #[test]
    fn a_stall_in_an_early_run_does_not_end_the_timing() {
        let second = Duration::from_secs(1);
        let tenfold = M1 / 10;
        let mut run = device(tenfold, Duration::from_millis(1), Duration::ZERO);
        let mut runs = Vec::new();
        let rate = LagRate::time_from(STORE_FIRST, |rounds| {
            let mut took = run(rounds);
            match runs.len() {
                0 | 2 => took += Duration::from_micros(100),
                1 => took += Duration::from_millis(55),
                _ => {}
            }
            runs.push(rounds);
            took
        });
        assert_eq!(runs[..4], [1 << 16, 1 << 17, 1 << 16, 1 << 17], "{runs:?}");
        assert!(runs[4..].iter().all(|&rounds| rounds > 1 << 17), "{runs:?}");
        let lag = rate.lag(second);
        let work = work(lag, tenfold);
        assert!(work.abs_diff(second) <= second / 20, "{lag}, {work:?} of work");
    }

    /// As the review's model and an M1 found: a stall in both of the times of the shorter run
    /// the rate is taken from, which the slope above it loses, and another in the first time
    /// of the later run, at the M1's rate and at ten times it. No lag of
    /// [`LagRate::LONGEST`] is longer than the time asked; before the slope below the shorter
    /// run was taken, one was 2.2 s of work, and on the M1 one ran past 2 s. Nor is one where
    /// the run below the shorter is stalled too, in its first time alone, by more again: made
    /// once, its time would shorten the slope below as well.
    #[test]
    fn stalls_in_both_times_of_one_run_make_a_lag_short_never_long() {
        for (picoseconds, shorter) in [(M1, 1u32 << 20), (M1 / 10, 1 << 23)] {
            let each = Duration::from_millis(1);
            let shorter_work = Duration::from_nanos(u64::from(shorter) * picoseconds / 1000);
            let stall = shorter_work / 4;
            let below = stall + shorter_work / 8 + Duration::from_millis(2);
            let mut run = device(picoseconds, each, Duration::ZERO);
            let mut first_below = true;
            let rate = floored(STORE_FIRST, picoseconds, |rounds| {
                let took = run(rounds);
                if rounds == shorter {
                    took + stall
                } else if rounds == shorter / 2 && std::mem::take(&mut first_below) {
                    took + below
                } else {
                    took
                }
            });
            assert_eq!(rate.rounds, shorter, "{rate}");
            let lag = rate.lag(LagRate::LONGEST);
            let most = LagRate::LONGEST.mul_f64(1.001);
            assert!(work(lag, picoseconds) <= most, "{picoseconds} ps: {lag}");
        }
        for picoseconds in [M1, M1 / 10] {
            for shift in 16..31 {
                let stalled = 1u32 << shift;
                for stall in [1, 2, 5, 8, 10, 15, 20].map(Duration::from_millis) {
                    for later in [0, 20, 55].map(Duration::from_millis) {
                        let mut run = device(picoseconds, Duration::from_millis(1), Duration::ZERO);
                        let mut first_later = true;
                        let rate = floored(STORE_FIRST, picoseconds, |rounds| {
                            let took = run(rounds);
                            if rounds == stalled {
                                took + stall
                            } else if rounds == 2 * stalled && std::mem::take(&mut first_later) {
                                took + later
                            } else {
                                took
                            }
                        });
                        let lag = rate.lag(LagRate::LONGEST);
                        let work = work(lag, picoseconds);
                        let what = format!(
                            "{picoseconds} ps, {stall:?} on {stalled} rounds, {later:?} on the next"
                        );
                        assert!(work <= LagRate::LONGEST.mul_f64(1.001), "{what}: {lag}, {work:?}");
                    }
                }
            }
        }
    }

    /// One stall in any run, or two in any two, of a host that pays 1 ms and up to 2 ms of
    /// jitter a run, at the M1's rate and at ten and a hundred times it: no lag of
    /// [`LagRate::LONGEST`] is work of 2 s, and no lag of a second is more than 15 % long. One
    /// stall, as the review's model put 55 ms in the early runs and CI's lavapipe 470 ms in the
    /// first, leaves a lag of a second within 0.9 and 1.15 s, up to three times
    /// [`LONGEST_RUN`]: the longer of two slopes, each with the host's jitter, errs short, as
    /// far as the least time a round of a run allows. Two can make a lag short, never long: two
    /// of [`LONGEST_RUN`] or more, in the first run and its remake, end the timing at the
    /// shorter's own rate.
    #[test]
    fn one_or_two_stalls_in_any_runs_keep_the_longest_lag_under_two_seconds() {
        let second = Duration::from_secs(1);
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
        let mut jitter = move || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            Duration::from_nanos((seed >> 33) % 2_000_001)
        };
        let single = (0..24).map(|at| (at, None));
        let pairs = (0..24).flat_map(|at| (at + 1..24).map(move |next| (at, Some(next))));
        let placings: Vec<_> = single.chain(pairs).collect();
        for picoseconds in [M1, M1 / 10, HUNDREDFOLD] {
            for stall in [8, 10, 20, 55, 150, 350, 400, 450, 1200].map(Duration::from_millis) {
                let mut seen = [(f64::MAX, 0.0f64); 2];
                for &(at, next) in &placings {
                    for _ in 0..if next.is_none() { 20 } else { 4 } {
                        let mut run = device(picoseconds, Duration::from_millis(1), Duration::ZERO);
                        let mut runs = 0;
                        let rate = floored(STORE_FIRST, picoseconds, |rounds| {
                            let mut took = run(rounds) + jitter();
                            if runs == at || Some(runs) == next {
                                took += stall;
                            }
                            runs += 1;
                            took
                        });
                        let longest = rate.lag(LagRate::LONGEST);
                        let what = format!("{picoseconds} ps, {stall:?} at runs {at} and {next:?}");
                        let most = work(longest, picoseconds);
                        assert!(most < Duration::from_secs(2), "{what}: {longest}, {most:?}");
                        let lag = rate.lag(second);
                        let ratio = work(lag, picoseconds).as_secs_f64();
                        assert!(ratio <= 1.15, "{what}: {lag}");
                        if next.is_none() {
                            assert!(ratio >= 0.9, "{what}: {lag}");
                        }
                        let (low, high) = &mut seen[usize::from(next.is_some())];
                        *low = low.min(ratio);
                        *high = high.max(ratio);
                    }
                }
                let [(low, high), (low_two, high_two)] = seen;
                eprintln!(
                    "{picoseconds} ps, {stall:?}: a second's lag {low:.3} s to {high:.3} s after \
                     one stall, {low_two:.3} s to {high_two:.3} s after two"
                );
            }
        }
    }

    /// The short side's mechanism, the mirror of an early stall: a stall of 55 ms in both
    /// times of the 2^17 run, which the doubling accepts for it, so that the difference passes
    /// the hold and the slope is the stall. Without the floor a lag of a second is under a
    /// quarter of one; with it, no shorter than the least time a round of any run gives, at
    /// the M1's rate and at ten and a hundred times it.
    #[test]
    fn a_rate_is_no_slower_than_the_least_time_a_round_of_any_run() {
        let second = Duration::from_secs(1);
        for picoseconds in [M1, M1 / 10, HUNDREDFOLD] {
            let stalled_device = || {
                let mut run = device(picoseconds, Duration::from_millis(1), Duration::ZERO);
                move |rounds| {
                    let took = run(rounds);
                    if rounds == 2 * STORE_FIRST { took + Duration::from_millis(55) } else { took }
                }
            };
            let mut runs = Vec::new();
            let mut stalled = stalled_device();
            let rate = floored(STORE_FIRST, picoseconds, |rounds| {
                let took = stalled(rounds);
                runs.push((rounds, took));
                took
            });
            let slope = LagRate::slope_from(STORE_FIRST, stalled_device());
            let unfloored = work(slope.lag(second), picoseconds);
            assert!(unfloored < second / 4, "{picoseconds} ps: {}", slope.lag(second));
            let bound = runs
                .iter()
                .filter(|&&(_, took)| took >= FLOORED)
                .map(|&(rounds, took)| {
                    let work = Duration::from_nanos(u64::from(rounds) * picoseconds / 1000);
                    work.as_secs_f64() / took.as_secs_f64()
                })
                .fold(0.0, f64::max);
            let lag = rate.lag(second);
            let floored = work(lag, picoseconds).as_secs_f64();
            assert!(floored >= bound * 0.999_999, "{picoseconds} ps: {lag}, under {bound:.3} s");
            let unfloored = unfloored.as_secs_f64();
            eprintln!("{picoseconds} ps: a second's lag {unfloored:.3} s, floored {floored:.3} s");
        }
    }

    /// As CI's lavapipe did: its first run of 2^16 rounds took 472 ms, at least fifty times its
    /// work and, by the same job's other tests, some six hundred, and a lag of a second sized at
    /// that run's own rate ended inside a 300 ms pause sixteen times over. A first run that reaches
    /// [`LONGEST_RUN`] is made again, and the timing goes on from the shorter time, at the M1's
    /// rate and at ten and a hundred times it.
    #[test]
    fn a_stall_in_the_first_run_is_made_again_and_does_not_size_the_lag() {
        let second = Duration::from_secs(1);
        for picoseconds in [M1, M1 / 10, HUNDREDFOLD] {
            for stall in [400, 450, 1200].map(Duration::from_millis) {
                let mut run = device(picoseconds, Duration::from_millis(1), Duration::ZERO);
                let mut runs = Vec::new();
                let rate = floored(STORE_FIRST, picoseconds, |rounds| {
                    let took = run(rounds);
                    runs.push(rounds);
                    if runs.len() == 1 { took + stall } else { took }
                });
                let what = format!("{picoseconds} ps, {stall:?} on the first run");
                let made_again = [STORE_FIRST, STORE_FIRST, 2 * STORE_FIRST];
                assert!(runs.starts_with(&made_again), "{what}: runs of {runs:?}, {rate}");
                let lag = rate.lag(second);
                let ratio = work(lag, picoseconds).as_secs_f64();
                assert!((0.9..=1.15).contains(&ratio), "{what}: {lag}, {ratio:.3} s of work");
            }
        }
    }

    #[test]
    fn a_long_run_that_did_not_grow_ends_the_timing_at_its_own_rate() {
        let mut runs = 0;
        let rate = LagRate::time_from(STORE_FIRST, |_| {
            runs += 1;
            LONGEST_RUN
        });
        assert_eq!(rate, LagRate { rounds: STORE_FIRST, took: LONGEST_RUN });
        assert_eq!(runs, 2, "the first run made again");
        let mut runs = 0;
        let rate = LagRate::time_from(STORE_FIRST, |_| {
            runs += 1;
            if runs == 1 { Duration::from_millis(300) } else { LONGEST_RUN }
        });
        assert_eq!(rate, LagRate { rounds: 2 * STORE_FIRST, took: LONGEST_RUN });
        assert_eq!(runs, 2, "a later long run is not made again");
    }

    #[test]
    fn a_lag_is_sized_by_time() {
        let rate = LagRate { rounds: 1 << 21, took: Duration::from_millis(64) };
        assert_eq!(rate.lag(Duration::from_millis(64)).rounds(), 1 << 21);
        assert_eq!(rate.lag(Duration::from_millis(1024)).rounds(), 1 << 25);
        assert_eq!(rate.lag(Duration::ZERO).rounds(), 1, "at least one round");
        let text = rate.lag(Duration::from_millis(64)).to_string();
        assert_eq!(text, "2097152 rounds for 64ms at 2097152 rounds in 64ms");
    }

    #[test]
    #[should_panic(expected = "past the longest a test asks for")]
    fn a_lag_past_the_longest_is_refused() {
        let rate = LagRate { rounds: 1 << 21, took: Duration::from_millis(64) };
        let _ = rate.lag(Duration::from_secs(2));
    }

    #[test]
    fn a_device_that_ends_every_count_at_once_stops_at_the_cap_and_says_so() {
        let rate = LagRate::time_from(1, |_| Duration::from_micros(10));
        assert!(rate.rounds > u32::MAX / 2, "{rate:?}");
        let lag = rate.lag(Duration::from_secs(1));
        assert_eq!(lag.rounds(), u32::MAX);
        assert!(lag.capped(), "{lag}");
        assert!(lag.to_string().contains("the most a word holds: about"), "{lag}");
        let fits = LagRate { rounds: 1 << 21, took: Duration::from_millis(64) };
        assert!(!fits.lag(Duration::from_secs(1)).capped());
    }
}
