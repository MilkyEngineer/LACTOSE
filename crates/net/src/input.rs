//! Both ends of input (architecture section 9.2): the client's sender, which carries the
//! samples of the last `lactose_input::REDUNDANT_SAMPLES` ticks in every datagram, and the
//! server's queue for one connection, which gives each tick its sample or a substitute.
//! Plain values: no thread, no clock but the instants they are given, no transport.
//!
//! What is substituted, and the repair of the edges a substitution swallowed, are
//! `lactose-input`'s (`PlayerInput::substitute`, `PlayerInput::after_substitute`); this
//! module decides when a sample counts as lost and tells the client.

use std::time::{Duration, Instant};

use lactose_core::{Result, Tick};
use lactose_input::PlayerInput;
use lactose_net_host::packet::{AckField, PacketSequence};
use lactose_sim::PlayerSample;

use crate::wire::InputDatagram;

/// The client's sender of input datagrams.
pub struct InputSender {
    _private: (),
}

impl InputSender {
    /// A sender with no sample, whose first datagram is sequence zero.
    #[must_use]
    pub fn new() -> Self {
        todo!()
    }

    /// The client's own sample for `tick`, once a tick, ascending. A tick not after the
    /// newest pushed is ignored: the first sample of a tick is the one that was
    /// simulated.
    pub fn push(&mut self, tick: Tick, sample: PlayerInput) {
        todo!()
    }

    /// Whether a sample was pushed since the last datagram was built.
    #[must_use]
    pub fn has_new(&self) -> bool {
        todo!()
    }

    /// Appends one input datagram to `out`, beginning with its kind: the newest samples
    /// held, for consecutive ticks down from the newest and at most
    /// `REDUNDANT_SAMPLES` of them, under the next sequence, with `acks` as the
    /// acknowledgement of state datagrams. Records `now` as the instant the sequence was
    /// sent. Returns `None`, appending nothing, while no sample has been pushed.
    pub fn datagram(
        &mut self,
        now: Instant,
        acks: Option<AckField>,
        out: &mut Vec<u8>,
    ) -> Option<PacketSequence> {
        todo!()
    }

    /// The round trip a state datagram's header measures: `now`, less the instant the
    /// input datagram `acks.latest` was sent, less `held` milliseconds. `None` if that
    /// sequence was measured already, was sent too long ago to be remembered (the last
    /// sixty-four are), or was never sent, and if `held` is the saturated 255.
    pub fn round_trip(&mut self, now: Instant, acks: AckField, held: u8) -> Option<Duration> {
        todo!()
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
    /// datagram carries as its margin.
    pub margin: i8,
}

/// The server's queue of one connection's samples.
///
/// A sample is kept for a tick only if the tick lies after the last tick taken and within
/// `SampleHistory::CAPACITY` of it (`SampleHistory::insert_bounded`), and the first
/// delivery of a tick wins, so a forged or stale tick can neither move the window nor
/// replace a sample, and no sample is applied twice.
pub struct InputQueue {
    _private: (),
}

impl InputQueue {
    /// A queue for a connection admitted when the next tick to be taken is `next`.
    #[must_use]
    pub fn new(next: Tick) -> Self {
        todo!()
    }

    /// Takes the samples of one datagram, each already validated by its parser, and
    /// returns how many were kept.
    pub fn receive(&mut self, datagram: &InputDatagram) -> usize {
        todo!()
    }

    /// The entry for `tick`, which is taken once and in ascending order. Until the queue
    /// has given a first received sample it returns `None` for a tick it holds no sample
    /// for: the player's row then reads idle, and nothing is substituted or reported.
    /// From then on every tick has an entry: the sample received for it, or
    /// `substitute()` of the last entry given, marked `substituted`. The first received
    /// sample after one or more substitutes is repaired with `after_substitute` before it
    /// is given. Fails with `InvalidInput`, changing nothing, for a tick that is not
    /// after the last taken.
    pub fn take(&mut self, tick: Tick) -> Result<Option<TakenInput>> {
        todo!()
    }

    /// The newest tick a received sample was given for, or `None` before the first.
    #[must_use]
    pub fn applied(&self) -> Option<Tick> {
        todo!()
    }
}
