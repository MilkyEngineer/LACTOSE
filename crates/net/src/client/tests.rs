//! What a client steers by, over the spike's clock script and link (`script`), and the parts
//! of it by hand.

mod link;
mod script;
mod threads;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use lactose_core::Tick;
use lactose_input::PlayerInput;
use lactose_net_host::packet::{AckField, PacketSequence, TickHeader};
use lactose_sim::TimeScale;

use super::steering::Steering;
use super::*;
use crate::clock::MOST_MOVED;
use crate::input::InputQueue;
use crate::wire::{FromClient, InputDatagram, StateDatagram, parse_from_client};
use script::{DELAY, Reading, STALL, Stalled, Trace, run, run_over};

/// The spike's own seeds, then `n` for both.
fn seeds() -> impl Iterator<Item = (u64, u64)> {
    std::iter::once((0x0011_4C1D, 0x00C1_0C4D)).chain((1..=24).map(|seed| (seed, seed)))
}

/// The frames of a run whose reading, and the second before it, the stall has no part in.
fn outside(trace: &Trace) -> impl Iterator<Item = &Reading> {
    let settled = STALL.end + 62;
    trace.readings.iter().filter(move |read| read.frame < STALL.start || read.frame >= settled)
}

/// Row `net-input` of the plan: the clock does not snap but for the stall, which costs one
/// resync and whose last substitute falls within sixty frames of its end, whether the whole
/// client stood still or its frame loop alone; and one input at the most is substituted in the
/// rest of the run, which the link's loss alone may take.
#[test]
#[cfg_attr(miri, ignore = "fifteen hundred frames of arithmetic, on one thread")]
fn the_stall_alone_costs_input_and_one_resync() {
    for (link, clock) in seeds() {
        for stalled in [Stalled::Client, Stalled::FrameLoop] {
            let trace = run(link, clock, stalled);
            let within = STALL.start..STALL.end + 60;
            let told = format!("link {link:#x}, clock {clock:#x}, {stalled:?}");
            let lost: Vec<_> = trace.substituted.iter().filter(|at| !within.contains(at)).collect();
            assert!(lost.len() <= 1, "{told}: {lost:?} substituted");
            assert_eq!(trace.snaps.len(), 1, "{told}: snaps at {:?}", trace.snaps);
            assert!(within.contains(&trace.snaps[0]), "{told}: a snap at {:?}", trace.snaps);
            assert!(trace.substituted.len() > 20, "{told}: the stall is one");
        }
    }
}

/// A delay that steps at frame 700, either way and to any of fifteen each: no run is late for
/// good, and none is told to snap more than twice for it. A clock that was told and is still
/// late is told again, which one that lands on the tick after its newest needs.
#[test]
#[cfg_attr(miri, ignore = "fifteen hundred frames of arithmetic, on one thread")]
fn a_delay_that_steps_is_followed() {
    for up in 0..15 {
        for down in 0..15 {
            let seed = u64::from(up * 15 + down + 1);
            let delays = |frame: u32| match frame {
                0..700 => (DELAY, DELAY),
                _ => (DELAY + up, DELAY + down),
            };
            let trace = run_over(seed, seed, Stalled::FrameLoop, &delays);
            let told = format!("{up} up and {down} down, seed {seed}");
            let late = trace.substituted.iter().filter(|&&at| at >= 1_000).count();
            assert!(late <= 1, "{told}: {late} substituted from frame 1000 on");
            let snaps = trace.snaps.iter().filter(|&&at| at >= 700).count();
            assert!(snaps <= 2, "{told}: snaps at {:?}", trace.snaps);
        }
    }
}

