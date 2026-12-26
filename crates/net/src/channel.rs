//! The reliable ordered channel over datagrams, one direction at a time: a sender that
//! numbers, fragments and resends, and a receiver that reassembles and hands messages on
//! whole, once and in order, under the caps of `lactose_net_host::wire` ("The reliable
//! ordered channel"), whose text is normative.
//!
//! Both are plain values with no thread, no clock and no transport: a sender is owned by
//! whoever builds its end's datagrams (a server's packer, a client's network half) and a
//! receiver by the network half that parses the peer's. They meet only through the
//! fragments and receipts the wire carries.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_core::{Error, ErrorKind, Result};
use lactose_net_host::message::MessageSequence;
use lactose_net_host::wire::{
    FRAGMENT_PAYLOAD_BYTES, IDLE_RECEIPT_MILLIS, INITIAL_ROUND_TRIP_MILLIS,
    MAX_CLIENT_FRAGMENTS_PER_MESSAGE, MAX_FRAGMENTS_PER_MESSAGE, MAX_MESSAGES_IN_FLIGHT,
    MAX_REASSEMBLY_BYTES, MAX_ROUND_TRIP_MILLIS, MAX_UNREPORTED_BYTES, PARTIAL_MESSAGE_SECONDS,
    RECEIPT_INTERVAL_MILLIS, UNREPORTED_STALL_SECONDS,
};

use crate::wire::{Fragment, Receipt, ReceiptEntry, check_fragment, encode_fragment};

/// The fragments a receiver holds at most, and those a sender keeps at most.
const MAX_REASSEMBLY_FRAGMENTS: usize = MAX_REASSEMBLY_BYTES / FRAGMENT_PAYLOAD_BYTES;
const MAX_UNREPORTED_FRAGMENTS: usize = MAX_UNREPORTED_BYTES / FRAGMENT_PAYLOAD_BYTES;

const MAX_ROUND_TRIP: Duration = Duration::from_millis(MAX_ROUND_TRIP_MILLIS);

fn invalid(message: &'static str) -> Error {
    Error::new(ErrorKind::InvalidData, message)
}

/// Which way a channel's messages go, which fixes how many fragments one may have.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Direction {
    /// From a server: up to `MAX_FRAGMENTS_PER_MESSAGE` fragments a message, each message
    /// one compressed frame ([`Compressor`](crate::wire::Compressor)).
    ToClient,
    /// From a client: one fragment a message, never compressed.
    ToServer,
}

impl Direction {
    /// How many fragments one message may have.
    fn most_fragments(self) -> usize {
        match self {
            Self::ToClient => MAX_FRAGMENTS_PER_MESSAGE,
            Self::ToServer => MAX_CLIENT_FRAGMENTS_PER_MESSAGE,
        }
    }
}

/// What a channel end has counted, each a fragment or receipt that changed nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ChannelCounters {
    /// Fragments of a message already handed on, and fragments already held.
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
/// short, and above a second and a half each fragment is written twice or more, once more
/// for each resend delay in the round trip (`wire`).
///
/// **A message covered whole and not passed is asked after.** Its peer holds it, and either
/// has not handed it on or has said so in a receipt the link lost, after which it owes
/// none. So the last fragment of the oldest unreported message is due again, though
/// covered, once `IDLE_RECEIPT_MILLIS` and the resend delay have both passed since it was
/// last written: the peer answers a fragment it has with the receipt that is missing.
pub struct ChannelSender {
    direction: Direction,
    /// The sequence of `messages`' first, and of the next queued while it is empty.
    first: MessageSequence,
    /// Every message queued and not reported, in sequence order. Those begun lead.
    messages: VecDeque<Outgoing>,
    /// The fragments of all of them.
    fragments: usize,
    round_trip: Duration,
    /// The latest instant this sender was given.
    latest: Option<Instant>,
    /// When a receipt last covered a fragment anew or passed a message.
    news: Option<Instant>,
    counters: ChannelCounters,
}

struct Outgoing {
    bytes: Arc<[u8]>,
    /// One for each fragment written so far, which go out in order the first time.
    written: Vec<Written>,
}

#[derive(Clone, Copy)]
struct Written {
    first: Instant,
    last: Instant,
    covered: bool,
}

