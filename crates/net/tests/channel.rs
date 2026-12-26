//! The reliable ordered channel, both ends of it, over links in logical time: in order,
//! whole and once whatever the link does; at the wrap of its numbers and at each named
//! cap; its resend clock over the links `lactose-net-host`'s model of it is held to
//! (`crates/net-host/tests/channel.rs`); and what each end makes of a peer that does not
//! keep the rules. Every fragment and every receipt crosses as its bytes, parsed as the
//! end that receives it parses them.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_core::{Error, ErrorKind};
use lactose_net::channel::{ChannelReceiver, ChannelSender, Direction};
use lactose_net::random::SeededEntropy;
use lactose_net::transport::{UdpClient, UdpServer, UdpServerConfig};
use lactose_net::wire::{
    Fragment, FromClient, FromServer, Receipt, ReceiptEntry, WireSchema, encode_receipt,
    parse_from_client,
};
use lactose_net_host::Handshake;
use lactose_net_host::message::MessageSequence;
use lactose_net_host::transport::{Transport, TransportEvent};
use lactose_net_host::wire::{
    DEFAULT_CONNECTIONS_PER_ADDRESS, FRAGMENT_PAYLOAD_BYTES, IDLE_RECEIPT_MILLIS,
    INITIAL_ROUND_TRIP_MILLIS, MAX_FRAGMENTS_PER_MESSAGE, MAX_MESSAGE_BYTES,
    MAX_MESSAGES_IN_FLIGHT, MAX_REASSEMBLY_BYTES, MAX_ROUND_TRIP_MILLIS, MAX_UNREPORTED_BYTES,
    PARTIAL_MESSAGE_SECONDS, RECEIPT_BYTES_MAX, RECEIPT_INTERVAL_MILLIS, UNREPORTED_STALL_SECONDS,
};

use crate::common::{Draws, schema};

const MILLIS: u64 = 1_000;
const SECOND: u64 = 1_000_000;
const INTERVAL: u64 = RECEIPT_INTERVAL_MILLIS * MILLIS;

/// The fragments a receiver may hold.
const REASSEMBLY: usize = MAX_REASSEMBLY_BYTES / FRAGMENT_PAYLOAD_BYTES;

/// Instants of a run's logical time, in microseconds.
#[derive(Clone, Copy)]
struct Clock(Instant);

impl Clock {
    fn new() -> Self {
        Self(Instant::now())
    }

    fn at(self, micros: u64) -> Instant {
        self.0 + Duration::from_micros(micros)
    }
}

fn message(draws: &mut Draws, len: usize) -> Arc<[u8]> {
    draws.bytes(len).into()
}

/// A message of exactly `fragments`, the last a byte.
fn message_of(fragments: usize) -> Arc<[u8]> {
    vec![7; (fragments - 1) * FRAGMENT_PAYLOAD_BYTES + 1].into()
}

/// The fragment `bytes` hold, as the end `direction` names receives it.
fn fragment<'a>(schema: &WireSchema, direction: Direction, bytes: &'a [u8]) -> Fragment<'a> {
    let parsed = match direction {
        Direction::ToClient => schema.parse_from_server(bytes).map(|parsed| match parsed {
            FromServer::Fragment(fragment) => fragment,
            other => panic!("{other:?}"),
        }),
        Direction::ToServer => parse_from_client(bytes).map(|parsed| match parsed {
            FromClient::Fragment(fragment) => fragment,
            other => panic!("{other:?}"),
        }),
    };
    parsed.expect("what a sender writes")
}

/// The receipt after its trip as bytes, as the end that sent the messages receives it.
fn receipt(schema: &WireSchema, direction: Direction, receipt: &Receipt) -> Receipt {
    let mut bytes = Vec::new();
    encode_receipt(receipt, &mut bytes).expect("what a receiver holds");
    assert!(bytes.len() <= RECEIPT_BYTES_MAX);
    match direction {
        Direction::ToClient => match parse_from_client(&bytes).expect("a receipt") {
            FromClient::Receipt(receipt) => receipt,
            other => panic!("{other:?}"),
        },
        Direction::ToServer => match schema.parse_from_server(&bytes).expect("a receipt") {
            FromServer::Receipt(receipt) => receipt,
            other => panic!("{other:?}"),
        },
    }
}

/// Every datagram due at `now`, with the message each is a fragment of.
fn drain(sender: &mut ChannelSender, now: Instant) -> Vec<(MessageSequence, Vec<u8>)> {
    let mut written = Vec::new();
    let mut out = Vec::new();
    while let Some(sequence) = sender.next(now, &mut out) {
        written.push((sequence, std::mem::take(&mut out)));
    }
    assert!(out.is_empty(), "nothing is written when nothing is due");
    written
}

fn kind<T>(result: Result<T, Error>) -> Option<ErrorKind> {
    result.err().map(|error| error.kind())
}

// ---- In order, whole and once ----

/// What a link does to a datagram, in thousandths, and to its delay, in microseconds.
#[derive(Clone, Copy)]
struct Weather {
    loss: usize,
    twice: usize,
    jitter: u64,
}

