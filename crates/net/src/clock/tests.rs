//! The estimator by hand, over what a server's ticks may do. The proofs over the clock script
//! and the link are `client::tests`'.

use std::time::{Duration, Instant};

use lactose_core::Tick;

use super::{ClockConfig, ClockEstimator, ClockSample, MOST_MOVED};
use crate::random::Draws;

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);

/// An estimator and the instants of one client, whose datagrams come by hand.
struct Hand {
    estimator: ClockEstimator,
    base: Instant,
    margin: i8,
}

impl Hand {
    fn new() -> Self {
        Self {
            estimator: ClockEstimator::new(ClockConfig::default()),
            base: Instant::now(),
            margin: ClockConfig::default().target_margin,
        }
    }

    fn at(&self, tick: u32) -> Instant {
        self.base + TICK * tick
    }

    /// The datagram of server tick `tick` arrives at `at`, in ticks of the client's.
    fn hear(&mut self, at: u32, tick: u32) {
        let sample = ClockSample { tick: Tick(tick), round_trip: None, margin: Some(self.margin) };
        self.estimator.observe(self.at(at), sample);
    }

    /// The received time at `at`, less `tick`.
    fn received(&self, at: u32, tick: u32) -> f64 {
        let time = self.estimator.received_time(self.at(at)).expect("observed");
        f64::from(time.tick.0.wrapping_sub(tick) as i32) + f64::from(time.fraction) / 65536.0
    }

    fn snap(&self, at: u32) -> bool {
        self.estimator.estimate(self.at(at)).expect("observed").snap
    }

    /// Every second tick of `from..to`, each `transit` ticks after it.
    fn steady(&mut self, ticks: std::ops::Range<u32>, transit: u32) {
        for tick in ticks.step_by(2) {
            self.hear(tick + transit, tick);
        }
    }
}

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() < 0.01
}

#[test]
fn nothing_is_estimated_before_the_first_datagram() {
    let mut hand = Hand::new();
    let now = hand.at(0);
    assert_eq!(hand.estimator.estimate(now), None);
    assert_eq!(hand.estimator.received_time(now), None);
    hand.hear(10, 100);
    assert_eq!(hand.estimator.round_trip(), None);
    assert!(close(hand.received(10, 100), 0.0));
    assert!(close(hand.received(25, 115), 0.0), "it advances with the instants");
    assert!(close(hand.received(5, 95), 0.0), "an instant before the observation too");
    let estimate = hand.estimator.estimate(hand.at(10)).expect("observed");
    assert_eq!((estimate.server_tick, estimate.rate_thousandths), (Tick(100), 1000));
    assert_eq!(estimate.lead_ticks, 2.0, "the margin asked for");
    assert!(!estimate.snap);
}

#[test]
fn the_round_trip_is_a_smoothed_mean_and_half_of_it_is_the_way_back() {
    let mut hand = Hand::new();
    for tick in (0..200).step_by(2) {
        // Six and ten ticks in turn.
        let round_trip = Some(TICK * if tick % 4 == 0 { 6 } else { 10 });
        let sample = ClockSample { tick: Tick(tick), round_trip, margin: Some(2) };
        hand.estimator.observe(hand.at(tick + 3), sample);
    }
    let round_trip = hand.estimator.round_trip().expect("measured").as_secs_f64() * 60.0;
    assert!((round_trip - 8.0).abs() < 0.3, "{round_trip}");
    let estimate = hand.estimator.estimate(hand.at(203)).expect("observed");
    assert_eq!(estimate.server_tick, Tick(204));
    assert!((f64::from(estimate.lead_ticks) - round_trip / 2.0 - 2.0).abs() < 0.01);
}

/// A datagram that is not after the newest is not observed, whatever it says.
#[test]
fn a_datagram_out_of_order_tells_nothing() {
    let mut hand = Hand::new();
    hand.steady(0..100, 3);
    let before = format!("{:?}", hand.estimator);
    for tick in [98, 97, 10, 98_u32.wrapping_sub(1 << 31)] {
        let round_trip = Some(TICK * 500);
        let sample = ClockSample { tick: Tick(tick), round_trip, margin: Some(-100) };
        hand.estimator.observe(hand.at(140), sample);
        assert_eq!(format!("{:?}", hand.estimator), before);
    }
}