impl Outgoing {
    fn fragments(&self) -> usize {
        self.bytes.len().div_ceil(FRAGMENT_PAYLOAD_BYTES)
    }

    /// Every fragment is written and covered.
    fn covered(&self) -> bool {
        self.written.len() == self.fragments() && self.written.iter().all(|sent| sent.covered)
    }
}

impl ChannelSender {
    /// A sender whose first message is sequence zero and whose round trip is
    /// `INITIAL_ROUND_TRIP_MILLIS` until it has measured one.
    #[must_use]
    pub fn new(direction: Direction) -> Self {
        Self {
            direction,
            first: MessageSequence::default(),
            messages: VecDeque::new(),
            fragments: 0,
            round_trip: Duration::from_millis(INITIAL_ROUND_TRIP_MILLIS),
            latest: None,
            news: None,
            counters: ChannelCounters::default(),
        }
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
        let message = Outgoing { bytes: message, written: Vec::new() };
        let fragments = message.fragments();
        if !(1..=self.direction.most_fragments()).contains(&fragments) {
            return Err(invalid("a message is empty or longer than its direction allows"));
        }
        if self.fragments + fragments > MAX_UNREPORTED_FRAGMENTS {
            return Err(Error::new(
                ErrorKind::ResourceExhausted,
                "a peer has stopped reporting the messages it is sent",
            ));
        }
        self.fragments += fragments;
        self.messages.push_back(message);
        Ok(self.sequence(self.messages.len() - 1))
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
        let now = self.advance(now);
        let (at, index) = self.eligible().enumerate().find_map(|(at, message)| {
            let again = message
                .written
                .iter()
                .position(|sent| !sent.covered && now >= sent.last + self.resend_delay());
            let fresh = message.written.len();
            let index = again
                .or((fresh < message.fragments()).then_some(fresh))
                .or_else(|| self.asked_after(at).filter(|&due| now >= due).map(|_| fresh - 1))?;
            Some((at, index))
        })?;
        let sequence = self.sequence(at);
        let message = &mut self.messages[at];
        let count = message.fragments();
        if let Some(sent) = message.written.get_mut(index) {
            sent.last = now;
            self.counters.resent += 1;
        } else {
            message.written.reserve_exact(count - message.written.len());
            message.written.push(Written { first: now, last: now, covered: false });
        }
        let start = index * FRAGMENT_PAYLOAD_BYTES;
        let end = message.bytes.len().min(start + FRAGMENT_PAYLOAD_BYTES);
        let fragment = Fragment {
            message: sequence,
            index: index as u16,
            count: count as u16,
            piece: &message.bytes[start..end],
        };
        encode_fragment(&fragment, out).expect("queue took no message past its cap");
        Some(sequence)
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
    /// changing nothing, for a receipt that reports what was never sent, whose peer broke
    /// the protocol: one whose `next` is past that sequence or past a message with a
    /// fragment not yet written, one with an entry for a message not begun, one whose
    /// entry states another fragment count than its message has, and one that states a
    /// fragment not yet written. The caller ends the connection.
    pub fn receipt(
        &mut self,
        now: Instant,
        receipt: &Receipt,
        delivered: &mut Vec<MessageSequence>,
    ) -> Result<()> {
        if self.first.after(receipt.next) {
            self.counters.stale += 1;
            return Ok(());
        }
        let passed = self.check_receipt(receipt)?;
        let now = self.advance(now);
        let begun = self.messages.iter_mut().take_while(|message| !message.written.is_empty());
        for (at, message) in begun.enumerate() {
            let sequence = MessageSequence(self.first.0.wrapping_add(at as u16));
            let entry = receipt.partial.iter().find(|entry| entry.message == sequence);
            for (index, sent) in message.written.iter_mut().enumerate() {
                if sent.covered || !(at < passed || entry.is_some_and(|entry| holds(entry, index)))
                {
                    continue;
                }
                sent.covered = true;
                let measure = now.saturating_duration_since(sent.first);
                self.round_trip =
                    (self.round_trip - self.round_trip / 8 + measure / 8).min(MAX_ROUND_TRIP);
                self.news = Some(now);
            }
        }
        for message in self.messages.drain(..passed) {
            self.fragments -= message.fragments();
            delivered.push(self.first);
            self.first = self.first.next();
            self.news = Some(now);
        }
        Ok(())
    }

    /// How many messages the receipt passes, if it reports nothing that was never sent.
    fn check_receipt(&self, receipt: &Receipt) -> Result<usize> {
        let ahead = |sequence: MessageSequence| usize::from(sequence.0.wrapping_sub(self.first.0));
        let begun = self.messages.iter().take_while(|sent| !sent.written.is_empty()).count();
        let passed = ahead(receipt.next);
        let whole = |message: &Outgoing| message.written.len() == message.fragments();
        if passed > begun || !self.messages.iter().take(passed).all(whole) {
            return Err(invalid("a receipt passes a message that was not sent whole"));
        }
        for entry in &receipt.partial {
            let at = ahead(entry.message);
            if !(passed..begun).contains(&at) {
                return Err(invalid("a receipt's entry is of a message that was not begun"));
            }
            let message = &self.messages[at];
            let count = message.fragments();
            if usize::from(entry.count) != count || entry.held.len() != count.div_ceil(8) {
                return Err(invalid("a receipt's entry has another count than its message"));
            }
            let sent = message.written.len();
            if (sent..entry.held.len() * 8).any(|index| holds(entry, index)) {
                return Err(invalid("a receipt states a fragment that was not sent"));
            }
        }
        Ok(passed)
    }

    /// The first fragment of `message` has been written by [`next`](Self::next): what a
    /// join budget's place is taken at.
    #[must_use]
    pub fn begun(&self, message: MessageSequence) -> bool {
        let at = usize::from(message.0.wrapping_sub(self.first.0));
        match self.messages.get(at) {
            Some(message) => !message.written.is_empty(),
            // Reported delivered, or never queued.
            None => self.first.after(message),
        }
    }

    /// How many messages are queued and not reported delivered.
    #[must_use]
    pub fn unreported(&self) -> usize {
        self.messages.len()
    }

    /// How many more fragments it queues before a peer is held to have stopped reporting.
    pub(crate) fn room(&self) -> usize {
        MAX_UNREPORTED_FRAGMENTS - self.fragments
    }

    /// The earliest instant, `now` or later, a fragment is due at with no further call, or
    /// `None` if nothing is unreported.
    #[must_use]
    pub fn due(&self, now: Instant) -> Option<Instant> {
        let now = self.latest.map_or(now, |latest| latest.max(now));
        let due = |(at, message): (usize, &Outgoing)| {
            if message.written.len() < message.fragments() {
                return Some(now);
            }
            let uncovered = message.written.iter().filter(|sent| !sent.covered);
            let again = uncovered.map(|sent| sent.last + self.resend_delay()).min();
            again.or_else(|| self.asked_after(at))
        };
        self.eligible().enumerate().filter_map(due).min().map(|due| due.max(now))
    }

    /// The sender's estimate of its round trip, which includes the peer's wait for its
    /// receipt interval: `INITIAL_ROUND_TRIP_MILLIS` before the first measure, and never
    /// more than `MAX_ROUND_TRIP_MILLIS`.
    #[must_use]
    pub fn round_trip(&self) -> Duration {
        self.round_trip
    }

    /// Whether a message is begun and unreported and no receipt has covered a fragment
    /// anew or passed a message for `UNREPORTED_STALL_SECONDS` at `now`, counted from the
    /// later of the last such receipt and the instant the oldest unreported message was
    /// begun: the caller ends the connection, which holds no place and no memory for a
    /// peer that reports nothing. The owner's own silence counts too: a sender whose
    /// [`next`](Self::next) is not called for that long in the middle of a message stalls,
    /// though its peer has reported all it was sent.
    #[must_use]
    pub fn stalled(&self, now: Instant) -> bool {
        let begun = self.messages.front().and_then(|message| message.written.first());
        begun.is_some_and(|sent| {
            let since = self.news.map_or(sent.first, |news| news.max(sent.first));
            now.saturating_duration_since(since) >= Duration::from_secs(UNREPORTED_STALL_SECONDS)
        })
    }

    /// What it has counted.
    #[must_use]
    pub fn counters(&self) -> ChannelCounters {
        self.counters
    }

    /// The sequence of `messages[at]`.
    fn sequence(&self, at: usize) -> MessageSequence {
        MessageSequence(self.first.0.wrapping_add(at as u16))
    }

    /// `now`, or the latest instant this sender was given if that is later.
    fn advance(&mut self, now: Instant) -> Instant {
        let now = self.latest.map_or(now, |latest| latest.max(now));
        self.latest = Some(now);
        now
    }

    /// The messages that may be begun, oldest first.
    fn eligible(&self) -> impl Iterator<Item = &Outgoing> {
        let mut fragments = 0;
        self.messages.iter().take(MAX_MESSAGES_IN_FLIGHT).take_while(move |message| {
            fragments += message.fragments();
            fragments <= MAX_REASSEMBLY_FRAGMENTS
        })
    }

    fn resend_delay(&self) -> Duration {
        self.round_trip + self.round_trip / 2 + Duration::from_millis(RECEIPT_INTERVAL_MILLIS)
    }

    /// When the last fragment of `messages[at]` is due again though it is covered: `None`
    /// but for the oldest message, once every fragment of it is.
    fn asked_after(&self, at: usize) -> Option<Instant> {
        let message = self.messages.front().filter(|message| at == 0 && message.covered())?;
        let idle = Duration::from_millis(IDLE_RECEIPT_MILLIS);
        message.written.last().map(|sent| sent.last + self.resend_delay().max(idle))
    }
}

/// Whether the entry states the fragment. False past its bitmap.
fn holds(entry: &ReceiptEntry, index: usize) -> bool {
    entry.held.get(index / 8).is_some_and(|byte| byte & (1 << (index % 8)) != 0)
}

/// One direction's receiver. It holds at most `MAX_REASSEMBLY_BYTES` in messages it has
/// not handed on, counted as a sender counts them (every fragment of each message it
/// holds any part of, as that message's fragments state their count, at
/// `FRAGMENT_PAYLOAD_BYTES` a fragment), and nothing of a message outside the
/// `MAX_MESSAGES_IN_FLIGHT` from the next it awaits.
pub struct ChannelReceiver {
    direction: Direction,
    /// The first message not handed on, which `window` begins with.
    next: MessageSequence,
    /// What is held of each message of the window, which is always all of it long.
    window: VecDeque<Option<Incoming>>,
    /// The fragments of every message held in part, counted whole.
    fragments: usize,
    owes_receipt: bool,
    /// When a fragment that was lacked last arrived.
    filled: Option<Instant>,
    counters: ChannelCounters,
}

struct Incoming {
    /// The message, each piece at its place: as long as if the last piece were full, until
    /// that piece arrives and states the length.
    bytes: Vec<u8>,
    /// As a receipt states it.
    entry: ReceiptEntry,
    lacks: usize,
}

impl ChannelReceiver {
    /// A receiver that awaits sequence zero.
    #[must_use]
    pub fn new(direction: Direction) -> Self {
        Self {
            direction,
            next: MessageSequence::default(),
            window: std::iter::repeat_with(|| None).take(MAX_MESSAGES_IN_FLIGHT).collect(),
            fragments: 0,
            owes_receipt: false,
            filled: None,
            counters: ChannelCounters::default(),
        }
    }