/// Sends `messages` over a link of `weather` both ways, a few queued at a time, and
/// answers how often a fragment went again. The receiver takes a message only now and
/// then, as one whose reader's mailbox is full does.
fn delivers(direction: Direction, messages: &[Arc<[u8]>], weather: Weather, seed: u64) -> u64 {
    let (schema, clock, mut draws) = (schema(), Clock::new(), Draws::new(seed));
    let mut sender = ChannelSender::new(direction);
    let mut receiver = ChannelReceiver::new(direction);
    let (mut queued, mut taken, mut reported) = (0, 0, 0);
    let mut order = 0_u64;
    let mut down: BinaryHeap<Reverse<(u64, u64, Vec<u8>)>> = BinaryHeap::new();
    let mut up: BinaryHeap<Reverse<(u64, u64, Vec<u8>)>> = BinaryHeap::new();
    let mut last_receipt = 0;
    let mut now = 0;
    while reported < messages.len() {
        now += 1 + draws.below(20 * MILLIS as usize) as u64;
        assert!(now < 40_000 * SECOND, "{taken} taken and {reported} reported");
        let mut put = |link: &mut BinaryHeap<_>, draws: &mut Draws, bytes: Vec<u8>| {
            let copies = 1 + usize::from(draws.below(1000) < weather.twice);
            for _ in 0..copies {
                order += 1;
                let at = now + 5 * MILLIS + draws.below(weather.jitter as usize) as u64;
                if draws.below(1000) >= weather.loss {
                    link.push(Reverse((at, order, bytes.clone())));
                }
            }
        };
        while queued < messages.len() && queued - reported < 40 {
            let sequence = sender.queue(Arc::clone(&messages[queued])).expect("room");
            assert_eq!(sequence.0, queued as u16);
            queued += 1;
        }
        for (_, bytes) in drain(&mut sender, clock.at(now)) {
            put(&mut down, &mut draws, bytes);
        }
        while down.peek().is_some_and(|Reverse((at, ..))| *at <= now) {
            let Reverse((_, _, bytes)) = down.pop().expect("peeked");
            let fragment = fragment(&schema, direction, &bytes);
            receiver.fragment(clock.at(now), fragment).expect("an honest sender");
        }
        if draws.below(3) == 0 {
            while let Some((sequence, message)) = receiver.take() {
                assert_eq!(sequence.0, taken as u16, "in order and once");
                assert_eq!(message, messages[taken][..], "whole");
                taken += 1;
            }
        }
        if receiver.owes_receipt() && now >= last_receipt + INTERVAL {
            last_receipt = now;
            let mut bytes = Vec::new();
            encode_receipt(&receiver.receipt(), &mut bytes).expect("what it holds");
            receiver.receipt_sent();
            put(&mut up, &mut draws, bytes);
        }
        while up.peek().is_some_and(|Reverse((at, ..))| *at <= now) {
            let Reverse((_, _, bytes)) = up.pop().expect("peeked");
            let parsed = match direction {
                Direction::ToClient => match parse_from_client(&bytes) {
                    Ok(FromClient::Receipt(receipt)) => receipt,
                    other => panic!("{other:?}"),
                },
                Direction::ToServer => match schema.parse_from_server(&bytes) {
                    Ok(FromServer::Receipt(receipt)) => receipt,
                    other => panic!("{other:?}"),
                },
            };
            let mut delivered = Vec::new();
            sender.receipt(clock.at(now), &parsed, &mut delivered).expect("an honest peer");
            for sequence in delivered {
                assert_eq!(sequence.0, reported as u16, "reported in order and once");
                reported += 1;
            }
            assert!(reported <= taken, "reported before it was handed on");
        }
        assert!(!sender.stalled(clock.at(now)) && !receiver.expired(clock.at(now)));
    }
    assert_eq!((taken, sender.unreported()), (messages.len(), 0));
    assert_eq!(sender.due(clock.at(now)), None);
    sender.counters().resent
}

#[test]
#[cfg_attr(miri, ignore = "thousands of fragments")]
fn messages_arrive_in_order_whole_and_once_whatever_the_link_does() {
    let weathers = [
        Weather { loss: 0, twice: 0, jitter: 1 },
        Weather { loss: 0, twice: 0, jitter: 60 * MILLIS },
        Weather { loss: 0, twice: 500, jitter: 60 * MILLIS },
        Weather { loss: 200, twice: 0, jitter: 1 },
        Weather { loss: 200, twice: 200, jitter: 60 * MILLIS },
        Weather { loss: 500, twice: 200, jitter: 200 * MILLIS },
    ];
    for (at, weather) in weathers.into_iter().enumerate() {
        for seed in 0..4 {
            let mut draws = Draws::new(100 + seed);
            let messages: Vec<_> = (0..120)
                .map(|_| {
                    let fragments = [1, 1, 2, 5, 40][draws.below(5)];
                    let len = 1 + draws.below(fragments * FRAGMENT_PAYLOAD_BYTES);
                    message(&mut draws, len)
                })
                .collect();
            let resent = delivers(Direction::ToClient, &messages, weather, seed);
            assert!(weather.loss == 0 || resent > 0, "weather {at}, seed {seed}");
            let mut short = |_| {
                let len = 1 + draws.below(60);
                message(&mut draws, len)
            };
            let short: Vec<_> = (0..120).map(&mut short).collect();
            delivers(Direction::ToServer, &short, weather, seed);
        }
    }
}

/// More messages than the sequence has numbers, over a bad link.
#[test]
#[cfg_attr(miri, ignore = "seventy thousand messages")]
fn the_order_holds_across_the_wrap_of_the_numbers() {
    let mut draws = Draws::new(9);
    let messages: Vec<_> = (0..70_000).map(|_| message(&mut draws, 4)).collect();
    let weather = Weather { loss: 100, twice: 100, jitter: 60 * MILLIS };
    delivers(Direction::ToServer, &messages, weather, 3);
}

/// The largest message, and every length about the edge of a fragment.
#[test]
fn a_message_of_any_length_is_the_same_message() {
    let mut draws = Draws::new(11);
    let full = FRAGMENT_PAYLOAD_BYTES;
    let mut lengths = vec![1, 2, full - 1, full, full + 1, 2 * full - 1, 2 * full, 2 * full + 1];
    if !cfg!(miri) {
        lengths.extend([MAX_MESSAGE_BYTES - 1, MAX_MESSAGE_BYTES]);
    }
    let messages: Vec<_> = lengths.into_iter().map(|len| message(&mut draws, len)).collect();
    let weather = Weather { loss: 20, twice: 20, jitter: 20 * MILLIS };
    delivers(Direction::ToClient, &messages, weather, 4);
}