/// The steering's signs and bounds: a client under the margin is sped up and led further, one
/// over it is slowed, and neither past the most a rate adjusts.
#[test]
fn a_margin_off_the_target_is_steered_to_it() {
    for (margin, faster) in [(-1, true), (5, false)] {
        let mut hand = Hand::new();
        hand.margin = margin;
        hand.steady(0..8, 3);
        let mut last = hand.estimator.estimate(hand.at(9)).expect("observed");
        hand.steady(8..4000, 3);
        let estimate = hand.estimator.estimate(hand.at(4001)).expect("observed");
        assert_eq!(estimate.rate_thousandths, if faster { 1030 } else { 970 });
        assert_eq!(last.rate_thousandths > 1000, faster);
        assert!(!estimate.snap && hand.estimator.snaps() == 0, "within the limit");
        // An error the trim takes in: one tick, and the lead rises for the client under it.
        hand.margin = if faster { 1 } else { 3 };
        hand.estimator = ClockEstimator::new(ClockConfig::default());
        hand.steady(0..8, 3);
        last = hand.estimator.estimate(hand.at(9)).expect("observed");
        hand.steady(8..400, 3);
        let lead = hand.estimator.estimate(hand.at(401)).expect("observed").lead_ticks;
        if faster {
            assert!(lead > last.lead_ticks + 0.5, "{lead}");
            hand.margin = 3;
            hand.steady(400..800, 3);
            let fallen = hand.estimator.estimate(hand.at(801)).expect("observed").lead_ticks;
            assert!(fallen < lead - 0.5, "{fallen} after {lead}");
        } else {
            assert_eq!(lead, 2.0, "never under the margin asked for");
        }
    }
}

/// What waited out a gap arrives together: each says it is late, and between them they turn
/// nothing back.
#[test]
fn datagrams_that_arrive_together_turn_nothing_back() {
    let mut hand = Hand::new();
    hand.steady(0..200, 3);
    let before = hand.received(203, 200);
    for tick in (200..218).step_by(2) {
        hand.hear(221, tick);
    }
    let after = hand.received(221, 218);
    assert!(after - before <= 0.0 && after - before >= -0.3, "{before}, then {after}");
    assert!(!hand.snap(221));
    // One late datagram is one of a second's: a tick late, it moves the mean by a thirtieth.
    let mut hand = Hand::new();
    hand.steady(0..200, 3);
    let before = hand.received(204, 201);
    hand.hear(204, 200);
    let after = hand.received(204, 201);
    assert!(after < before && before - after <= 1.0 / 30.0, "{before}, then {after}");
    // And forward by a quarter each at the most.
    let mut hand = Hand::new();
    hand.steady(0..200, 13);
    let before = hand.received(213, 200);
    hand.hear(214, 210);
    let after = hand.received(214, 201);
    assert!(close(after - before, MOST_MOVED), "{before}, then {after}");
}

/// A server that stands still for a second and goes on from the tick it stood at: one snap,
/// and the received time steps back with it and at no other observation.
#[test]
fn a_server_that_stalls_costs_one_snap() {
    let mut hand = Hand::new();
    hand.steady(0..200, 3);
    let mut steps = Vec::new();
    for tick in (200..600).step_by(2) {
        // Its clients ran on: their samples were a second early until their clocks moved.
        hand.margin = if hand.estimator.snaps() == 0 { 62 } else { 2 };
        let before = hand.received(tick + 63, tick);
        hand.hear(tick + 63, tick);
        let after = hand.received(tick + 63, tick);
        if (after - before).abs() > MOST_MOVED + 1e-3 {
            steps.push(tick);
            assert!(hand.snap(tick + 63), "tick {tick}: a step and no snap");
        }
    }
    assert_eq!((steps.len(), hand.estimator.snaps()), (1, 1), "{steps:?}");
    assert!(steps[0] <= 220, "{steps:?}");
    assert!(close(hand.received(663, 600), 0.0));
}

/// A server that runs the ticks it owes, four at a time: late for a moment and never lost.
#[test]
fn a_server_that_catches_up_costs_no_snap() {
    let mut hand = Hand::new();
    hand.steady(0..200, 3);
    for frame in 0..10 {
        // Thirty ticks owed at first, of which each frame runs three more than one.
        hand.margin = 32 - 3 * frame;
        let frame = frame as u32;
        hand.hear(233 + frame, 202 + frame * 4);
    }
    hand.margin = 2;
    hand.steady(242..400, 3);
    assert_eq!(hand.estimator.snaps(), 0);
    assert!(close(hand.received(403, 400), 0.0) || hand.received(403, 400).abs() < 0.3);
}