    /// Takes one fragment, which arrived at `now`. A fragment of a message already
    /// handed on, one already held, and one outside the window are counted and change
    /// nothing but that a receipt is owed. Fails with `InvalidData`, changing nothing, and
    /// the caller ends the connection, for a fragment inside the
    /// window whose count differs from an earlier fragment's of the same message, whose
    /// piece is not the length its place requires, whose count exceeds what the direction
    /// allows, or whose message would take what the receiver holds, counted as above,
    /// past `MAX_REASSEMBLY_BYTES`: a sender that keeps the channel's rule sends none of
    /// them.
    pub fn fragment(&mut self, now: Instant, fragment: Fragment<'_>) -> Result<()> {
        let at = usize::from(fragment.message.0.wrapping_sub(self.next.0));
        if at >= self.window.len() {
            if self.next.after(fragment.message) {
                self.counters.duplicate += 1;
            } else {
                self.counters.outside += 1;
            }
            self.owes_receipt = true;
            return Ok(());
        }
        check_fragment(&fragment, self.direction.most_fragments())?;
        let (index, count) = (usize::from(fragment.index), usize::from(fragment.count));
        match &self.window[at] {
            Some(held) if held.entry.count != fragment.count => {
                return Err(invalid("two fragments of one message differ on its count"));
            }
            Some(held) if holds(&held.entry, index) => {
                self.counters.duplicate += 1;
                self.owes_receipt = true;
                return Ok(());
            }
            None if self.fragments + count > MAX_REASSEMBLY_FRAGMENTS => {
                return Err(invalid("a fragment is of more than a receiver holds"));
            }
            _ => {}
        }
        let held = self.window[at].get_or_insert_with(|| {
            self.fragments += count;
            Incoming {
                bytes: vec![0; count * FRAGMENT_PAYLOAD_BYTES],
                entry: ReceiptEntry {
                    message: fragment.message,
                    count: fragment.count,
                    held: vec![0; count.div_ceil(8)],
                },
                lacks: count,
            }
        });
        let start = index * FRAGMENT_PAYLOAD_BYTES;
        let end = start + fragment.piece.len();
        held.bytes[start..end].copy_from_slice(fragment.piece);
        if index + 1 == count {
            held.bytes.truncate(end);
        }
        held.entry.held[index / 8] |= 1 << (index % 8);
        held.lacks -= 1;
        self.filled = Some(now);
        self.owes_receipt = true;
        Ok(())
    }