/// D204: the received time follows the mean transit, over the same runs.
#[test]
#[cfg_attr(miri, ignore = "fifteen hundred frames of arithmetic, on one thread")]
fn the_received_time_is_now_less_the_mean_transit() {
    let mut worst: (f64, u32) = (0.0, 0);
    let mut least = f64::INFINITY;
    for (link, clock) in seeds() {
        let trace = run(link, clock, Stalled::Client);
        let told = format!("link {link:#x}, clock {clock:#x}");
        for read in outside(&trace).filter(|read| read.now > 62.0) {
            let before =
                trace.transits.iter().filter(|(at, _)| *at <= read.now && *at > read.now - 60.0);
            let (sum, count) =
                before.fold((0.0, 0.0), |(sum, count), (_, transit)| (sum + transit, count + 1.0));
            let off = (read.now - read.received - sum / count).abs();
            assert!(off <= 0.5, "{told}, frame {}: {off} from the mean", read.frame);
            if off > worst.0 {
                worst = (off, read.frame);
            }
        }
        for pair in trace.readings.windows(2) {
            let forward = pair[1].received - pair[0].received;
            assert!(forward > 0.0, "{told}, frame {}: {forward}", pair[1].frame);
            let frames = pair[1].now - pair[0].now;
            let moved = (forward - frames).abs();
            // At most one datagram of the server's reaches a frame that did not stand still.
            if pair[1].frame == pair[0].frame + 1 {
                assert!(moved <= MOST_MOVED + 1e-3, "{told}, frame {}: {moved}", pair[1].frame);
            }
            least = least.min(forward);
        }
        for read in &trace.readings {
            let expected = (read.received + read.round_trip / 2.0).round();
            let off = (read.received + read.round_trip / 2.0).fract();
            // The fraction is kept in 65536ths, so a half may round either way.
            assert!(
                f64::from(read.server_tick) == expected || (off - 0.5).abs() < 1e-3,
                "{told}, frame {}: {} is not {expected}",
                read.frame,
                read.server_tick
            );
        }
    }
    println!("at most {:.3} ticks from the mean, at frame {}", worst.0, worst.1);
    println!("forward by {least:.3} ticks at least from one frame to the next");
}

/// Row 97 of `docs/verification.md`: what eight samples a datagram cost the client upstream.
#[test]
#[cfg_attr(miri, ignore = "fifteen hundred frames of arithmetic, on one thread")]
fn eight_samples_a_datagram_cost_ten_kilobytes_a_second() {
    let trace = run(0x0011_4C1D, 0x00C1_0C4D, Stalled::Client);
    let (bytes, most) = (trace.sent.iter().sum::<usize>(), trace.sent.iter().max());
    let seconds = trace.readings.last().expect("a reading").now / 60.0;
    let rate = bytes as f64 / seconds;
    println!(
        "{} input datagrams of {most:?} bytes at most, {rate:.0} bytes a second",
        trace.sent.len()
    );
    // The kind, the tick header with its acknowledgement, the count and the samples.
    let samples = lactose_input::REDUNDANT_SAMPLES * lactose_input::SAMPLE_SIZE;
    assert_eq!(most, Some(&(1 + 13 + 1 + samples)));
    assert!(rate <= 175.0 * 60.0, "{rate} bytes a second");
}

/// A run is a function of its seeds: not of the instant it begins at, nor of another run.
#[test]
#[cfg_attr(miri, ignore = "fifteen hundred frames of arithmetic, on one thread")]
fn a_script_run_twice_reads_the_same() {
    let trace = run(7, 7, Stalled::Client);
    assert_eq!(trace, run(7, 7, Stalled::Client));
    assert_ne!(trace, run(8, 8, Stalled::Client), "the seeds count");
}

/// The session's end of the two parts, with what the network half shares with it.
fn session() -> (ClientSession, Arc<Shared>) {
    let shared = Arc::new(Shared { to_network: Mailbox::new(), clock: ClockSlot::default() });
    (ClientSession { shared: Arc::clone(&shared), snaps: 0 }, shared)
}

/// A state datagram that states nothing.
fn state(header: TickHeader, margin: i8) -> StateDatagram {
    StateDatagram {
        header,
        epoch: 0,
        applied_input: Tick(0),
        margin,
        held: 0,
        substituted: Vec::new(),
        spawns: Vec::new(),
        moves: Vec::new(),
        removals: Vec::new(),
        rows: Vec::new(),
        tombstones: Vec::new(),
        key_tombstones: Vec::new(),
        statements: Vec::new(),
    }
}

