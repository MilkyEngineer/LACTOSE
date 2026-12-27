//! A client, its link and its server in continuous time, for what the clock script's one link
//! and one frame rate cannot show: a delay that changes, other rates of frames and of
//! datagrams, jitter, either end standing still, a time scale. The parts of input and the
//! clock are the real ones, and `script`'s prediction world steps them.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use lactose_core::Tick;
use lactose_net_host::packet::{AckField, PacketSequence, TickHeader};
use lactose_net_host::wire::MAX_QUEUED_DATAGRAMS_PER_CONNECTION;
use lactose_sim::TimeScale;

use super::super::steering::Steering;
use super::super::{ClockReading, ToNetwork};
use super::script::World;
use super::{session, state};
use crate::clock::ClockConfig;
use crate::input::InputQueue;
use crate::random::Draws;
use crate::wire::{FromClient, InputDatagram, StateDatagram, parse_from_client};

const MILLI: f64 = 1_000_000.0;
/// A tick at `TimeScale::REAL_TIME`, in nanoseconds.
const PERIOD: f64 = 1_000_000_000.0 / 60.0;
/// When what a case says happens, in seconds.
const CHANGE: f64 = 10.0;
/// The first tick a queue is asked for.
const FIRST: u32 = 1_000;

/// What a run is of. The client's clock runs half a percent slow, a quarter of its frames wake
/// late by up to three quarters of a frame, and the link loses one datagram in a hundred.
#[derive(Clone, Debug)]
struct Case {
    seconds: u32,
    frames_per_second: f64,
    packets_per_second: u16,
    /// The delay to the server and back, before [`CHANGE`] and after it, in ticks.
    up: (f64, f64),
    down: (f64, f64),
    /// What each datagram is late by at the most on top of that, in milliseconds.
    jitter: f64,
    /// For how long, from [`CHANGE`] on and in milliseconds, the server stands still, the
    /// whole client, and its frame loop alone.
    server_stands: f64,
    client_stands: f64,
    frames_stand: f64,
    /// How long the server takes over one tick of those it owes, in milliseconds.
    tick_cost: f64,
    /// The time scale for five seconds from [`CHANGE`] on, in thousandths.
    scale: u32,
    /// Whether a frame reads the clock before it steps the world, as `lactose-app`'s caller
    /// does, or after.
    clock_first: bool,
}

impl Default for Case {
    fn default() -> Self {
        Self {
            seconds: 30,
            frames_per_second: 60.0,
            packets_per_second: 60,
            up: (3.0, 3.0),
            down: (3.0, 3.0),
            jitter: 0.0,
            server_stands: 0.0,
            client_stands: 0.0,
            frames_stand: 0.0,
            tick_cost: 2.0,
            scale: 1000,
            clock_first: false,
        }
    }
}

/// What a run read, each at its second: the ticks given a substitute, the snaps, and by how
/// much the received time went another way than the frame's own time, where over a tick.
#[derive(Default)]
struct Read {
    substituted: Vec<f64>,
    snaps: Vec<f64>,
    steps: Vec<(f64, f64)>,
}

impl Read {
    /// How many ticks were given a substitute from second `from` on.
    fn lost(&self, from: f64) -> usize {
        self.substituted.iter().filter(|&&at| at >= from).count()
    }
}

enum Event {
    Server,
    ToServer(InputDatagram),
    ToClient(StateDatagram),
    Scale(Tick, TimeScale),
    Frame(u32),
    Pump,
}

/// What is to come, by its nanosecond and then in the order it was put.
struct Events {
    events: BTreeMap<(u64, u64), Event>,
    put: u64,
}

impl Events {
    fn put(&mut self, at: u64, event: Event) {
        self.put += 1;
        self.events.insert((at, self.put), event);
    }
}

struct Link<'a> {
    case: &'a Case,
    draws: Draws,
}