// ---- The resend clock ----

/// A link, in microseconds and thousandths.
#[derive(Clone, Copy, Debug)]
struct Link {
    round_trip: u64,
    jitter: u64,
    loss: usize,
}

#[derive(Debug)]
struct Outcome {
    /// Microseconds from the first send to the message being whole.
    took: u64,
    /// Fragment datagrams sent, resends among them.
    sent: u64,
    /// The sender's estimate at the end, in microseconds.
    estimate: u64,
}

/// One message of `fragments` at sixty datagrams a second over a link that `link_at` gives
/// for an instant, each end pumped every millisecond, as the model of the text is run.
fn clocked(fragments: usize, link_at: &dyn Fn(u64) -> Link, seed: u64) -> Outcome {
    const SLOT: u64 = SECOND / 60;
    let (schema, clock, mut draws) = (schema(), Clock::new(), Draws::new(seed));
    let direction = Direction::ToClient;
    let mut sender = ChannelSender::new(direction);
    let mut receiver = ChannelReceiver::new(direction);
    sender.queue(message_of(fragments)).expect("room");
    let mut down: BinaryHeap<Reverse<(u64, u64, Vec<u8>)>> = BinaryHeap::new();
    let mut up: BinaryHeap<Reverse<(u64, u64)>> = BinaryHeap::new();
    let mut receipts = Vec::new();
    let (mut order, mut sent, mut next_slot, mut last_receipt) = (0, 0, 0, None::<u64>);
    for now in (0..120 * SECOND).step_by(1_000) {
        let link = link_at(now);
        let arrives = |draws: &mut Draws| {
            let lost = draws.below(1000) < link.loss;
            let jitter = draws.below(link.jitter as usize) as u64;
            (!lost).then_some(now + link.round_trip / 2 + jitter)
        };
        while down.peek().is_some_and(|Reverse((at, ..))| *at <= now) {
            let Reverse((_, _, bytes)) = down.pop().expect("peeked");
            let fragment = fragment(&schema, direction, &bytes);
            receiver.fragment(clock.at(now), fragment).expect("an honest sender");
        }
        assert!(!receiver.expired(clock.at(now)) && !sender.stalled(clock.at(now)));
        if receiver.take().is_some() {
            assert_eq!(sent, fragments as u64 + sender.counters().resent);
            let estimate = sender.round_trip().as_micros() as u64;
            return Outcome { took: now, sent, estimate };
        }
        if receiver.owes_receipt() && last_receipt.is_none_or(|last| now >= last + INTERVAL) {
            last_receipt = Some(now);
            if let Some(at) = arrives(&mut draws) {
                up.push(Reverse((at, receipts.len() as u64)));
                receipts.push(receipt(&schema, direction, &receiver.receipt()));
            }
            receiver.receipt_sent();
        }
        while up.peek().is_some_and(|Reverse((at, _))| *at <= now) {
            let Reverse((_, which)) = up.pop().expect("peeked");
            let receipt = &receipts[which as usize];
            sender.receipt(clock.at(now), receipt, &mut Vec::new()).expect("an honest peer");
        }
        let mut bytes = Vec::new();
        if now >= next_slot {
            next_slot += SLOT;
            let due = sender.due(clock.at(now)).expect("unreported");
            let written = sender.next(clock.at(now), &mut bytes).is_some();
            assert_eq!(written, due <= clock.at(now), "due says when next writes");
            if written {
                sent += 1;
                order += 1;
                if let Some(at) = arrives(&mut draws) {
                    down.push(Reverse((at, order, bytes)));
                }
            }
        }
    }
    panic!("not whole in two minutes: {sent} sent for {fragments}");
}

const LAN: Link = Link { round_trip: 2_000, jitter: 1, loss: 0 };
const HOME: Link = Link { round_trip: 50_000, jitter: 10_000, loss: 10 };
const HOME_FULL: Link = Link { round_trip: 250_000, ..HOME };

/// Every fragment once on a link that loses none, whatever its round trip up to what the
/// first delay covers, and as fast as the slots allow.
#[test]
#[cfg_attr(miri, ignore = "seconds of logical time")]
fn a_link_that_loses_nothing_is_sent_each_fragment_once() {
    for (round_trip, jitter) in [(0, 1), (2_000, 1), (20_000, 2_000), (100_000, 10_000)] {
        let link = Link { round_trip, jitter, loss: 0 };
        for fragments in [20, 256, MAX_FRAGMENTS_PER_MESSAGE] {
            let outcome = clocked(fragments, &|_| link, 77);
            assert_eq!(outcome.sent, fragments as u64, "{link:?}: {outcome:?}");
            let ideal = fragments as u64 * SECOND / 60 + round_trip;
            assert!(outcome.took <= ideal + 50_000, "{link:?}: {outcome:?}");
            if fragments > 200 {
                let most = round_trip + 2 * jitter + INTERVAL + 3_000;
                assert!((round_trip..=most).contains(&outcome.estimate), "{link:?}: {outcome:?}");
            }
        }
    }
}

fn at_most_a_tenth_again(outcome: &Outcome) {
    assert!(outcome.sent * 10 <= MAX_FRAGMENTS_PER_MESSAGE as u64 * 11, "{outcome:?}");
}

/// Slower than the first delay of one and a half of 250 ms and an interval: learnt from
/// the fragments that went twice.
#[test]
#[cfg_attr(miri, ignore = "seconds of logical time")]
fn a_round_trip_longer_than_the_first_delay_is_learnt() {
    let slow = Link { round_trip: 450_000, jitter: 1, loss: 0 };
    let outcome = clocked(MAX_FRAGMENTS_PER_MESSAGE, &|_| slow, 77);
    assert!(outcome.sent > MAX_FRAGMENTS_PER_MESSAGE as u64, "the first ones go twice");
    at_most_a_tenth_again(&outcome);
    assert!(outcome.estimate >= slow.round_trip, "{outcome:?}");
}

