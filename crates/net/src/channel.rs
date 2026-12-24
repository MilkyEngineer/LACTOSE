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
    /// Receipts whose `next` was before the first message not yet reported: a datagram
    /// the link delayed.
    pub stale: u64,
}

/// One direction's sender.
///
/// A message queued is kept, whole, until a receipt reports it delivered. It is begun
/// (its fragments become due) in sequence order, as soon as fewer than
/// `MAX_MESSAGES_IN_FLIGHT` messages before it are unreported and its fragments, with
/// those of every unreported message before it, fit `MAX_REASSEMBLY_BYTES` at
/// `FRAGMENT_PAYLOAD_BYTES` a fragment.
///
/// **The resend clock is the sender's own.** A fragment is due once when its message is
/// begun, and again only when no receipt has covered it and one and a half of
/// [`round_trip`](Self::round_trip) and one `RECEIPT_INTERVAL_MILLIS` have passed since
/// [`next`](Self::next) last wrote it: never sooner, so the delay is never zero, and a
/// fragment is not sent again before the receipt that would have covered it could arrive.
/// The round trip is measured from the instants [`next`](Self::next) and
/// [`receipt`](Self::receipt) are given, from each fragment's first write, and is never
/// more than `MAX_ROUND_TRIP_MILLIS`; no caller supplies one, since a server has no other
/// measure of a connection that is joining. A fragment written again is measured from its
/// first write, which reads long and, under the cap, never short: so a link whose round
/// trip passes the resend delay is learnt, and a fragment the link lost is measured at
/// least a resend delay too long, which the cap bounds. A round trip above the cap reads
/// short, and above a second and a half each fragment is written twice (`wire`).
pub struct ChannelSender {
    direction: Direction,
}

impl ChannelSender {
    /// A sender whose first message is sequence zero and whose round trip is
    /// `INITIAL_ROUND_TRIP_MILLIS` until it has measured one.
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
    /// fragment never sent. A fragment it writes is not due again at the same `now`, so a
    /// caller that drains it at one instant ends. The caller calls it as often as its
    /// send budget allows and no more. An instant before the latest this sender was
    /// given, here or in [`receipt`](Self::receipt), counts as that one: a receipt's is
    /// read on the network half's thread, and may be a little after the `now` of the
    /// `pack` that follows it.
    pub fn next(&mut self, now: Instant, out: &mut Vec<u8>) -> Option<MessageSequence> {
        todo!()
    }

    /// Applies a receipt that arrived at `now`: every fragment it covers is no longer
    /// due, each fragment covered here for the first time measures the round trip from
    /// its first write (the newest measure taken an eighth into the estimate, which is
    /// never more than `MAX_ROUND_TRIP_MILLIS`), and each message its `next` has passed
    /// is dropped and appended to `delivered`, in sequence order, once in the sender's
    /// life. An instant before the latest this sender was given counts as that one, as
    /// in [`next`](Self::next).
    ///
    /// A receipt whose `next` is before the first message not yet reported is counted
    /// [`stale`](ChannelCounters::stale) and changes nothing, so receipts may arrive
    /// duplicated and in any order. A receipt whose `next` is the sequence after the last
    /// message begun names nothing and is an idle peer's. Fails with `InvalidData`,
    /// changing nothing, for a receipt whose `next` is past that sequence, one with an
    /// entry for a message not begun, and one whose entry states another fragment count
    /// than its message has: the caller ends the connection.
    pub fn receipt(
        &mut self,
        now: Instant,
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
    pub fn due(&self) -> Option<Instant> {
        todo!()
    }

    /// The sender's estimate of its round trip, which includes the peer's wait for its
    /// receipt interval: `INITIAL_ROUND_TRIP_MILLIS` before the first measure, and never
    /// more than `MAX_ROUND_TRIP_MILLIS`.
    #[must_use]
    pub fn round_trip(&self) -> Duration {
        todo!()
    }

    /// Whether a message is begun and unreported and no receipt has covered a fragment
    /// anew or passed a message for `UNREPORTED_STALL_SECONDS` at `now`, counted from the
    /// later of the last such receipt and the instant the oldest unreported message was
    /// begun: the caller ends the connection, which holds no place and no memory for a
    /// peer that reports nothing.
    #[must_use]
    pub fn stalled(&self, now: Instant) -> bool {
        todo!()
    }

    /// What it has counted.
    #[must_use]
    pub fn counters(&self) -> ChannelCounters {
        todo!()
    }
}

/// One direction's receiver. It holds at most `MAX_REASSEMBLY_BYTES` in messages it has
/// not handed on, counted as a sender counts them (every fragment of each message it
/// holds any part of, as that message's fragments state their count, at
/// `FRAGMENT_PAYLOAD_BYTES` a fragment), and nothing of a message outside the
/// `MAX_MESSAGES_IN_FLIGHT` after the next it awaits.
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
    /// allows, or whose message would take what the receiver holds, counted as above,
    /// past `MAX_REASSEMBLY_BYTES`: a sender that keeps the channel's rule sends none of
    /// them.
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

    /// What the receiver holds, as the receipt datagram states it: one entry for each
    /// message of the window it holds any fragment of, the one `next` names included. At
    /// most `RECEIPT_BYTES_MAX` once encoded.
    #[must_use]
    pub fn receipt(&self) -> Receipt {
        todo!()
    }

    /// Whether a fragment has arrived, a duplicate too, since the receipt last marked
    /// sent ([`receipt_sent`](Self::receipt_sent)). The network half that owns the
    /// receiver sends the receipt at its first pass at least `RECEIPT_INTERVAL_MILLIS`
    /// after the last it sent, and keeps that instant itself.
    #[must_use]
    pub fn owes_receipt(&self) -> bool {
        todo!()
    }

    /// The caller has sent [`receipt`](Self::receipt).
    pub fn receipt_sent(&mut self) {
        todo!()
    }

    /// Whether the receiver holds part of a message and no fragment it lacked has arrived
    /// for `PARTIAL_MESSAGE_SECONDS` at `now`: the caller ends the connection. The limit
    /// is on standing still, not on a message's length: a fragment that fills a gap, of
    /// any message held, starts the count over.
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
