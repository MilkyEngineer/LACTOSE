//! The clock script and the link of milestone 3's spike (`crates/app/tests/spike.rs`), whose
//! constants these are: a client whose clock runs half a percent slow and wakes late on a
//! quarter of its frames, and one stall of thirty frames, over a link of three frames each way
//! that loses one datagram in a hundred. The parts of input and the clock are the real ones;
//! the server's tick, its packer and the client's prediction world are what each of them does
//! with those parts, as `Client::frame` and `Client::clock` of `lactose-app` say it.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::time::{Duration, Instant};

use lactose_core::{Tick, xxh64};
use lactose_input::PlayerInput;
use lactose_net_host::ClockEstimate;
use lactose_net_host::packet::{AckField, PacketSequence, TickHeader};
use lactose_sim::TimeScale;
use lactose_task::TickPacer;

use super::super::steering::Steering;
use super::super::{ClientSession, ClockReading, Shared, ToNetwork};
use super::{session, state};
use crate::clock::ClockConfig;
use crate::input::InputQueue;
use crate::wire::{FromClient, InputDatagram, StateDatagram, parse_from_client};

const TICK_PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// The client's own rate, in thousandths of the server's.
const DRIFT_THOUSANDTHS: u64 = 995;
/// The frames the client stalls over.
pub(super) const STALL: Range<u32> = 450..480;
/// The lead the client starts at, before its first estimate.
const INITIAL_LEAD: u32 = 8;
/// The server sends a state datagram every second tick.
const SEND_INTERVAL: u32 = 2;
/// The delay each way, in frames.
pub(super) const DELAY: u32 = 3;
/// The share of datagrams the link loses, per thousand.
const LOSS_PERMILLE: u64 = 10;
const DRAW_LOSS: u8 = 1;
const DRAW_ORDER: u8 = 2;
/// What `lactose-app` gives every pacer.
const CATCH_UP_CAP: u32 = 4;
/// The frames of a run, of which the client joins at the first.
pub(super) const FRAMES: Range<u32> = 1..1_500;

/// What stands still in the stall.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Stalled {
    /// The whole client, whose datagrams wait for it: the spike's.
    Client,
    /// Its frame loop, beside a network half that is pumped.
    FrameLoop,
}

/// What a run read. Times are in ticks of the client's clock since the join.
#[derive(PartialEq, Debug, Default)]
pub(super) struct Trace {
    /// The server's ticks for which the queue gave a substitute.
    pub(super) substituted: Vec<u32>,
    /// The frames whose estimate said `snap`.
    pub(super) snaps: Vec<u32>,
    /// Each state datagram's arrival and transit, in the order observed.
    pub(super) transits: Vec<(f64, f64)>,
    /// One a frame the client ran, from the first estimate on.
    pub(super) readings: Vec<Reading>,
    /// The margin of every tick given an entry.
    pub(super) margins: Vec<(u32, i8)>,
    /// The size of every input datagram sent.
    pub(super) sent: Vec<usize>,
}

#[derive(PartialEq, Debug)]
pub(super) struct Reading {
    pub(super) frame: u32,
    pub(super) now: f64,
    pub(super) received: f64,
    pub(super) round_trip: f64,
    pub(super) server_tick: u32,
    pub(super) rate_thousandths: u32,
    pub(super) snap: bool,
}

fn ticks(time: Duration) -> f64 {
    time.as_secs_f64() * 60.0
}

/// The client's clock at `frame`, since the join.
fn since(frame: u32, seed: u64) -> Duration {
    let period = TICK_PERIOD.as_nanos() as u64;
    let elapsed = u64::from(frame - FRAMES.start) * period;
    let wake = xxh64(&frame.to_le_bytes(), seed);
    let late = if frame > FRAMES.start && wake.is_multiple_of(4) {
        (wake >> 8) % (period * 3 / 4)
    } else {
        0
    };
    Duration::from_nanos(elapsed * DRIFT_THOUSANDTHS / 1000 + late)
}

