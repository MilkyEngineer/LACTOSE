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
/// How long the server takes over one tick of those it owes, in nanoseconds.
const TICK_COST: u64 = 2_000_000;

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
    /// The time scale for five seconds from [`CHANGE`] on, in thousandths.
    scale: u32,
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
            scale: 1000,
        }
    }
}

/// What a run read, each at its second: the ticks given a substitute, and the snaps.
#[derive(Default)]
struct Read {
    substituted: Vec<f64>,
    snaps: Vec<f64>,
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
                events.put((due as u64).max(now + TICK_COST), Event::Server);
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
                world.frame(instant(now), &mut session);
                if let Some(ClockReading { estimate, .. }) = session.clock(instant(now)) {
                    world.clock(estimate);
                    if estimate.snap {
                        read.snaps.push(seconds(now));
                    }
                }
                // The network half's thread wakes a little after.
                events.put(now + link.draws.below(1_000_000), Event::Pump);
            }
        }
    }
    read
}

/// Runs `case` over a few seeds and holds each to `most` ticks given a substitute from the
/// change on, one of them once `settled` seconds have gone by, and to `most_snaps` snaps.
fn holds(what: &str, case: &Case, most: usize, most_snaps: usize, settled: f64) {
    let mut reads = Vec::new();
    for seed in 1..=4 {
        let read = run(case, seed);
        let told = format!("{what}, seed {seed}");
        let snaps: Vec<_> = read.snaps.iter().filter(|&&at| at >= CHANGE).collect();
        assert!(snaps.len() <= most_snaps, "{told}: snaps at {snaps:?}");
        let (lost, late) = (read.lost(CHANGE), read.lost(CHANGE + settled));
        assert!(lost <= most, "{told}: {lost} substituted");
        assert!(late <= 1, "{told}: {late} substituted once it settled");
        reads.push((lost, snaps.len()));
    }
    println!("{what}: substituted and snaps, by seed: {reads:?}");
}

/// One change of the delay costs one snap, two where it is so long that the clock is moved
/// before a datagram has been the new way round.
#[test]
#[cfg_attr(miri, ignore = "a quarter of an hour of the model's, on one thread")]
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
#[cfg_attr(miri, ignore = "three minutes of the model's, on one thread")]
fn a_round_trip_of_more_than_a_second_is_settled() {
    let case = Case { seconds: 40, up: (3.0, 36.0), down: (3.0, 36.0), ..Case::default() };
    for seed in 1..=4 {
        let read = run(&case, seed);
        let (lost, late) = (read.lost(CHANGE), read.lost(CHANGE + 10.0));
        println!("33 more both ways, seed {seed}: {lost}, {late} of them after ten seconds");
        assert!(lost <= 240 && late <= 30, "seed {seed}: {lost} substituted, {late} of them late");
    }
}

/// Inside the limit the rate alone brings the margin back, which takes seconds: unless the
/// error is at the limit and a loss puts it past, for which one snap ends it sooner.
#[test]
#[cfg_attr(miri, ignore = "four minutes of the model's, on one thread")]
fn a_delay_that_changes_by_less_than_the_limit_is_paced_out() {
    for (rise, most) in [(3.0, 80), (4.0, 120)] {
        let case = Case { up: (3.0, 3.0 + rise), ..Case::default() };
        holds(&format!("{rise} more up"), &case, most, 1, 4.0);
    }
}

/// A server that stood still and catches up is given what its clients sent in time, as far
/// as its mailbox and its queue hold it.
#[test]
#[cfg_attr(miri, ignore = "six minutes of the model's, on one thread")]
fn a_server_that_stands_still_costs_no_input() {
    for stands in [100.0, 300.0, 1_000.0] {
        let case = Case { server_stands: stands, ..Case::default() };
        holds(&format!("a server that stands {stands} ms"), &case, 0, 0, 0.0);
    }
}

#[test]
#[cfg_attr(miri, ignore = "twelve minutes of the model's, on one thread")]
fn a_client_that_stands_still_costs_one_snap() {
    for stands in [200.0, 1_000.0, 3_000.0] {
        // What it did not sample, and what the decision and a flight take.
        let (most, settled) = ((stands * 0.06) as usize + 40, 1.0 + stands / 1e3);
        let case = Case { client_stands: stands, ..Case::default() };
        holds(&format!("a client that stands {stands} ms"), &case, most, 1, settled);
        let case = Case { frames_stand: stands, ..Case::default() };
        holds(&format!("a frame loop that stands {stands} ms"), &case, most, 1, settled);
    }
}

/// The server's time scale is no drift, and what the client is told of it is late.
#[test]
#[cfg_attr(miri, ignore = "six minutes of the model's, on one thread")]
fn a_time_scale_costs_no_snap() {
    // The return to full speed asks for twice the lead of half speed, which the rate brings.
    for (scale, most) in [(0, 2), (900, 2), (500, 80)] {
        let case = Case { scale, ..Case::default() };
        holds(&format!("a scale of {scale} thousandths"), &case, most, 0, 9.0);
    }
}

/// The frames a second, the datagrams a second and the milliseconds of jitter at the corners
/// of the range that `crates/net/README.md` states, "The clock".
const RANGE: [(f64, u16, f64); 14] = [
    (60.0, 60, 0.0),
    (25.0, 60, 0.0),
    (30.0, 60, 0.0),
    (45.0, 60, 0.0),
    (144.0, 60, 0.0),
    (240.0, 60, 0.0),
    (60.0, 50, 0.0),
    (60.0, 30, 0.0),
    (60.0, 20, 0.0),
    (30.0, 20, 0.0),
    (144.0, 20, 0.0),
    (60.0, 60, 25.0),
    (60.0, 60, 50.0),
    (30.0, 60, 50.0),
];

/// How many inputs each seed of a corner loses from the change on, which changes nothing:
/// the link's own loss is what takes them.
fn lost_at(
    seconds: u32,
    seeds: std::ops::RangeInclusive<u64>,
    corner: (f64, u16, f64),
) -> Vec<usize> {
    let (frames_per_second, packets_per_second, jitter) = corner;
    let case = Case { seconds, frames_per_second, packets_per_second, jitter, ..Case::default() };
    let read = seeds.map(|seed| {
        let read = run(&case, seed);
        let snaps = read.snaps.iter().filter(|&&at| at >= CHANGE).count();
        assert_eq!(snaps, 0, "{corner:?}, seed {seed}: snaps at {:?}", read.snaps);
        read.lost(CHANGE)
    });
    read.collect()
}

#[test]
#[cfg_attr(miri, ignore = "half an hour of the model's, on one thread")]
fn every_rate_supported_loses_an_input_a_minute_at_the_most() {
    for corner in RANGE {
        let lost = lost_at(70, 1..=2, corner);
        assert!(lost.iter().all(|&lost| lost <= 3), "{corner:?}: {lost:?} in a minute");
    }
}

/// The readings of the README's table: ten minutes each, over eight seeds.
#[test]
#[ignore = "by hand: nineteen hours of the model's"]
fn what_every_rate_supported_loses_in_ten_minutes() {
    for corner in RANGE {
        println!("{corner:?}: {:?}", lost_at(610, 1..=8, corner));
    }
}
