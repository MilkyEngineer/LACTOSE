//! The reliable ordered channel over datagrams, one direction at a time: a sender that
//! numbers, fragments and resends, and a receiver that reassembles and hands messages on
//! whole, once and in order, under the caps of `lactose_net_host::wire` ("The reliable
//! ordered channel"), whose text is normative.
//!
//! Both are plain values with no thread, no clock and no transport: a sender is owned by
//! whoever builds its end's datagrams (a server's packer, a client's network half) and a
//! receiver by the network half that parses the peer's. They meet only through the
//! fragments and receipts the wire carries.

use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_core::Result;
use lactose_net_host::message::MessageSequence;

use crate::wire::{Fragment, Receipt};

/// Which way a channel's messages go, which fixes how many fragments one may have.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Direction {
    /// From a server: up to `MAX_FRAGMENTS_PER_MESSAGE` fragments a message, each message
    /// one compressed frame ([`compress`](crate::wire::compress)).
    ToClient,
    /// From a client: one fragment a message, never compressed.
    ToServer,
}

/// What a channel end has counted, each a fragment or receipt that changed nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ChannelCounters {
    /// Fragments of a message already handed on.
    pub duplicate: u64,
    /// Fragments whose sequence was outside the window after the next awaited.
    pub outside: u64,
    /// Fragments resent.
    pub resent: u64,
    /// Receipts older than one already applied.
    pub stale: u64,
}

/// One direction's sender.
///
/// A message queued is kept, whole, until a receipt reports it delivered. It is begun
/// (its fragments become due) in sequence order, as soon as fewer than
/// `MAX_MESSAGES_IN_FLIGHT` messages before it are unreported and its fragments, with
/// those of every unreported message before it, fit `MAX_REASSEMBLY_BYTES` at
/// `FRAGMENT_PAYLOAD_BYTES` a fragment. A fragment is due once when its message is begun,
/// and again each time a round trip and a half has passed since it was last written with
/// no receipt covering it.
pub struct ChannelSender {
    direction: Direction,
}

impl ChannelSender {
    /// A sender whose first message is sequence zero.
    #[must_use]
    pub fn new(direction: Direction) -> Self {
        todo!()
    }

    /// Queues `message` and returns the sequence it will travel under. For
    /// [`Direction::ToClient`] the bytes are the compressed frame, shared so that one
    /// document goes to many clients from one buffer. Fails, queueing nothing, with
    /// `InvalidData` if the message is empty or longer than the direction allows
    /// (`MAX_MESSAGE_BYTES`, or `FRAGMENT_PAYLOAD_BYTES` to a server), and with
    /// `ResourceExhausted` if it would take what is queued and not reported past
    /// `MAX_UNREPORTED_BYTES`, counted at `FRAGMENT_PAYLOAD_BYTES` a fragment: the peer
    /// has stopped reporting, and the caller ends the connection.
    pub fn queue(&mut self, message: Arc<[u8]>) -> Result<MessageSequence> {
        todo!()
    }

    /// Appends the next fragment datagram that is due at `now` to `out`, beginning with
    /// its kind, and returns the message it belongs to; `None`, appending nothing, if
    /// none is due. The oldest message's fragments come first, a resend before a
    /// fragment never sent. `round_trip` is the connection's current estimate. The
    /// caller calls it as often as its send budget allows and no more.
    pub fn next(
        &mut self,
        now: Instant,
        round_trip: Duration,
        out: &mut Vec<u8>,
    ) -> Option<MessageSequence> {
        todo!()
    }

    /// Applies a receipt: every fragment it covers is no longer due, and each message its
    /// `next` has passed is dropped and appended to `delivered`, in sequence order, once
    /// in the sender's life. A receipt whose `next` is before one already applied is
    /// counted and changes nothing, so receipts may arrive duplicated and in any order.
    /// Fails with `InvalidData`, changing nothing, if the receipt names a message this
    /// sender has not begun: the caller ends the connection.
    pub fn receipt(
        &mut self,
        receipt: &Receipt,
        delivered: &mut Vec<MessageSequence>,
    ) -> Result<()> {
        todo!()
    }

    /// The first fragment of `message` has been written by [`next`](Self::next): what a
    /// join budget's place is taken at.
    #[must_use]
    pub fn begun(&self, message: MessageSequence) -> bool {
        todo!()
    }

    /// How many messages are queued and not reported delivered.
    #[must_use]
    pub fn unreported(&self) -> usize {
        todo!()
    }

    /// The earliest instant a fragment will be due with no further call, or `None` if
    /// nothing is unreported.
    #[must_use]
    pub fn due(&self, round_trip: Duration) -> Option<Instant> {
        todo!()
    }

    /// What it has counted.
    #[must_use]
    pub fn counters(&self) -> ChannelCounters {
        todo!()
    }
}

/// One direction's receiver. It holds at most `MAX_REASSEMBLY_BYTES` in messages it has
/// not handed on, and nothing of a message outside the `MAX_MESSAGES_IN_FLIGHT` after the
/// next it awaits.
pub struct ChannelReceiver {
    direction: Direction,
}

impl ChannelReceiver {
    /// A receiver that awaits sequence zero.
    #[must_use]
    pub fn new(direction: Direction) -> Self {
        todo!()
    }

    /// Takes one fragment, which arrived at `now`. A fragment of a message already
    /// handed on, and one outside the window, are counted and change nothing. Fails with
    /// `InvalidData`, and the caller ends the connection, for a fragment inside the
    /// window whose count differs from an earlier fragment's of the same message, whose
    /// piece is not the length its place requires, whose count exceeds what the direction
    /// allows, or that would take what the receiver holds past `MAX_REASSEMBLY_BYTES`.
    pub fn fragment(&mut self, now: Instant, fragment: Fragment<'_>) -> Result<()> {
        todo!()
    }

    /// The next message in sequence order if it is complete, whole and as it was
    /// fragmented (still compressed, from a server). From this call on the message is
    /// handed on: [`receipt`](Self::receipt)'s `next` is past it. The caller parses a
    /// message, and keeps what it holds, before it sends that receipt.
    pub fn take(&mut self) -> Option<(MessageSequence, Vec<u8>)> {
        todo!()
    }

    /// What the receiver holds, as the receipt datagram states it.
    #[must_use]
    pub fn receipt(&self) -> Receipt {
        todo!()
    }

    /// Whether a fragment has arrived since the receipt last marked sent
    /// ([`receipt_sent`](Self::receipt_sent)).
    #[must_use]
    pub fn owes_receipt(&self) -> bool {
        todo!()
    }

    /// The caller has sent [`receipt`](Self::receipt).
    pub fn receipt_sent(&mut self) {
        todo!()
    }

    /// Whether a message has been incomplete, or has waited behind an incomplete one,
    /// for `PARTIAL_MESSAGE_SECONDS` at `now`: the caller ends the connection.
    #[must_use]
    pub fn expired(&self, now: Instant) -> bool {
        todo!()
    }

    /// What it has counted.
    #[must_use]
    pub fn counters(&self) -> ChannelCounters {
        todo!()
    }
}