/// The samples go to the network half in the order given, and nowhere once it is closed.
#[test]
fn a_sample_is_handed_to_the_network_half() {
    let (mut session, shared) = session();
    session.input(Tick(4), PlayerInput::IDLE);
    session.input(Tick(5), PlayerInput::IDLE);
    let tick = |entry| match entry {
        ToNetwork::Sample { tick, .. } => tick,
        ToNetwork::Moved => panic!("nothing told it to move"),
    };
    let ticks: Vec<_> = shared.to_network.take().into_iter().map(tick).collect();
    assert_eq!(ticks, [Tick(4), Tick(5)]);
    shared.to_network.close();
    session.input(Tick(6), PlayerInput::IDLE);
    assert!(shared.to_network.take().is_empty());
}

/// Each sample earns its share of a datagram, which leaves with the newest at once; what a
/// frame of several ticks earned more leaves an interval apart; and nothing after that.
#[test]
fn the_samples_earn_their_datagrams() {
    let start = Instant::now();
    let at = |millis| start + Duration::from_millis(millis);
    let sends = |packets_per_second: u16, frames: &[(u64, u32)]| {
        let mut steering = Steering::new(ClockConfig::default(), packets_per_second);
        let (mut sent, mut tick) = (Vec::new(), 0);
        let mut pass = |steering: &mut Steering, now: Instant| {
            let mut bytes = Vec::new();
            let is_sent = steering.datagram(now, None, &mut bytes);
            assert_eq!(is_sent, !bytes.is_empty());
            if is_sent {
                let parsed = parse_from_client(&bytes);
                let Ok(FromClient::Input(input)) = parsed else { panic!("input") };
                sent.push(((now - start).as_millis() as u64, input.header.tick.0));
            }
        };
        assert_eq!(steering.due(), None, "no sample");
        for (frame, &(millis, ticks)) in frames.iter().enumerate() {
            for _ in 0..ticks {
                tick += 1;
                steering.sample(Tick(tick), PlayerInput::IDLE);
            }
            pass(&mut steering, at(millis));
            while let Some(due) = steering.due()
                && frames.get(frame + 1).is_none_or(|next| due < at(next.0))
            {
                assert!(due > at(millis));
                pass(&mut steering, due);
            }
        }
        sent
    };
    // Sixty a second: one a tick, two for a frame of two, and four for one that owed more.
    let sent = sends(60, &[(0, 1), (17, 1), (45, 2), (50, 0), (67, 1), (900, 9)]);
    let expected = [(0, 1), (17, 2), (45, 4), (61, 4), (67, 5), (900, 14), (916, 14), (933, 14)];
    assert_eq!(sent, [&expected[..], &[(949, 14)]].concat());
    // Twenty: every third tick, with no datagram for a sample until then.
    let sent = sends(20, &[(0, 1), (17, 1), (33, 1), (50, 1), (67, 2), (83, 0), (100, 3)]);
    assert_eq!(sent, [(33, 3), (67, 6), (100, 9)]);
}

/// A snap is told once, whatever the number of calls and of observations between two, and
/// once more for the next.
#[test]
fn a_snap_is_told_once() {
    let start = Instant::now();
    let at = |tick: u32| start + Duration::from_secs(1) / 60 * tick;
    let (mut session, shared) = session();
    let mut steering = Steering::new(ClockConfig::default(), 60);
    assert!(session.clock(start).is_none());
    let mut told = Vec::new();
    let mut late = |steering: &mut Steering, from: u32, jump: u32| {
        steering.sample(Tick(jump), PlayerInput::IDLE);
        let mut bytes = Vec::new();
        assert!(steering.datagram(at(from), None, &mut bytes));
        let Ok(FromClient::Input(input)) = parse_from_client(&bytes) else { panic!("input") };
        let ack = Some(AckField { latest: input.header.sequence, bits: 0 });
        for tick in (from..from + 40).step_by(2) {
            // The frame loop stands still until the drift is told of.
            let sequence = PacketSequence(tick as u16);
            let header = TickHeader { sequence, tick: Tick(tick), ack };
            steering.observe(at(tick), &state(header, -20), &shared.clock);
        }
        for now in from + 40..from + 44 {
            told.push(session.clock(at(now)).expect("observed").estimate.snap);
        }
    };
    late(&mut steering, 100, 90);
    late(&mut steering, 200, 230);
    let once = [true, false, false, false];
    assert_eq!(told, [once, once].concat());
}