/// Ticks that jump ahead and stay there are followed by one snap; one datagram's that do not
/// stay move the time by a quarter of a tick; and ticks that go back leave the clock running.
#[test]
fn a_server_whose_ticks_jump() {
    let mut hand = Hand::new();
    hand.steady(0..200, 3);
    for tick in (200..300).step_by(2) {
        hand.hear(tick + 3, tick + 100_000);
    }
    assert_eq!(hand.estimator.snaps(), 1);
    assert!(close(hand.received(303, 100_300), 0.0));
    hand.steady(0..200, 303);
    assert!(close(hand.received(503, 100_500), 0.0), "it coasts");
    assert_eq!(hand.estimator.snaps(), 1);
}

/// The margins of a stalled client tell of one drift for as long as it stands still, and a
/// clock that was moved is judged by what the server took since.
#[test]
fn one_drift_is_one_snap_until_the_client_moved_its_clock() {
    let mut hand = Hand::new();
    hand.steady(0..100, 3);
    // A burst of losses: under the limit again before it is a drift.
    hand.margin = -4;
    hand.steady(100..108, 3);
    hand.margin = 2;
    hand.steady(108..120, 3);
    assert_eq!(hand.estimator.snaps(), 0);
    hand.margin = -60;
    hand.steady(120..400, 3);
    assert!(hand.snap(402));
    assert_eq!(hand.estimator.snaps(), 1);
    let told = ClockSample { tick: Tick(400), round_trip: None, margin: None };
    hand.estimator.observe(hand.at(403), told);
    assert!(!hand.snap(403), "the client moved its clock");
    hand.steady(402..420, 3);
    assert_eq!(hand.estimator.snaps(), 2, "and is late still");
}

/// The answers do not depend on where the ticks lie, over the wrap of a tick too.
#[test]
fn the_ticks_wrap() {
    let answers = |first: u32| {
        let mut hand = Hand::new();
        let mut draws = Draws::new(1);
        let mut answers = Vec::new();
        for tick in 0..1_000 {
            hand.margin = 2 - draws.below(3) as i8;
            hand.hear(tick * 2 + 3 + draws.below(2) as u32, first.wrapping_add(tick * 2));
            let estimate = hand.estimator.estimate(hand.at(tick * 2 + 5)).expect("observed");
            let received = hand.received(tick * 2 + 5, first);
            let server = estimate.server_tick.0.wrapping_sub(first);
            answers.push((received, server, estimate.rate_thousandths, estimate.lead_ticks));
        }
        answers
    };
    assert_eq!(answers(0), answers(u32::MAX - 700));
    assert_eq!(answers(0), answers((1 << 31) - 700));
}

/// Whatever a server says, at whatever instants, the estimate keeps its bounds, and a run
/// from the same draws says the same.
#[test]
fn a_server_that_says_anything_moves_nothing_past_the_bounds() {
    let run = |seed: u64| {
        let mut draws = Draws::new(seed);
        let mut estimator = ClockEstimator::new(ClockConfig::default());
        let base = Instant::now() + Duration::from_secs(1 << 20);
        let mut now = base;
        let mut answers = Vec::new();
        for step in 0..2_000 {
            now = match draws.below(16) {
                0 => base + Duration::from_nanos(draws.word() >> 14),
                1 => base - Duration::from_nanos(draws.word() >> 24),
                _ => now + Duration::from_nanos(draws.below(40_000_000)),
            };
            let round_trip = match draws.below(8) {
                0 => Some(Duration::new(draws.word(), 0)),
                1..5 => Some(Duration::from_nanos(draws.below(400_000_000))),
                _ => None,
            };
            let margin = (draws.below(4) != 0).then(|| draws.word() as i8);
            let sample = ClockSample { tick: Tick(draws.word() as u32), round_trip, margin };
            estimator.observe(now, sample);
            let estimate = estimator.estimate(now).expect("observed");
            assert!(
                (970..=1030).contains(&estimate.rate_thousandths)
                    && estimate.lead_ticks.is_finite()
                    && estimate.lead_ticks >= 2.0,
                "seed {seed}, step {step}: {estimate:?}"
            );
            let _any: Option<Duration> = estimator.round_trip();
            answers.push((estimate, estimator.received_time(now)));
        }
        answers
    };
    for seed in 0..if cfg!(miri) { 1 } else { 32 } {
        assert_eq!(run(seed), run(seed), "seed {seed}");
    }
}
