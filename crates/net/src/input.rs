//! Both ends of input (architecture section 9.2): the client's sender, which carries the
//! samples of the last `lactose_input::REDUNDANT_SAMPLES` ticks in every datagram, and the
//! server's queue for one connection, which gives each tick its sample or a substitute.
//! Plain values: no thread, no clock but the instants they are given, no transport.
//!
//! What is substituted, and the repair of the edges a substitution swallowed, are
//! `lactose-input`'s (`PlayerInput::substitute`, `PlayerInput::after_substitute`); this
//! module decides when a sample counts as lost and tells the client.

#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use lactose_core::{Error, ErrorKind, Result, Tick};
use lactose_input::{PlayerInput, REDUNDANT_SAMPLES, SampleHistory};
use lactose_net_host::packet::{AckField, PacketSequence, TickHeader};
use lactose_net_host::wire::MAX_QUEUED_DATAGRAMS_PER_CONNECTION;
use lactose_sim::PlayerSample;

use crate::wire::{InputDatagram, encode_input};

/// How many datagrams' send instants a sender remembers: four seconds of them at sixty a
/// second. A round trip longer than they last is not measured, and a client whose round trip
/// is not measured is moved by a lead of before it grew, and stays late.
const REMEMBERED: usize = 256;

/// How far `tick` is after `other`, by wrapping difference: negative when it is before.
fn difference(tick: Tick, other: Tick) -> i32 {
    tick.0.wrapping_sub(other.0) as i32
}

/// Whether `tick` lies further after `taken` than a queue keeps samples for.
fn is_past_reach(tick: Tick, taken: Tick) -> bool {
    difference(tick, taken) > SampleHistory::CAPACITY as i32
}

/// The client's sender of input datagrams.
pub struct InputSender {
    newest: Option<Tick>,
    /// The samples of `newest` and of the consecutive ticks before it, newest first.
    samples: VecDeque<PlayerInput>,
    has_new: bool,
    next: PacketSequence,
    /// The last datagrams sent, each at its sequence modulo the length.
    sent: [Option<Sent>; REMEMBERED],
    /// The first datagram sent since the client's ticks jumped, until a state datagram
    /// acknowledges it or a later one.
    awaited: Option<PacketSequence>,
    /// Whether the client's clock is being moved, and no sample was pushed since.
    moving: bool,
}

#[derive(Clone, Copy)]
struct Sent {
    sequence: PacketSequence,
    at: Instant,
}

impl InputSender {
    /// A sender with no sample, whose first datagram is sequence zero.
    #[must_use]
    pub fn new() -> Self {
        Self {
            newest: None,
            samples: VecDeque::with_capacity(REDUNDANT_SAMPLES),
            has_new: false,
            next: PacketSequence::default(),
            sent: [None; REMEMBERED],
            awaited: Some(PacketSequence::default()),
            moving: false,
        }
    }

    /// The client was told to move its clock: the samples pushed from now on are of the clock
    /// moved, whether its ticks jump, go on one after the other because the move led to the
    /// tick after the newest, or go on because it was not made.
    pub fn moved(&mut self) {
        self.moving = true;
    }

    /// The client's own sample for `tick`, once a tick, ascending but where a resync moved
    /// the client's clock. The first sample of a tick is the one that was simulated, so one
    /// for the newest tick again is ignored. A tick before the newest is a clock that went
    /// back: the ticks after it are forgotten, and the datagrams begin at `tick` again, with
    /// the sample first pushed for it if that is held, since the server refused what lay
    /// further ahead than its queue reaches. A tick further ahead than the next leaves a
    /// gap, and no datagram carries samples from both sides of one.
    pub fn push(&mut self, tick: Tick, sample: PlayerInput) {
        let ahead = self.newest.map(|newest| difference(tick, newest));
        match ahead {
            Some(0) => return,
            Some(1) => self.samples.truncate(REDUNDANT_SAMPLES - 1),
            Some(ahead) if ahead < 0 => {
                let undone = (ahead.unsigned_abs() as usize).min(self.samples.len());
                self.samples.drain(..undone);
            }
            _ => self.samples.clear(),
        }
        if std::mem::take(&mut self.moving) || ahead != Some(1) {
            self.awaited = Some(self.next);
        }
        if ahead.is_none_or(|ahead| ahead > 0) || self.samples.is_empty() {
            self.samples.push_front(sample);
        }
        self.newest = Some(tick);
        self.has_new = true;
    }

    /// The tick of the newest sample.
    pub(crate) fn newest(&self) -> Option<Tick> {
        self.newest
    }

    /// Whether a sample was pushed since the last datagram was built.
    #[must_use]
    pub fn has_new(&self) -> bool {
        self.has_new
    }