/// A client that is late and never moves, or whose caller dropped the answer, is told again
/// and again: each answer begins the clock anew, and the margins after it say the same. One
/// told and moved onto the tick after its newest is no other case, since its samples run on.
#[test]
fn a_snap_that_nobody_takes_is_told_again() {
    let start = Instant::now();
    let at = |tick: u32| start + Duration::from_secs(1) / 60 * tick;
    let (mut session, shared) = session();
    let mut steering = Steering::new(ClockConfig::default(), 60);
    let mut queue = InputQueue::new(Tick(1));
    let (mut under_way, mut heard, mut told) = (VecDeque::new(), None, Vec::new());
    for now in 1..1_000_u32 {
        // The client's samples begin to come ten ticks late.
        let delay = if now < 200 { 3 } else { 13 };
        while under_way.front().is_some_and(|(due, _)| *due <= now) {
            let (_, input): (u32, InputDatagram) = under_way.pop_front().expect("looked at");
            heard = Some(AckField::received(heard, input.header.sequence));
            queue.receive(&input);
        }
        let margin = queue.take(Tick(now)).expect("ascending").map_or(0, |taken| taken.margin);
        if now.is_multiple_of(2) {
            let header =
                TickHeader { sequence: PacketSequence(now as u16), tick: Tick(now), ack: heard };
            steering.observe(at(now), &state(header, margin), &shared.clock);
        }
        session.input(Tick(now + 5), PlayerInput::IDLE);
        if session.clock(at(now)).is_some_and(|clock| clock.estimate.snap) {
            told.push(now);
        }
        for entry in shared.to_network.take() {
            match entry {
                ToNetwork::Sample { tick, sample } => steering.sample(tick, sample),
                ToNetwork::Moved => steering.moved(),
            }
        }
        let mut bytes = Vec::new();
        if steering.datagram(at(now), None, &mut bytes) {
            let Ok(FromClient::Input(input)) = parse_from_client(&bytes) else { panic!("input") };
            under_way.push_back((now + delay, input));
        }
    }
    println!("told at {told:?}");
    assert!(told[0] > 200, "in time until then: {told:?}");
    // Eight late ticks and a flight each way.
    assert!(told.windows(2).all(|pair| (16..=32).contains(&(pair[1] - pair[0]))), "{told:?}");
    assert!(told.last().is_some_and(|&last| last > 960), "{told:?}");
}

/// The ticks a clock jumps over when it is moved are no datagram's: a client that is moved
/// early, when few were sent, would be held as far ahead as one that sends every fourth tick.
#[test]
fn a_move_says_nothing_of_how_far_apart_the_datagrams_are() {
    let now = Instant::now();
    let (mut session, shared) = session();
    let mut steering = Steering::new(ClockConfig::default(), 60);
    for tick in [1, 40] {
        steering.moved();
        steering.sample(Tick(tick), PlayerInput::IDLE);
        assert!(steering.datagram(now, None, &mut Vec::new()));
    }
    let header = TickHeader { sequence: PacketSequence(0), tick: Tick(100), ack: None };
    steering.observe(now, &state(header, 2), &shared.clock);
    let lead = session.clock(now).expect("observed").estimate.lead_ticks;
    assert_eq!(lead, f32::from(ClockConfig::default().target_margin));
}

/// The replicated scale reaches the session's clock with the message that says it, and not
/// with the next state datagram, of which a pause has none.
#[test]
fn a_time_scale_reaches_the_session() {
    let start = Instant::now();
    // A little over a tick each, so that no reading lies on the edge of one.
    let at = |tick: u32| start + Duration::from_millis(17) * tick;
    let (mut session, shared) = session();
    let mut steering = Steering::new(ClockConfig::default(), 60);
    // One before the first observation has nothing to tell the session.
    steering.time_scale(at(0), Tick(1), TimeScale::REAL_TIME, &shared.clock);
    assert_eq!(session.clock(at(0)), None);
    let header = TickHeader { sequence: PacketSequence(0), tick: Tick(100), ack: None };
    steering.observe(at(103), &state(header, 2), &shared.clock);
    let received = |session: &mut ClientSession, now: u32| {
        session.clock(at(now)).expect("observed").received.tick
    };
    assert_eq!(received(&mut session, 113), Tick(110));
    steering.time_scale(at(113), Tick(105), TimeScale::PAUSED, &shared.clock);
    assert_eq!([113, 1_000].map(|now| received(&mut session, now)), [Tick(105); 2]);
}