#[test]
#[cfg_attr(miri, ignore = "seconds of logical time")]
fn a_link_that_slows_down_is_followed_and_one_that_recovers_too() {
    for seed in 0..4 {
        let slows = |now| if now < 3 * SECOND { HOME } else { HOME_FULL };
        let outcome = clocked(MAX_FRAGMENTS_PER_MESSAGE, &slows, seed);
        at_most_a_tenth_again(&outcome);
        assert!(outcome.estimate >= HOME_FULL.round_trip, "seed {seed}: {outcome:?}");

        let recovers = |now| if now < 13 * SECOND { slows(now) } else { HOME };
        let outcome = clocked(MAX_FRAGMENTS_PER_MESSAGE, &recovers, seed);
        at_most_a_tenth_again(&outcome);
        let most = 2 * (HOME.round_trip + 2 * HOME.jitter + INTERVAL + 2_000);
        assert!(outcome.estimate <= most, "seed {seed}: {outcome:?}");
    }
}

/// Half of what is sent is lost: the measures read long, and the cap holds them.
#[test]
#[cfg_attr(miri, ignore = "seconds of logical time")]
fn under_heavy_loss_the_estimate_stays_under_its_cap() {
    let link = Link { round_trip: 80_000, jitter: 10_000, loss: 500 };
    for seed in 0..4 {
        let outcome = clocked(512, &|_| link, seed);
        assert!(outcome.estimate <= MAX_ROUND_TRIP_MILLIS * MILLIS, "seed {seed}: {outcome:?}");
        assert!(outcome.took < 40 * SECOND, "seed {seed}: {outcome:?}");
    }
}

/// The delay to the microsecond: one and a half of the estimate and an interval from the
/// last write, and `due` names that instant.
#[test]
fn a_fragment_is_due_again_at_its_delay_and_not_before() {
    let clock = Clock::new();
    let mut sender = ChannelSender::new(Direction::ToClient);
    assert_eq!(sender.due(clock.at(0)), None);
    sender.queue(message_of(1)).expect("room");
    assert_eq!(sender.due(clock.at(5)), Some(clock.at(5)), "never written");
    assert_eq!(drain(&mut sender, clock.at(10)).len(), 1);
    let delay = INITIAL_ROUND_TRIP_MILLIS * MILLIS * 3 / 2 + INTERVAL;
    assert_eq!(sender.due(clock.at(10)), Some(clock.at(10 + delay)));
    assert!(drain(&mut sender, clock.at(9 + delay)).is_empty());
    assert_eq!(drain(&mut sender, clock.at(10 + delay)).len(), 1);
    // From the last write, not the first.
    assert_eq!(sender.due(clock.at(10 + delay)), Some(clock.at(10 + 2 * delay)));
    assert_eq!(sender.counters().resent, 1);
}

/// The oldest message's fragments first, and of one message a resend before one never sent.
#[test]
fn a_resend_goes_before_a_fragment_never_sent() {
    let (schema, clock) = (schema(), Clock::new());
    let mut sender = ChannelSender::new(Direction::ToClient);
    sender.queue(message_of(3)).expect("room");
    sender.queue(message_of(1)).expect("room");
    let mut bytes = Vec::new();
    sender.next(clock.at(0), &mut bytes).expect("due");
    let next = |sender: &mut ChannelSender| {
        let mut bytes = Vec::new();
        let sequence = sender.next(clock.at(SECOND), &mut bytes)?;
        Some((sequence.0, fragment(&schema, Direction::ToClient, &bytes).index))
    };
    let order: Vec<_> = std::iter::from_fn(|| next(&mut sender)).collect();
    assert_eq!(order, [(0, 0), (0, 1), (0, 2), (1, 0)]);
}

/// The network half reads a receipt's instant on its own thread, a little after the `now`
/// of the packer's next pass: neither end's measure goes below nothing or wraps.
#[test]
fn an_instant_before_the_latest_counts_as_the_latest() {
    let clock = Clock::new();
    let mut sender = ChannelSender::new(Direction::ToClient);
    let mut receiver = ChannelReceiver::new(Direction::ToClient);
    let schema = schema();
    sender.queue(message_of(2)).expect("room");
    let (_, first) = drain(&mut sender, clock.at(SECOND)).remove(0);
    receiver
        .fragment(clock.at(SECOND), fragment(&schema, Direction::ToClient, &first))
        .expect("honest");
    // The receipt arrived before the send it answers was stamped: measured as nothing.
    sender.receipt(clock.at(0), &receiver.receipt(), &mut Vec::new()).expect("honest");
    let eighth = Duration::from_millis(INITIAL_ROUND_TRIP_MILLIS) / 8;
    let estimate = sender.round_trip();
    assert_eq!(estimate, Duration::from_millis(INITIAL_ROUND_TRIP_MILLIS) - eighth);
    // The receipt is a little after the `now` that follows it.
    sender.receipt(clock.at(9 * SECOND), &receiver.receipt(), &mut Vec::new()).expect("honest");
    assert_eq!(drain(&mut sender, clock.at(2 * SECOND)).len(), 1, "due by nine seconds");
    let delay = estimate + estimate / 2 + Duration::from_micros(INTERVAL);
    assert_eq!(sender.due(clock.at(0)), Some(clock.at(9 * SECOND) + delay));
    assert!(!sender.stalled(clock.at(0)) && !receiver.expired(clock.at(0)));
}

// ---- The caps ----