impl Link<'_> {
    /// When a datagram sent at `now` arrives, unless it is lost.
    fn arrival(&mut self, now: u64, (before, after): (f64, f64)) -> Option<u64> {
        let (loss, jitter) = (self.draws.below(100), self.draws.below(10_000) as f64 / 10_000.0);
        let ticks = if seconds(now) < CHANGE { before } else { after };
        let after = ticks * PERIOD + jitter * self.case.jitter * MILLI;
        (loss != 0).then_some(now + after as u64)
    }
}

fn seconds(at: u64) -> f64 {
    at as f64 / 1e9
}

/// The end of a stand of `millis` from [`CHANGE`] on, if `now` lies in it.
fn stands(now: u64, millis: f64) -> Option<u64> {
    let from = (CHANGE * 1e9) as u64;
    let to = from + (millis * MILLI) as u64;
    (from..to).contains(&now).then_some(to)
}

fn run(case: &Case, seed: u64) -> Read {
    let mut read = Read::default();
    let mut link = Link { case, draws: Draws::new(seed) };
    let mut events = Events { events: BTreeMap::new(), put: 0 };
    let base = Instant::now();
    let instant = |at: u64| base + Duration::from_nanos((at as f64 * 0.995) as u64);

    let mut queue = InputQueue::new(Tick(FIRST));
    let mut mailbox = Vec::new();
    let (mut heard, mut margin, mut next) = (None::<(AckField, u64)>, 0, PacketSequence(0));
    let (mut tick, mut due, mut scale) = (FIRST, 0.0, 1000);
    events.put(0, Event::Server);

    let (mut session, shared) = session();
    let mut steering = Steering::new(ClockConfig::default(), case.packets_per_second);
    let mut world = World::new(FIRST, base);
    let mut received_at = None::<(u64, f64)>;
    let mut acks = None;
    events.put(0, Event::Frame(0));

    while let Some(((now, _), event)) = events.events.pop_first() {
        if seconds(now) > f64::from(case.seconds) {
            break;
        }
        match event {
            Event::Server => {
                if let Some(to) = stands(now, case.server_stands) {
                    events.put(to, Event::Server);
                    continue;
                }
                let is_scaled = (CHANGE..CHANGE + 5.0).contains(&seconds(now));
                let wanted = if is_scaled { case.scale } else { 1000 };
                if wanted != scale {
                    // From the next tick on; the reliable channel's, so it is not lost.
                    scale = wanted;
                    let told = Event::Scale(Tick(tick), TimeScale { thousandths: scale });
                    events.put(now + (case.down.1 * PERIOD) as u64, told);
                }
                if scale == 0 {
                    due = (CHANGE + 5.0) * 1e9 + 1.0;
                    events.put(due as u64, Event::Server);
                    continue;
                }
                mailbox.drain(..).for_each(|input| {
                    queue.receive(&input);
                });
                if let Some(taken) = queue.take(Tick(tick)).expect("ascending") {
                    margin = taken.margin;
                    if taken.sample.substituted {
                        read.substituted.push(seconds(now));
                    }
                }
                if tick.is_multiple_of(2) {
                    let ack = heard.map(|(ack, _)| ack);
                    let header = TickHeader { sequence: next, tick: Tick(tick), ack };
                    next = next.next();
                    let held = heard.map_or(0, |(_, at)| ((now - at) / MILLI as u64).min(255));
                    let datagram = StateDatagram { held: held as u8, ..state(header, margin) };
                    if let Some(at) = link.arrival(now, case.down) {
                        events.put(at, Event::ToClient(datagram));
                    }
                }
                tick += 1;
                due += PERIOD * 1000.0 / f64::from(scale);
                events.put((due as u64).max(now + (case.tick_cost * MILLI) as u64), Event::Server);
            }
            Event::ToServer(input) => {
                let ack = AckField::received(heard.map(|(ack, _)| ack), input.header.sequence);
                let at = heard.filter(|_| ack.latest != input.header.sequence);
                heard = Some((ack, at.map_or(now, |(_, at)| at)));
                if mailbox.len() < MAX_QUEUED_DATAGRAMS_PER_CONNECTION {
                    mailbox.push(input);
                }
            }
            Event::ToClient(datagram) => {
                if let Some(to) = stands(now, case.client_stands) {
                    events.put(to, Event::ToClient(datagram));
                    continue;
                }
                steering.observe(instant(now), &datagram, &shared.clock);
                acks = Some(AckField::received(acks, datagram.header.sequence));
                events.put(now, Event::Pump);
            }
            Event::Scale(from, scale) => {
                steering.time_scale(instant(now), from, scale, &shared.clock);
                world.scale = scale;
            }
            Event::Pump => {
                if let Some(to) = stands(now, case.client_stands) {
                    events.put(to, Event::Pump);
                    continue;
                }
                for entry in shared.to_network.take() {
                    match entry {
                        ToNetwork::Sample { tick, sample } => steering.sample(tick, sample),
                        ToNetwork::Moved => steering.moved(),
                    }
                }
                let at = instant(now);
                let mut bytes = Vec::new();
                if steering.datagram(at, acks, &mut bytes)
                    && let Some(arrival) = link.arrival(now, case.up)
                {
                    let parsed = parse_from_client(&bytes);
                    let Ok(FromClient::Input(input)) = parsed else { panic!("input") };
                    events.put(arrival, Event::ToServer(input));
                }
                if let Some(due) = steering.due() {
                    let wait = due.saturating_duration_since(at).as_nanos() as u64;
                    events.put(now + wait + 1_000, Event::Pump);
                }
            }
            Event::Frame(frame) => {
                let period = 1e9 / case.frames_per_second;
                let late = match link.draws.below(4) {
                    0 => link.draws.below((period * 0.75) as u64),
                    _ => 0,
                };
                let next = (f64::from(frame + 1) * period) as u64 + late;
                events.put(next.max(now + 1), Event::Frame(frame + 1));
                if stands(now, case.client_stands.max(case.frames_stand)).is_some() {
                    continue;
                }
                if !case.clock_first {
                    world.frame(instant(now), &mut session);
                }
                if let Some(ClockReading { estimate, received }) = session.clock(instant(now)) {
                    let time = f64::from(received.tick.0) + f64::from(received.fraction) / 65536.0;
                    if let Some((at, last)) = received_at.replace((now, time)) {
                        let scale = f64::from(world.scale.thousandths) / 1000.0;
                        let step = time - last - (now - at) as f64 / PERIOD * scale;
                        if step.abs() > 1.0 {
                            read.steps.push((seconds(now), step));
                        }
                    }
                    world.clock(estimate);
                    if estimate.snap {
                        read.snaps.push(seconds(now));
                    }
                }
                if case.clock_first {
                    world.frame(instant(now), &mut session);
                }
                // The network half's thread wakes a little after.
                events.put(now + link.draws.below(1_000_000), Event::Pump);
            }
        }
    }
    read
}