/// One direction of the link: what arrives, by its frame and an order drawn within it.
struct Link<D> {
    seed: u64,
    from_client: bool,
    under_way: BTreeMap<(u32, u64, u16), D>,
}

impl<D> Link<D> {
    fn new(seed: u64, from_client: bool) -> Self {
        Self { seed, from_client, under_way: BTreeMap::new() }
    }

    fn draw(&self, what: u8, frame: u32, sequence: u16) -> u64 {
        let mut bytes = [0_u8; 9];
        bytes[0] = what;
        bytes[1] = u8::from(self.from_client);
        bytes[2..4].copy_from_slice(&sequence.to_le_bytes());
        bytes[5..9].copy_from_slice(&frame.to_le_bytes());
        xxh64(&bytes, self.seed)
    }

    fn send(&mut self, frame: u32, delay: u32, sequence: PacketSequence, datagram: D) {
        if self.draw(DRAW_LOSS, frame, sequence.0) % 1000 >= LOSS_PERMILLE {
            let order = self.draw(DRAW_ORDER, frame, sequence.0);
            self.under_way.insert((frame + delay, order, sequence.0), datagram);
        }
    }

    /// Everything that has arrived by `frame`.
    fn deliver(&mut self, frame: u32) -> Vec<D> {
        let later = self.under_way.split_off(&(frame + 1, 0, 0));
        std::mem::replace(&mut self.under_way, later).into_values().collect()
    }
}

/// The server: its queue, and of its packer what a state datagram's header is made of.
struct Server {
    queue: InputQueue,
    heard: Option<AckField>,
    margin: i8,
    next: PacketSequence,
}

impl Server {
    /// Tick `tick`, and the state datagram of it if one is sent.
    fn tick(
        &mut self,
        tick: u32,
        inputs: Vec<InputDatagram>,
        trace: &mut Trace,
    ) -> Option<StateDatagram> {
        for input in inputs {
            self.heard = Some(AckField::received(self.heard, input.header.sequence));
            self.queue.receive(&input);
        }
        if let Some(taken) = self.queue.take(Tick(tick)).expect("ascending") {
            self.margin = taken.margin;
            trace.margins.push((tick, taken.margin));
            if taken.sample.substituted {
                trace.substituted.push(tick);
            }
        }
        if !tick.is_multiple_of(SEND_INTERVAL) {
            return None;
        }
        let header = TickHeader { sequence: self.next, tick: Tick(tick), ack: self.heard };
        self.next = self.next.next();
        Some(state(header, self.margin))
    }
}

/// The prediction world's tick and what moves it.
pub(super) struct World {
    tick: u32,
    pacer: TickPacer,
    /// The replicated scale, as the staged frames tell it.
    pub(super) scale: TimeScale,
    lead: u32,
    estimate: Option<ClockEstimate>,
    granted: u32,
    pending_resync: bool,
}

impl World {
    /// One that joins at the server's tick `first`.
    pub(super) fn new(first: u32, now: Instant) -> Self {
        Self {
            tick: first + INITIAL_LEAD,
            pacer: TickPacer::new(now, TICK_PERIOD, CATCH_UP_CAP),
            scale: TimeScale::REAL_TIME,
            lead: INITIAL_LEAD,
            estimate: None,
            granted: 0,
            pending_resync: false,
        }
    }

    pub(super) fn frame(&mut self, now: Instant, session: &mut ClientSession) {
        if let (true, Some(estimate)) = (self.pending_resync, self.estimate) {
            self.pacer.resync(now);
            self.tick = estimate.server_tick.0 + self.granted + self.lead;
            self.pending_resync = false;
        }
        let budget = self.pacer.poll(now);
        self.granted += budget.ticks;
        for _ in 0..budget.ticks {
            self.tick += 1;
            session.input(Tick(self.tick), PlayerInput::IDLE);
        }
        if budget.behind {
            self.pacer.resync(now);
        }
    }