#[test]
fn a_message_longer_than_its_direction_allows_is_not_queued() {
    for (direction, most) in
        [(Direction::ToClient, MAX_MESSAGE_BYTES), (Direction::ToServer, FRAGMENT_PAYLOAD_BYTES)]
    {
        let mut sender = ChannelSender::new(direction);
        for len in [0, most + 1] {
            let refused = sender.queue(vec![1; len].into());
            assert_eq!(kind(refused), Some(ErrorKind::InvalidData), "{len}");
        }
        assert_eq!((sender.unreported(), sender.due(Instant::now())), (0, None));
        assert_eq!(sender.queue(vec![1; most].into()).expect("room"), MessageSequence(0));
    }
}

#[test]
fn a_peer_that_reports_nothing_is_kept_four_mebibytes_for() {
    // Counted at a full fragment each, so a byte is as dear as 1,193.
    let most = MAX_UNREPORTED_BYTES / FRAGMENT_PAYLOAD_BYTES;
    let mut sender = ChannelSender::new(Direction::ToClient);
    for _ in 0..most / 1000 {
        sender.queue(message_of(1000)).expect("room");
    }
    for _ in 0..most % 1000 {
        sender.queue(message_of(1)).expect("room");
    }
    let queued = sender.unreported();
    assert_eq!(kind(sender.queue(message_of(1))), Some(ErrorKind::ResourceExhausted));
    assert_eq!(sender.unreported(), queued);
}

/// At most thirty-two messages, and no more fragments than a receiver holds, however many
/// slots there are; one reported lets the next begin.
#[test]
#[cfg_attr(miri, ignore = "thousands of fragments")]
fn no_more_is_begun_than_a_receiver_holds() {
    let (schema, clock) = (schema(), Clock::new());
    let direction = Direction::ToClient;
    let pass = |sender: &mut ChannelSender, receiver: &mut ChannelReceiver, at| {
        for (_, bytes) in drain(sender, clock.at(at)) {
            receiver.fragment(clock.at(at), fragment(&schema, direction, &bytes)).expect("held");
        }
    };

    let mut sender = ChannelSender::new(direction);
    let mut receiver = ChannelReceiver::new(direction);
    for _ in 0..MAX_MESSAGES_IN_FLIGHT + 2 {
        sender.queue(message_of(1)).expect("room");
    }
    pass(&mut sender, &mut receiver, 0);
    let begun = |sender: &ChannelSender| {
        (0..40).take_while(|&at| sender.begun(MessageSequence(at))).count()
    };
    assert_eq!(begun(&sender), MAX_MESSAGES_IN_FLIGHT);
    assert_eq!(receiver.receipt().partial.len(), MAX_MESSAGES_IN_FLIGHT);
    assert_eq!(receiver.take().expect("whole").0, MessageSequence(0));
    let mut delivered = Vec::new();
    let held = receipt(&schema, direction, &receiver.receipt());
    sender.receipt(clock.at(1), &held, &mut delivered).expect("honest");
    assert_eq!(delivered, [MessageSequence(0)]);
    pass(&mut sender, &mut receiver, 2);
    assert_eq!(begun(&sender), MAX_MESSAGES_IN_FLIGHT + 1, "the first is begun, and one more");
    assert!(!sender.begun(MessageSequence(u16::MAX - 40_000)), "never queued");

    // A receiver holds 1,757 fragments: the largest message and one of 733, not of 734.
    for (second, begins) in [(REASSEMBLY - 1024, true), (REASSEMBLY - 1023, false)] {
        let mut sender = ChannelSender::new(direction);
        let mut receiver = ChannelReceiver::new(direction);
        sender.queue(message_of(1024)).expect("room");
        sender.queue(message_of(second)).expect("room");
        sender.queue(message_of(1)).expect("room");
        pass(&mut sender, &mut receiver, 0);
        assert_eq!(sender.begun(MessageSequence(1)), begins);
        // And none after one that waits.
        assert!(!sender.begun(MessageSequence(2)));
    }
}

/// The receiver's side of the same caps, against a sender that does not keep them.
#[test]
fn a_receiver_refuses_what_no_sender_that_keeps_the_rules_sends() {
    let now = Instant::now();
    let piece = [5; FRAGMENT_PAYLOAD_BYTES + 1];
    let full = FRAGMENT_PAYLOAD_BYTES;
    let of = |message, index, count, len| Fragment {
        message: MessageSequence(message),
        index,
        count,
        piece: &piece[..len],
    };
    let mut receiver = ChannelReceiver::new(Direction::ToClient);
    receiver.fragment(now, of(1, 0, 1024, full)).expect("the largest");
    receiver.receipt_sent();
    let held = receiver.receipt();
    for fragment in [
        of(1, 1, 1023, full),
        of(1, 0, 1023, full),
        of(2, 0, 734, full),
        of(2, 0, 1025, full),
        of(2, 0, 0, full),
        of(2, 2, 2, full),
        of(2, 0, 2, full - 1),
        of(2, 1, 2, full + 1),
        of(2, 1, 2, 0),
    ] {
        let refused = receiver.fragment(now, fragment);
        assert_eq!(kind(refused), Some(ErrorKind::InvalidData), "{fragment:?}");
        assert_eq!((receiver.receipt(), receiver.owes_receipt()), (held.clone(), false));
    }
    receiver.fragment(now, of(2, 0, 733, full)).expect("as much as it holds");
    let refused = receiver.fragment(now, of(3, 0, 1, 1));
    assert_eq!(kind(refused), Some(ErrorKind::InvalidData), "one fragment more");

    let mut receiver = ChannelReceiver::new(Direction::ToServer);
    assert!(receiver.fragment(now, of(0, 0, 2, full)).is_err(), "a server reassembles nothing");
    receiver.fragment(now, of(0, 0, 1, full)).expect("a client's message");
}