    /// The next message in sequence order if it is complete, whole and as it was
    /// fragmented (still compressed, from a server). From this call on the message is
    /// handed on: [`receipt`](Self::receipt)'s `next` is past it, and that receipt is owed.
    /// The caller parses a message, and keeps what it holds, before it sends that receipt.
    pub fn take(&mut self) -> Option<(MessageSequence, Vec<u8>)> {
        let front = self.window.front_mut().expect("the window is never empty");
        let whole = front.take_if(|held| held.lacks == 0)?;
        self.window.rotate_left(1);
        self.fragments -= usize::from(whole.entry.count);
        self.next = self.next.next();
        self.owes_receipt = true;
        Some((whole.entry.message, whole.bytes))
    }

    /// What the receiver holds, as the receipt datagram states it: one entry for each
    /// message of the window it holds any fragment of, the one `next` names included. At
    /// most `RECEIPT_BYTES_MAX` once encoded.
    #[must_use]
    pub fn receipt(&self) -> Receipt {
        let held = self.window.iter().flatten();
        Receipt { next: self.next, partial: held.map(|held| held.entry.clone()).collect() }
    }

    /// Whether a fragment has arrived, a duplicate too, or a message has been handed on,
    /// since the receipt last marked sent ([`receipt_sent`](Self::receipt_sent)): a message
    /// taken after the receipt that covered it is one its sender has not heard of. The
    /// network half that owns the receiver sends the receipt at its first pass at least
    /// `RECEIPT_INTERVAL_MILLIS` after the last it sent, and keeps that instant itself.
    #[must_use]
    pub fn owes_receipt(&self) -> bool {
        self.owes_receipt
    }