/// Runs `case` over a few seeds, in both orders of a frame, and holds each to `most` ticks
/// given a substitute from the change on, one of them once `settled` seconds have gone by,
/// and to `most_snaps` snaps.
fn holds(what: &str, case: &Case, most: usize, most_snaps: usize, settled: f64) {
    let mut reads = Vec::new();
    for (seed, clock_first) in (1..=4).flat_map(|seed| [(seed, false), (seed, true)]) {
        let read = run(&Case { clock_first, ..case.clone() }, seed);
        let told = format!("{what}, seed {seed}, clock first: {clock_first}");
        let snaps: Vec<_> = read.snaps.iter().filter(|&&at| at >= CHANGE).collect();
        assert!(snaps.len() <= most_snaps, "{told}: snaps at {snaps:?}");
        let (lost, late) = (read.lost(CHANGE), read.lost(CHANGE + settled));
        assert!(lost <= most, "{told}: {lost} substituted");
        assert!(late <= 1, "{told}: {late} substituted once it settled");
        reads.push((lost, snaps.len()));
    }
    println!("{what}: substituted and snaps, by seed and order: {reads:?}");
}

/// A client that joins over any delay is told to snap until its margin is the one aimed at and
/// not after, however few datagrams it sends: twice at the most where a frame reads the clock
/// before it steps. Where it reads it after, a snap is taken a frame late and lands short by
/// that frame, which at twenty-five or thirty a second may take a few more.
#[test]
#[cfg_attr(miri, ignore = "four hours of the model's, on one thread")]
fn a_join_settles_over_any_delay() {
    let mut most = [0; 2];
    for each in [1.0, 3.0, 6.0, 9.0, 12.0, 20.0, 30.0] {
        for (frames_per_second, packets_per_second, jitter) in joins() {
            for (seed, clock_first) in (1..=2).flat_map(|seed| [(seed, false), (seed, true)]) {
                let (up, down) = ((each, each), (each, each));
                let rates = Case { frames_per_second, packets_per_second, ..Case::default() };
                let case = Case { seconds: 25, up, down, jitter, clock_first, ..rates };
                let read = run(&case, seed);
                let told = format!("{case:?}, seed {seed}: snaps at {:?}", read.snaps);
                assert!(read.snaps.iter().all(|&at| at < 10.0), "{told}");
                let is_prompt = clock_first || frames_per_second >= 40.0 && jitter == 0.0;
                assert!(read.snaps.len() <= 2 || !is_prompt, "{told}");
                assert!(read.lost(15.0) <= 10, "{told}, {} lost at the end", read.lost(15.0));
                let most = &mut most[usize::from(clock_first)];
                *most = read.snaps.len().max(*most);
            }
        }
    }
    println!("at most {} snaps, and {} where the clock is read first", most[0], most[1]);
}