#[test]
fn a_fragment_outside_the_window_changes_nothing_but_the_count() {
    let now = Instant::now();
    let of =
        |message| Fragment { message: MessageSequence(message), index: 0, count: 1, piece: &[1] };
    let mut receiver = ChannelReceiver::new(Direction::ToClient);
    receiver.fragment(now, of(0)).expect("in the window");
    assert!(receiver.take().is_some() && receiver.take().is_none());
    receiver.receipt_sent();
    receiver.fragment(now, of(32)).expect("the last of the window");
    receiver.receipt_sent();
    let held = receiver.receipt();
    for (message, duplicate, outside) in [(0, 1, 0), (33, 1, 1), (32, 2, 1), (u16::MAX, 3, 1)] {
        // One it cannot judge is not judged: a stale fragment of another count is no error.
        receiver.fragment(now, of(message)).expect("counted");
        let counters = receiver.counters();
        assert_eq!((counters.duplicate, counters.outside), (duplicate, outside), "{message}");
        assert_eq!(receiver.receipt(), held);
        assert!(receiver.owes_receipt(), "its sender did not hear the last receipt");
        receiver.receipt_sent();
    }
}

/// What a duplicate holds is not looked at: the message is what came first.
#[test]
fn a_duplicate_with_other_bytes_changes_nothing() {
    let now = Instant::now();
    let sent = message(&mut Draws::new(21), 2 * FRAGMENT_PAYLOAD_BYTES + 700);
    let pieces: Vec<_> = sent.chunks(FRAGMENT_PAYLOAD_BYTES).collect();
    let of = |index: usize, piece| Fragment {
        message: MessageSequence(0),
        index: index as u16,
        count: 3,
        piece,
    };
    let others = [0xee; FRAGMENT_PAYLOAD_BYTES];
    let mut receiver = ChannelReceiver::new(Direction::ToClient);
    // Before the message is whole and after, and a last piece of another length too.
    for (index, other) in [(2, 700), (0, FRAGMENT_PAYLOAD_BYTES), (1, FRAGMENT_PAYLOAD_BYTES)] {
        receiver.fragment(now, of(index, pieces[index])).expect("honest");
        receiver.fragment(now, of(index, &others[..other])).expect("counted");
        receiver.fragment(now, of(2, &others[..9])).expect("counted");
    }
    assert_eq!(receiver.counters().duplicate, 6);
    let (_, taken) = receiver.take().expect("whole");
    assert!(taken == sent[..], "the bytes that came first");
}

// ---- A peer that does not keep the rules, or falls silent ----

/// Two messages written whole, a third of three fragments with one written, a fourth not
/// begun: every receipt that reports more than that is refused and changes nothing.
#[test]
fn a_peer_that_acknowledges_what_was_never_sent_is_refused() {
    let clock = Clock::new();
    let sender = || {
        let mut sender = ChannelSender::new(Direction::ToClient);
        for fragments in [1, 9, 3, 1] {
            sender.queue(message_of(fragments)).expect("room");
        }
        for _ in 0..11 {
            sender.next(clock.at(0), &mut Vec::new()).expect("due");
        }
        assert!(sender.begun(MessageSequence(2)) && !sender.begun(MessageSequence(3)));
        sender
    };
    let entry = |message, count, held: &[u8]| ReceiptEntry {
        message: MessageSequence(message),
        count,
        held: held.to_vec(),
    };
    let of = |next, partial: &[ReceiptEntry]| Receipt {
        next: MessageSequence(next),
        partial: partial.to_vec(),
    };
    let refused = [
        ("past the last begun", of(4, &[])),
        ("past one not written whole", of(3, &[])),
        ("nearly half the range past", of(32_767, &[])),
        ("half the range, which is neither before nor after", of(32_768, &[])),
        ("one never begun", of(0, &[entry(3, 1, &[1])])),
        ("one never queued", of(0, &[entry(9, 1, &[1])])),
        ("one behind its next", of(2, &[entry(1, 9, &[1, 0])])),
        ("another count", of(0, &[entry(1, 10, &[1, 0])])),
        ("a count of none", of(0, &[entry(1, 0, &[])])),
        ("a short bitmap", of(0, &[entry(1, 9, &[1])])),
        ("a bit past the count", of(0, &[entry(1, 9, &[1, 2])])),
        ("a fragment not written", of(0, &[entry(2, 3, &[0b11])])),
        ("one that is, then one that is not", of(1, &[entry(1, 9, &[1, 0]), entry(3, 1, &[1])])),
    ];
    for (what, receipt) in refused {
        let mut sender = sender();
        let mut delivered = Vec::new();
        let answer = sender.receipt(clock.at(SECOND), &receipt, &mut delivered);
        assert_eq!(kind(answer), Some(ErrorKind::InvalidData), "{what}");
        assert_eq!((delivered.len(), sender.unreported()), (0, 4), "{what}");
        assert_eq!(sender.round_trip(), Duration::from_millis(INITIAL_ROUND_TRIP_MILLIS), "{what}");
        assert_eq!(sender.counters(), Default::default(), "{what}");
        // Nothing was covered: every fragment written is due again, in its order.
        assert_eq!(drain(&mut sender, clock.at(SECOND)).len(), 14, "{what}");
    }

    // As much as was sent is no error, nor is saying it twice or late.
    let mut sender = sender();
    let mut delivered = Vec::new();
    let all = of(2, &[entry(2, 3, &[0b01])]);
    sender.receipt(clock.at(1), &all, &mut delivered).expect("what was sent");
    assert_eq!(delivered, [MessageSequence(0), MessageSequence(1)]);
    sender.receipt(clock.at(2), &all, &mut delivered).expect("said twice");
    for next in [0, 1, u16::MAX, 32_771] {
        let old = of(next, &[entry(next, 700, &[1])]);
        sender.receipt(clock.at(3), &old, &mut delivered).expect("stale");
    }
    assert_eq!((delivered.len(), sender.counters().stale), (2, 4));
    // An idle peer's, once everything is reported.
    drain(&mut sender, clock.at(4));
    sender.receipt(clock.at(5), &of(4, &[]), &mut delivered).expect("all of it");
    sender.receipt(clock.at(6), &of(4, &[]), &mut delivered).expect("an idle peer");
    assert_eq!((delivered.len(), sender.unreported()), (4, 0));
    let past = sender.receipt(clock.at(7), &of(5, &[]), &mut delivered);
    assert_eq!(kind(past), Some(ErrorKind::InvalidData));
}