    /// Appends one input datagram to `out`, beginning with its kind: the newest samples
    /// held, for consecutive ticks down from the newest and at most
    /// `REDUNDANT_SAMPLES` of them, under the next sequence, with `acks` as the
    /// acknowledgement of state datagrams. Records `now` as the instant the sequence was
    /// sent. Returns `None`, appending nothing, while no sample has been pushed.
    ///
    /// # Panics
    ///
    /// Panics if a sample pushed is not valid, as `PlayerInput::validate` has it.
    pub fn datagram(
        &mut self,
        now: Instant,
        acks: Option<AckField>,
        out: &mut Vec<u8>,
    ) -> Option<PacketSequence> {
        let sequence = self.next;
        let header = TickHeader { sequence, tick: self.newest?, ack: acks };
        let datagram = InputDatagram { header, samples: self.samples.iter().copied().collect() };
        encode_input(&datagram, out).expect("one to eight samples, each valid");
        self.next = sequence.next();
        self.has_new = false;
        self.sent[usize::from(sequence.0) % REMEMBERED] = Some(Sent { sequence, at: now });
        Some(sequence)
    }

    /// The round trip a state datagram's header measures: `now`, less the instant the
    /// input datagram `acks.latest` was sent, less `held` milliseconds. `None` if that
    /// sequence was measured already, was sent too long ago to be remembered (the last
    /// 256 are), or was never sent, and if `held` is the saturated 255.
    pub fn round_trip(&mut self, now: Instant, acks: AckField, held: u8) -> Option<Duration> {
        let slot = &mut self.sent[usize::from(acks.latest.0) % REMEMBERED];
        let sent = slot.take_if(|sent| sent.sequence == acks.latest)?;
        let held = (held != u8::MAX).then(|| Duration::from_millis(u64::from(held)))?;
        Some(now.saturating_duration_since(sent.at).saturating_sub(held))
    }

    /// The margin of a state datagram, if it tells of the client's ticks as they run now,
    /// which is what [`ClockSample::margin`](crate::clock::ClockSample::margin) takes:
    /// `None` until one has acknowledged an input datagram sent since they began, last jumped
    /// or were last to be [moved](Self::moved), and of that one. What the server took before
    /// says nothing of the clock after it: by its margin the estimator could not tell a client
    /// that is still late from one that has moved its clock, and would snap twice for one
    /// drift. And whatever became of the move, the margins after it tell again, so a drift it
    /// did not cure is told of again. The one after the acknowledgement may still be from
    /// before, where the packer has heard of the datagram and not yet of a tick that took it: a
    /// snap needs eight ticks of them, so a few do nothing.
    #[must_use]
    pub fn margin(&mut self, acks: Option<AckField>, margin: i8) -> Option<i8> {
        if self.moving {
            return None;
        }
        let Some(awaited) = self.awaited else { return Some(margin) };
        if acks.is_some_and(|acks| !awaited.after(acks.latest)) {
            self.awaited = None;
        }
        None
    }
}

impl Default for InputSender {
    fn default() -> Self {
        Self::new()
    }
}

/// What [`InputQueue::take`] gives a tick.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TakenInput {
    /// The frame's entry: the sample received for the tick, or the substitute with
    /// `substituted` set.
    pub sample: PlayerSample,
    /// By how many ticks the newest sample received was ahead of the tick taken, clamped
    /// to an `i8`; negative when the newest is older than the tick. What a state
    /// datagram carries as its margin. The newest is the newest datagram's, by its
    /// sequence, kept or not: a client whose clock went back is measured by where it is.
    pub margin: i8,
}

/// The server's queue of one connection's samples.
///
/// A sample is kept for a tick only if the tick lies after the last tick taken and within
/// `SampleHistory::CAPACITY` of it (`SampleHistory::insert_bounded`), and the first of a
/// tick to come within reach wins, so a forged or stale tick can neither move the window nor
/// replace a sample, and no sample is applied twice. A datagram that reaches further ahead
/// waits whole until its ticks are within that: a server that stood still finds what its
/// client sent in time all at once. The queue holds that many samples and at most
/// [`MAX_QUEUED_DATAGRAMS_PER_CONNECTION`] datagrams, whatever it is sent.
pub struct InputQueue {
    received: SampleHistory,
    /// The datagrams that reach past what `received` takes, in the order they came.
    ahead: Vec<InputDatagram>,
    /// The last tick taken, or the one before the first to be.
    taken: Tick,
    /// The newest datagram received and its newest tick.
    heard: Option<(PacketSequence, Tick)>,
    /// The oldest tick of the first datagram received: the client simulated it and those
    /// after it.
    began: Option<Tick>,
    /// The last entry given.
    given: Option<Given>,
    applied: Option<Tick>,
}