/// The frames a second, datagrams a second and milliseconds of jitter that clients join at.
fn joins() -> impl Iterator<Item = (f64, u16, f64)> {
    [25.0, 30.0, 40.0, 60.0, 144.0].into_iter().flat_map(|frames| {
        [(20, 0.0), (20, 50.0), (30, 0.0), (60, 0.0)]
            .map(|(datagrams, jitter)| (frames, datagrams, jitter))
    })
}

/// What tells a frame that the received time stepped, which nothing else says: it went another
/// way than the frame's own time by more than `snap_ticks`, and by nothing like that otherwise.
#[test]
#[cfg_attr(miri, ignore = "half an hour of the model's, on one thread")]
fn a_step_of_the_received_time_is_told_by_its_size() {
    let by = |up, down| Case { up: (3.0, 3.0 + up), down: (3.0, 3.0 + down), ..Case::default() };
    let limit = f64::from(ClockConfig::default().snap_ticks);
    let shorter = |fall| Case { down: (3.0 + fall, 3.0), ..Case::default() };
    for (case, is_step) in [
        (by(0.0, 6.0), true),
        (by(0.0, 15.0), true),
        (shorter(6.0), true),
        (shorter(15.0), true),
        (Case { server_stands: 1_000.0, tick_cost: 8.0, ..Case::default() }, true),
        (Case { server_stands: 3_000.0, ..Case::default() }, true),
        (by(15.0, 0.0), false),
        (by(0.0, 3.0), false),
        (Case { client_stands: 3_000.0, ..Case::default() }, false),
        (Case { jitter: 50.0, ..Case::default() }, false),
        (Case { scale: 0, ..Case::default() }, false),
        (Case { scale: 500, ..Case::default() }, false),
    ] {
        for seed in 1..=4 {
            let read = run(&Case { clock_first: true, ..case.clone() }, seed);
            let after = read.steps.iter().filter(|(at, _)| *at >= CHANGE);
            let steps: Vec<f64> = after.map(|(_, step)| step.abs()).collect();
            let is_told = steps.iter().any(|&step| step > limit);
            assert_eq!(is_told, is_step, "{case:?}, seed {seed}: {steps:?}");
        }
    }
}