/// A message the receiver held whole when it sent its receipt, and handed on after: the
/// sender hears that it was, though no other fragment ever comes.
#[test]
fn a_message_taken_after_its_receipt_is_reported_too() {
    let (schema, clock, direction) = (schema(), Clock::new(), Direction::ToClient);
    let mut sender = ChannelSender::new(direction);
    let mut receiver = ChannelReceiver::new(direction);
    let sequence = sender.queue(message_of(2)).expect("room");
    for (_, bytes) in drain(&mut sender, clock.at(0)) {
        receiver.fragment(clock.at(1), fragment(&schema, direction, &bytes)).expect("honest");
    }
    let mut delivered = Vec::new();
    sender.receipt(clock.at(2), &receiver.receipt(), &mut delivered).expect("honest");
    receiver.receipt_sent();
    assert!(delivered.is_empty() && !receiver.owes_receipt());
    // Its reader had no room until now.
    receiver.take().expect("whole");
    assert!(receiver.owes_receipt(), "the sender has not heard that it was handed on");
    sender.receipt(clock.at(3), &receiver.receipt(), &mut delivered).expect("honest");
    assert_eq!(delivered, [sequence]);
}

/// The receipt that said so is lost. Every fragment is covered, so none would go again,
/// the receiver would owe nothing, and the sender would end a connection that is well: it
/// asks after the message instead, a fragment a second, and only for the oldest.
#[test]
fn a_message_whose_last_receipt_was_lost_is_asked_after() {
    let (schema, clock, direction) = (schema(), Clock::new(), Direction::ToClient);
    let mut sender = ChannelSender::new(direction);
    let mut receiver = ChannelReceiver::new(direction);
    for fragments in [3, 1] {
        sender.queue(message_of(fragments)).expect("room");
    }
    for (_, bytes) in drain(&mut sender, clock.at(0)) {
        receiver.fragment(clock.at(0), fragment(&schema, direction, &bytes)).expect("honest");
    }
    let mut delivered = Vec::new();
    sender.receipt(clock.at(0), &receiver.receipt(), &mut delivered).expect("honest");
    while receiver.take().is_some() {}
    receiver.receipt_sent(); // And lost.
    let idle = IDLE_RECEIPT_MILLIS * MILLIS;
    assert_eq!(sender.due(clock.at(1)), Some(clock.at(idle)));
    assert!(drain(&mut sender, clock.at(idle - 1)).is_empty());
    let asked = drain(&mut sender, clock.at(idle));
    assert_eq!(asked.len(), 1);
    let asked = fragment(&schema, direction, &asked[0].1);
    assert_eq!((asked.message.0, asked.index), (0, 2));
    assert_eq!(sender.due(clock.at(idle)), Some(clock.at(2 * idle)), "and again if it must");
    receiver.fragment(clock.at(idle), asked).expect("honest");
    assert!(receiver.owes_receipt());
    sender.receipt(clock.at(idle), &receiver.receipt(), &mut delivered).expect("honest");
    assert_eq!((delivered.len(), sender.unreported()), (2, 0));
}

#[test]
fn a_sender_stalls_when_nothing_is_reported_and_a_receiver_expires_when_nothing_fills() {
    let (schema, clock, direction) = (schema(), Clock::new(), Direction::ToClient);
    let limit = UNREPORTED_STALL_SECONDS * SECOND;
    assert_eq!(limit, PARTIAL_MESSAGE_SECONDS * SECOND);
    let mut sender = ChannelSender::new(direction);
    let mut receiver = ChannelReceiver::new(direction);
    sender.queue(message_of(3)).expect("room");
    assert!(!sender.stalled(clock.at(9 * limit)), "not begun");
    let start = 5 * SECOND;
    let fragments = drain(&mut sender, clock.at(start));
    assert!(
        !sender.stalled(clock.at(start + limit - 1)) && sender.stalled(clock.at(start + limit))
    );
    assert!(!receiver.expired(clock.at(9 * limit)), "nothing held");
    let give = |receiver: &mut ChannelReceiver, at: usize, now| {
        let fragment = fragment(&schema, direction, &fragments[at].1);
        receiver.fragment(clock.at(now), fragment).expect("honest");
    };
    give(&mut receiver, 0, start);
    // One that fills a gap starts the count over at both ends, and a duplicate at neither.
    give(&mut receiver, 1, start + limit - 1);
    sender
        .receipt(clock.at(start + limit - 1), &receiver.receipt(), &mut Vec::new())
        .expect("honest");
    let again = start + limit + SECOND;
    give(&mut receiver, 1, again);
    sender.receipt(clock.at(again), &receiver.receipt(), &mut Vec::new()).expect("honest");
    let end = start + 2 * limit - 1;
    assert!(!receiver.expired(clock.at(end - 1)) && receiver.expired(clock.at(end)));
    assert!(!sender.stalled(clock.at(end - 1)) && sender.stalled(clock.at(end)));
    // Whole, it waits for its reader for as long as that takes.
    give(&mut receiver, 2, end);
    assert!(!receiver.expired(clock.at(end + 9 * limit)));
}