    pub(super) fn clock(&mut self, estimate: ClockEstimate) {
        self.lead = estimate.lead_ticks.ceil() as u32;
        let scale = f64::from(self.scale.thousandths) / 1000.0;
        self.pacer.set_time_scale(scale * f64::from(estimate.rate_thousandths) / 1000.0);
        self.pending_resync |= estimate.snap;
        (self.estimate, self.granted) = (Some(estimate), 0);
    }
}

/// What a pass of the client's network half does of input: takes the samples and sends what is
/// due.
fn pass(
    now: Instant,
    frame: u32,
    acks: Option<AckField>,
    steering: &mut Steering,
    shared: &Shared,
    delay: u32,
    up: &mut Link<InputDatagram>,
) -> Option<usize> {
    for entry in shared.to_network.take() {
        match entry {
            ToNetwork::Sample { tick, sample } => steering.sample(tick, sample),
            ToNetwork::Moved => steering.moved(),
        }
    }
    let mut bytes = Vec::new();
    if !steering.datagram(now, acks, &mut bytes) {
        return None;
    }
    let Ok(FromClient::Input(input)) = parse_from_client(&bytes) else { panic!("input") };
    up.send(frame, delay, input.header.sequence, input);
    Some(bytes.len())
}

/// The run of a pair of seeds, over the spike's link.
pub(super) fn run(link: u64, clock: u64, stalled: Stalled) -> Trace {
    run_over(link, clock, stalled, &|_| (DELAY, DELAY))
}

/// The same over a link whose delay to the server and back, in frames, is what `delays` says
/// of the frame a datagram is sent at.
pub(super) fn run_over(
    link: u64,
    clock: u64,
    stalled: Stalled,
    delays: &dyn Fn(u32) -> (u32, u32),
) -> Trace {
    let mut trace = Trace::default();
    let base = Instant::now();
    let at = |frame| base + since(frame, clock);
    let (mut up, mut down) = (Link::new(link, true), Link::new(link, false));
    let mut server = Server {
        queue: InputQueue::new(Tick(FRAMES.start)),
        heard: None,
        margin: 0,
        next: PacketSequence::default(),
    };
    let (mut session, shared) = session();
    let mut steering = Steering::new(ClockConfig::default(), 60);
    let mut world = World::new(FRAMES.start, base);
    let mut seen = BTreeSet::new();
    let mut acks = None;
    for frame in FRAMES {
        if let Some(state) = server.tick(frame, up.deliver(frame), &mut trace) {
            down.send(frame, delays(frame).1, state.header.sequence, state);
        }
        let is_stalled = STALL.contains(&frame);
        if is_stalled && stalled == Stalled::Client {
            continue;
        }
        let now = at(frame);
        let read = ticks(now - base);
        for state in down.deliver(frame) {
            steering.observe(now, &state, &shared.clock);
            acks = Some(AckField::received(acks, state.header.sequence));
            assert!(seen.insert(state.header.tick), "the link repeats nothing");
            trace.transits.push((read, read - f64::from(state.header.tick.0)));
        }
        if !is_stalled {
            world.frame(now, &mut session);
            if let Some(ClockReading { estimate, received }) = session.clock(now) {
                world.clock(estimate);
                if estimate.snap {
                    trace.snaps.push(frame);
                }
                trace.readings.push(Reading {
                    frame,
                    now: read,
                    received: f64::from(received.tick.0) + f64::from(received.fraction) / 65536.0,
                    round_trip: steering.round_trip().map_or(0.0, ticks),
                    server_tick: estimate.server_tick.0,
                    rate_thousandths: estimate.rate_thousandths,
                    snap: estimate.snap,
                });
            }
        }
        let delay = delays(frame).0;
        trace.sent.extend(pass(now, frame, acks, &mut steering, &shared, delay, &mut up));
        // A network half's thread comes back when it said it has something due.
        if let Some(due) = steering.due().filter(|&due| due < at(frame + 1)) {
            trace.sent.extend(pass(due, frame, acks, &mut steering, &shared, delay, &mut up));
        }
    }
    trace
}