/// One change of the delay costs one snap, two where it is so long that the clock is moved
/// before a datagram has been the new way round.
#[test]
#[cfg_attr(miri, ignore = "half an hour of the model's, on one thread")]
fn a_delay_that_changes_costs_one_snap_or_two() {
    let by = |up, down| Case { up: (3.0, 3.0 + up), down: (3.0, 3.0 + down), ..Case::default() };
    for (rise, snaps) in [(5.0, 1), (8.0, 1), (15.0, 2)] {
        holds(&format!("{rise} more up"), &by(rise, 0.0), 80, snaps, 3.0);
        holds(&format!("{rise} more both ways"), &by(rise, rise), 110, snaps, 3.0);
        // The way back is no part of a margin: the received time alone follows it.
        holds(&format!("{rise} more down"), &by(0.0, rise), 1, 0, 3.0);
    }
    for fall in [6.0, 15.0] {
        let delay = (3.0 + fall, 3.0);
        let case = Case { up: delay, down: delay, ..Case::default() };
        holds(&format!("{fall} fewer both ways"), &case, 1, 1, 3.0);
    }
}

/// A round trip of seventy-two ticks, more than a second, is measured, so the client is not
/// late for good. The steering hears a round trip late and settles up to some eighty ticks of
/// it; past that it swings, and loses inputs for as long as the delay lasts (the README).
#[test]
#[cfg_attr(miri, ignore = "six minutes of the model's, on one thread")]
fn a_round_trip_of_more_than_a_second_is_settled() {
    let case = Case { seconds: 40, up: (3.0, 36.0), down: (3.0, 36.0), ..Case::default() };
    for (seed, clock_first) in (1..=4).flat_map(|seed| [(seed, false), (seed, true)]) {
        let read = run(&Case { clock_first, ..case.clone() }, seed);
        let (lost, late) = (read.lost(CHANGE), read.lost(CHANGE + 10.0));
        println!("33 more both ways, seed {seed}: {lost}, {late} of them after ten seconds");
        assert!(lost <= 240 && late <= 30, "seed {seed}: {lost} substituted, {late} of them late");
    }
}

/// Inside the limit the rate alone brings the margin back, which takes seconds: unless the
/// error is at the limit and a loss puts it past, for which one snap ends it sooner.
#[test]
#[cfg_attr(miri, ignore = "eight minutes of the model's, on one thread")]
fn a_delay_that_changes_by_less_than_the_limit_is_paced_out() {
    for (rise, most) in [(3.0, 80), (4.0, 120)] {
        let case = Case { up: (3.0, 3.0 + rise), ..Case::default() };
        holds(&format!("{rise} more up"), &case, most, 1, 4.0);
    }
}

/// A server that stood still and catches up is given what its clients sent in time, as far
/// as its mailbox and its queue hold it, and the margins that fall as it does are no client
/// that is early, though a tick take it half as long as it has.
#[test]
#[cfg_attr(miri, ignore = "half an hour of the model's, on one thread")]
fn a_server_that_stands_still_costs_no_input() {
    for stands in [100.0, 300.0, 1_000.0] {
        for (tick_cost, most) in [(2.0, 0), (8.0, 1)] {
            let case = Case { server_stands: stands, tick_cost, ..Case::default() };
            let what = format!("a server that stands {stands} ms, {tick_cost} ms a tick");
            holds(&what, &case, most, 0, 0.0);
        }
    }
}