/// A receipt that passes a message is news, though every fragment was covered long before:
/// the peer's consumer took it.
#[test]
fn a_message_passed_starts_the_senders_count_over() {
    let (schema, clock, direction) = (schema(), Clock::new(), Direction::ToClient);
    let mut sender = ChannelSender::new(direction);
    let mut receiver = ChannelReceiver::new(direction);
    for _ in 0..2 {
        sender.queue(message_of(1)).expect("room");
    }
    for (_, bytes) in drain(&mut sender, clock.at(0)) {
        receiver.fragment(clock.at(0), fragment(&schema, direction, &bytes)).expect("honest");
    }
    let mut delivered = Vec::new();
    sender.receipt(clock.at(0), &receiver.receipt(), &mut delivered).expect("honest");
    receiver.take().expect("whole");
    let (limit, taken) = (UNREPORTED_STALL_SECONDS * SECOND, 19 * SECOND);
    sender.receipt(clock.at(taken), &receiver.receipt(), &mut delivered).expect("honest");
    assert_eq!((delivered.len(), sender.unreported()), (1, 1));
    assert!(!sender.stalled(clock.at(21 * SECOND)));
    assert!(!sender.stalled(clock.at(taken + limit - 1)));
    assert!(sender.stalled(clock.at(taken + limit)));
}

/// A message that is missing whole, before one that is held, is lacked as a fragment is.
#[test]
fn a_gap_before_a_whole_message_expires_too() {
    let clock = Clock::new();
    let of =
        |message| Fragment { message: MessageSequence(message), index: 0, count: 1, piece: &[1] };
    let mut receiver = ChannelReceiver::new(Direction::ToServer);
    receiver.fragment(clock.at(0), of(1)).expect("in the window");
    let limit = PARTIAL_MESSAGE_SECONDS * SECOND;
    assert!(!receiver.expired(clock.at(limit - 1)) && receiver.expired(clock.at(limit)));
    receiver.fragment(clock.at(limit), of(0)).expect("in the window");
    assert!(!receiver.expired(clock.at(9 * limit)));
    assert!(receiver.take().is_some() && receiver.take().is_some());
    assert!(!receiver.expired(clock.at(9 * limit)));
}

// ---- Over a socket ----

/// One message of two hundred fragments over UDP on the machine's own loopback address, at
/// the wall's clock. The link may lose what a burst overruns, so no more than thirty-two
/// datagrams leave between two of the client's polls.
#[test]
#[cfg_attr(miri, ignore = "a socket")]
fn a_message_crosses_a_socket() {
    const HANDSHAKE: Handshake = Handshake {
        protocol: lactose_net_host::handshake::ProtocolHash(1),
        build: lactose_net_host::handshake::BoundaryBuildId(2),
        cooked: lactose_net_host::handshake::CookedDataHash(3),
    };
    let (schema, direction) = (schema(), Direction::ToClient);
    let config = UdpServerConfig {
        handshake: HANDSHAKE,
        connections: 1,
        per_address: DEFAULT_CONNECTIONS_PER_ADDRESS,
    };
    let any = "127.0.0.1:0".parse().expect("an address");
    let mut server =
        UdpServer::bind(any, config, Box::new(SeededEntropy::new(1))).expect("a socket");
    let mut draws = Draws::new(12);
    let credential = draws.bytes(16);
    let entropy = Box::new(SeededEntropy::new(2));
    let mut client =
        UdpClient::dial(server.local_address(), HANDSHAKE, &credential, entropy).expect("a socket");
    let content = message(&mut draws, 200 * FRAGMENT_PAYLOAD_BYTES);
    let mut sender = ChannelSender::new(direction);
    let mut receiver = ChannelReceiver::new(direction);
    let sequence = sender.queue(Arc::clone(&content)).expect("room");
    let (mut to_client, mut to_server) = (None, None);
    let (mut taken, mut delivered, mut events) = (Vec::new(), Vec::new(), Vec::new());
    let began = Instant::now();
    let mut last_receipt = began;
    while delivered.is_empty() {
        assert!(began.elapsed() < Duration::from_secs(60), "{:?}", sender.counters());
        let now = Instant::now();
        server.poll(now, &mut events);
        for event in events.drain(..) {
            match event {
                TransportEvent::Connected(connection) => to_client = Some(connection),
                TransportEvent::Disconnected { reason, .. } => panic!("{reason:?}"),
                TransportEvent::Received(datagram) => {
                    let Ok(FromClient::Receipt(receipt)) = parse_from_client(datagram.payload())
                    else {
                        panic!("{datagram:?}")
                    };
                    sender.receipt(now, &receipt, &mut delivered).expect("honest");
                }
            }
        }
        let mut bytes = Vec::new();
        for _ in 0..32 {
            let Some(to) = to_client else { break };
            if sender.next(now, &mut bytes).is_none() {
                break;
            }
            server.send(to, &bytes).expect("a connection");
            bytes.clear();
        }
        client.poll(now, &mut events);
        for event in events.drain(..) {
            match event {
                TransportEvent::Connected(connection) => to_server = Some(connection),
                TransportEvent::Disconnected { reason, .. } => panic!("{reason:?}"),
                TransportEvent::Received(datagram) => {
                    let fragment = fragment(&schema, direction, datagram.payload());
                    receiver.fragment(now, fragment).expect("honest");
                }
            }
        }
        taken.extend(receiver.take());
        let waited = now.duration_since(last_receipt).as_micros() as u64 >= INTERVAL;
        if let Some(to) = to_server.filter(|_| receiver.owes_receipt() && waited) {
            encode_receipt(&receiver.receipt(), &mut bytes).expect("what it holds");
            client.send(to, &bytes).expect("a connection");
            receiver.receipt_sent();
            last_receipt = now;
        }
        std::thread::sleep(Duration::from_micros(500));
    }
    assert_eq!(delivered, [sequence]);
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0], (sequence, content.to_vec()));
}