#[derive(Clone, Copy)]
struct Given {
    input: PlayerInput,
    substituted: bool,
}

impl InputQueue {
    /// A queue for a connection admitted when the next tick to be taken is `next`.
    #[must_use]
    pub fn new(next: Tick) -> Self {
        Self {
            received: SampleHistory::new(),
            ahead: Vec::new(),
            taken: Tick(next.0.wrapping_sub(1)),
            heard: None,
            began: None,
            given: None,
            applied: None,
        }
    }

    /// Takes the samples of one datagram, each already validated by its parser, and
    /// returns how many were kept for a tick within reach. One that reaches further waits,
    /// unless as many wait as the mailbox before the queue holds: it is then dropped for
    /// what it has out of reach. A newer datagram that ends before one that waits is of a
    /// client that set its clock back, which samples those ticks again: the one that waits is
    /// dropped. So a forged tick, however far, takes a place of its own connection's until
    /// the next honest datagram, and costs a tick no more than those places.
    pub fn receive(&mut self, datagram: &InputDatagram) -> usize {
        let TickHeader { sequence, tick: newest, .. } = datagram.header;
        if self.heard.is_none_or(|(heard, _)| sequence.after(heard)) {
            self.heard = Some((sequence, newest));
            self.ahead.retain(|waits| difference(waits.header.tick, newest) <= 0);
        }
        let older =
            u32::try_from(datagram.samples.len()).map_or(0, |count| count.saturating_sub(1));
        self.began.get_or_insert(Tick(newest.0.wrapping_sub(older)));
        let kept = self.keep(datagram, self.taken);
        if is_past_reach(newest, self.taken)
            && self.ahead.len() < MAX_QUEUED_DATAGRAMS_PER_CONNECTION
        {
            self.ahead.push(datagram.clone());
        }
        kept
    }

    /// Keeps the samples of `datagram` that are within reach of `taken`.
    fn keep(&mut self, datagram: &InputDatagram, taken: Tick) -> usize {
        let mut kept = 0;
        for (sample, back) in datagram.samples.iter().zip(0_u32..) {
            let tick = Tick(datagram.header.tick.0.wrapping_sub(back));
            kept += usize::from(self.received.insert_bounded(taken, tick, *sample));
        }
        kept
    }

    /// The entry for `tick`, which is taken once and in ascending order. `None`, while no
    /// entry was given, for a tick it holds no sample for and that the client is not known
    /// to have simulated, which is one before the oldest of the first datagram received:
    /// the player's row then reads idle, and nothing is substituted or reported. From
    /// then on every tick has an entry: the sample received for it, or
    /// `substitute()` of the last entry given, `IDLE` before one was, marked
    /// `substituted`. So a client whose first samples all come too late has its margin
    /// reported and its clock moved, as one that falls behind later. The first received
    /// sample after one or more substitutes is repaired with `after_substitute` before it
    /// is given. Fails with `InvalidData`, changing nothing, for a tick that is not
    /// after the last taken.
    pub fn take(&mut self, tick: Tick) -> Result<Option<TakenInput>> {
        if difference(tick, self.taken) <= 0 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("the input of {tick:?} was asked for after that of {:?}", self.taken),
            ));
        }
        // As the last tick taken before this one, whichever that was.
        self.taken = Tick(tick.0.wrapping_sub(1));
        for datagram in std::mem::take(&mut self.ahead) {
            self.keep(&datagram, self.taken);
            if is_past_reach(datagram.header.tick, self.taken) {
                self.ahead.push(datagram);
            }
        }
        self.taken = tick;
        let before = self.began.is_none_or(|began| difference(tick, began) < 0);
        let given = match (self.received.get(tick), self.given) {
            (None, None) if before => return Ok(None),
            (None, last) => {
                let last = last.map_or(PlayerInput::IDLE, |last| last.input);
                Given { input: last.substitute(), substituted: true }
            }
            (Some(sample), last) => {
                self.applied = Some(tick);
                let input = match last {
                    Some(last) if last.substituted => sample.after_substitute(&last.input),
                    _ => *sample,
                };
                Given { input, substituted: false }
            }
        };
        self.given = Some(given);
        let newest = self.heard.map_or(tick, |(_, newest)| newest);
        let margin = difference(newest, tick).clamp(i32::from(i8::MIN), i32::from(i8::MAX));
        let sample =
            PlayerSample { substituted: given.substituted, ..given.input.to_player_sample(tick) };
        Ok(Some(TakenInput { sample, margin: margin as i8 }))
    }

    /// The newest tick a received sample was given for, or `None` before the first.
    #[must_use]
    pub fn applied(&self) -> Option<Tick> {
        self.applied
    }
}