#[test]
#[cfg_attr(miri, ignore = "forty minutes of the model's, on one thread")]
fn a_client_that_stands_still_costs_one_snap() {
    for stands in [100.0, 200.0, 300.0, 1_000.0, 3_000.0] {
        // What it did not sample, and what the decision and a flight take; or, where it is late
        // by no more than the limit, what the rate takes to bring that back.
        let lost = if stands > 100.0 { 40 } else { 110 };
        let (most, settled) = ((stands * 0.06) as usize + lost, 3.0 + stands / 1e3);
        let case = Case { client_stands: stands, ..Case::default() };
        holds(&format!("a client that stands {stands} ms"), &case, most, 1, settled);
        let case = Case { frames_stand: stands, ..Case::default() };
        holds(&format!("a frame loop that stands {stands} ms"), &case, most, 1, settled);
    }
}

/// A slower server is no drift over a short way. Over a long one it is, where the lead that the
/// return to full speed asks for is more than what is kept of it, and a faster one is.
#[test]
#[cfg_attr(miri, ignore = "an hour of the model's, on one thread")]
fn a_time_scale_costs_two_snaps_at_the_most() {
    let near = [(0, 2, 0), (100, 2, 0), (250, 2, 0), (500, 2, 0), (750, 2, 0), (900, 2, 0)];
    let far = [(0, 4, 0), (100, 60, 2), (250, 60, 2), (500, 60, 2), (750, 80, 0), (900, 4, 0)];
    let faster = [(1500, 120, 2), (2000, 120, 2)];
    for (each, scales) in [(3.0, near), (12.0, far)] {
        for (scale, most, snaps) in scales.into_iter().chain(faster) {
            let case = Case { scale, up: (each, each), down: (each, each), ..Case::default() };
            let what = format!("a scale of {scale} thousandths, {each} each way");
            holds(&what, &case, most, snaps, 10.0);
        }
    }
}

/// The range that `crates/net/README.md` states, "The clock": each of these frames a second
/// with each of these datagrams a second and milliseconds of jitter.
fn range() -> impl Iterator<Item = (f64, u16, f64)> {
    [25.0, 30.0, 60.0, 144.0, 240.0].into_iter().flat_map(|frames| {
        [20, 30, 60]
            .into_iter()
            .flat_map(move |datagrams| [0.0, 25.0, 50.0].map(|jitter| (frames, datagrams, jitter)))
    })
}

/// How many inputs each seed of a corner loses from the change on, which changes nothing:
/// the link's own loss is what takes them.
fn lost_at(
    seconds: u32,
    seeds: std::ops::RangeInclusive<u64>,
    corner: (f64, u16, f64),
    clock_first: bool,
) -> Vec<usize> {
    let (frames_per_second, packets_per_second, jitter) = corner;
    let rates = Case { frames_per_second, packets_per_second, jitter, ..Case::default() };
    let case = Case { seconds, clock_first, ..rates };
    let read = seeds.map(|seed| {
        let read = run(&case, seed);
        let snaps = read.snaps.iter().filter(|&&at| at >= CHANGE).count();
        assert_eq!(snaps, 0, "{corner:?}, seed {seed}: snaps at {:?}", read.snaps);
        read.lost(CHANGE)
    });
    read.collect()
}

#[test]
#[cfg_attr(miri, ignore = "four hours of the model's, on one thread")]
fn every_rate_supported_loses_a_few_inputs_a_minute_at_the_most() {
    for corner in range() {
        for clock_first in [false, true] {
            let lost = lost_at(70, 1..=2, corner, clock_first);
            assert!(lost.iter().all(|&lost| lost <= 4), "{corner:?}: {lost:?} in a minute");
        }
    }
}

/// The readings of the README's table: ten minutes each, over eight seeds.
#[test]
#[ignore = "by hand: five days of the model's"]
fn what_every_rate_supported_loses_in_ten_minutes() {
    for corner in range() {
        let orders = [false, true].map(|clock_first| lost_at(610, 1..=8, corner, clock_first));
        println!("{corner:?}: {orders:?}");
    }
}