    /// The caller has sent [`receipt`](Self::receipt).
    pub fn receipt_sent(&mut self) {
        self.owes_receipt = false;
    }

    /// Whether the receiver lacks a fragment of a message it holds part of, or any message
    /// before one it holds, and no fragment it lacked has arrived for
    /// `PARTIAL_MESSAGE_SECONDS` at `now`: the caller ends the connection. The limit is on
    /// standing still, not on a message's length: a fragment that fills a gap, of any
    /// message held, starts the count over. What its owner has not yet given it has not
    /// arrived, so the owner's own silence counts too. Messages that are whole and wait for
    /// [`take`](Self::take) alone are their reader's delay and never expire.
    #[must_use]
    pub fn expired(&self, now: Instant) -> bool {
        self.expires().is_some_and(|at| now >= at)
    }

    /// The instant it [expires](Self::expired) at if no fragment it lacks arrives before.
    pub(crate) fn expires(&self) -> Option<Instant> {
        // What follows the last message held is not lacked: nobody has said it exists.
        let held = self.window.iter().rposition(Option::is_some).map_or(0, |last| last + 1);
        let whole = |held: &Option<Incoming>| held.as_ref().is_some_and(|held| held.lacks == 0);
        let lacks = !self.window.iter().take(held).all(whole);
        self.filled.filter(|_| lacks).map(|at| at + Duration::from_secs(PARTIAL_MESSAGE_SECONDS))
    }

    /// What it has counted.
    #[must_use]
    pub fn counters(&self) -> ChannelCounters {
        self.counters
    }
}
