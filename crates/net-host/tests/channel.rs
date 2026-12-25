//! The reliable channel's resend clock and its receipt, as `lactose_net_host::wire` states
//! them, in a model small enough to read: one message of some fragments to a client
//! under a join budget, over a link with a round trip, jitter and loss.
//!
//! The first review of milestone 4's facade ran this model against the first draft's
//! text and found three things the text got wrong (D200's fix round, A3, A4, A5, A13).
//! A fragment was due again a round trip and a half after it was sent, which is nothing
//! over a loopback and less than the peer's wait for its receipt interval on a fast
//! link, so every fragment went twice. The server had no round trip to count with. And a
//! receipt's entries were read as leaving out the message `next` names, the one a sender
//! most needs to hear of, so a long message was never done. Each is a rule of the model
//! here that a test unsets.
//!
//! The second review found the clock that fix round wrote deaf above its own delay (N2
//! of its first part). Only a fragment sent once was measured, so on a link whose round
//! trip, with the peer's wait for its receipt interval, passes a round trip and a half
//! of the estimate, every fragment was sent again before its receipt, none was measured,
//! and the estimate stood still for as long as the link stayed so: twice the datagrams
//! into a link that had just slowed down. The measure is from a fragment's first send
//! now, sent again or not, and the estimate has a cap.
//!
//! What that measure costs. For a fragment the link lost, the first send was never
//! answered: the measure runs from it to the receipt of a later send, so it reads the
//! resend delay too long, at least. Under loss the estimate therefore sits above the
//! link's round trip, by more the more is lost, and a fragment lost then waits longer
//! for its resend. It never reads short, so it never sends a fragment before its receipt
//! could arrive, which is the defect the clock is there to prevent; and it is bounded by
//! `MAX_ROUND_TRIP_MILLIS`, without which heavy loss feeds each long measure into the
//! next delay and the estimate runs away.
//!
//! The model is of the text and not of `lactose-net`'s sender, which does not exist yet:
//! `net-channel` builds to the same text and is held to these figures by its own tests.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::common::Rng;
use lactose_net_host::wire::{
    DATAGRAM_RECEIPT, FRAGMENT_PAYLOAD_BYTES, INITIAL_ROUND_TRIP_MILLIS, MAX_FRAGMENTS_PER_MESSAGE,
    MAX_MESSAGES_IN_FLIGHT, MAX_REASSEMBLY_BYTES, MAX_ROUND_TRIP_MILLIS, PARTIAL_MESSAGE_SECONDS,
    RECEIPT_BYTES_MAX, RECEIPT_INTERVAL_MILLIS,
};

/// What the model does of the text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Text {
    /// The resend delay counts the peer's receipt interval, and the round trip is the
    /// sender's own estimate. Unset, the delay is a round trip and a half of the link's
    /// true round trip and nothing more.
    counts_the_interval: bool,
    /// A receipt has an entry for the message `next` names.
    states_next: bool,
    /// A round trip is measured from a fragment's first send to the first receipt that
    /// covers it, sent again or not. Unset, only a fragment sent once is measured.
    measures_from_the_first_send: bool,
    /// The estimate is at most `MAX_ROUND_TRIP_MILLIS`.
    caps_the_estimate: bool,
}

impl Text {
    const AS_WRITTEN: Self = Self {
        counts_the_interval: true,
        states_next: true,
        measures_from_the_first_send: true,
        caps_the_estimate: true,
    };
    /// The fix round's first text: a fragment sent twice measures nothing.
    const SENT_ONCE_ALONE: Self =
        Self { measures_from_the_first_send: false, caps_the_estimate: false, ..Self::AS_WRITTEN };
}

/// A link, in microseconds and thousandths.
#[derive(Clone, Copy, Debug)]
struct Link {
    round_trip: u64,
    jitter: u64,
    loss: u64,
}

#[derive(Debug)]
struct Outcome {
    /// Microseconds from the first send to the last fragment's arrival.
    took: u64,
    /// Fragment datagrams sent, resends among them.
    sent: u64,
    /// The longest the receiver held part of the message with no fragment it lacked
    /// arriving, in microseconds.
    stalled: u64,
    /// The sender's estimate at the end, in microseconds.
    estimate: u64,
}

const MICROS: u64 = 1_000;
const PER_SECOND: u64 = 60;
/// Both ends pump at least this often (`MAX_WAIT`).
const STEP: u64 = 1_000;

fn jittered(rng: &mut Rng, link: Link) -> u64 {
    link.round_trip / 2 + if link.jitter == 0 { 0 } else { rng.below(link.jitter) }
}

/// One message of `fragments` under `text` over `link`; `None` if it is not whole after
/// two minutes.
fn run(text: Text, fragments: usize, link: Link, seed: u64) -> Option<Outcome> {
    run_on(text, fragments, &|_| link, seed)
}

/// The same over a link that changes: `link_at` answers what the link is at an instant,
/// in microseconds from the first send.
fn run_on(
    text: Text,
    fragments: usize,
    link_at: &dyn Fn(u64) -> Link,
    seed: u64,
) -> Option<Outcome> {
    let mut rng = Rng::new(seed);
    let slot = 1_000_000 / PER_SECOND;
    let interval = RECEIPT_INTERVAL_MILLIS * MICROS;
    // The sender.
    let mut last_sent: Vec<Option<u64>> = vec![None; fragments];
    let mut first_sent: Vec<Option<u64>> = vec![None; fragments];
    let mut sends = vec![0_u32; fragments];
    let mut covered = vec![false; fragments];
    let mut estimate = INITIAL_ROUND_TRIP_MILLIS * MICROS;
    let (mut sent, mut next_slot) = (0_u64, 0_u64);
    // The receiver.
    let mut held = vec![false; fragments];
    let (mut owes, mut last_receipt) = (false, None::<u64>);
    let (mut first, mut progress, mut stalled) = (None::<u64>, 0_u64, 0_u64);
    // The link: (arrival, order, what).
    let mut to_client: BinaryHeap<Reverse<(u64, u64, usize)>> = BinaryHeap::new();
    let mut to_server: BinaryHeap<Reverse<(u64, u64, Vec<bool>)>> = BinaryHeap::new();
    let mut order = 0_u64;

    let mut now = 0_u64;
    while now < 120_000_000 {
        let link = link_at(now);
        while to_client.peek().is_some_and(|Reverse((at, ..))| *at <= now) {
            let Reverse((_, _, index)) = to_client.pop().expect("peeked");
            if !held[index] {
                held[index] = true;
                if first.is_some() {
                    stalled = stalled.max(now - progress);
                }
                progress = now;
            }
            first.get_or_insert(now);
            // A duplicate owes a receipt too: the sender did not hear the last one.
            owes = true;
        }
        if held.iter().all(|&held| held) {
            return Some(Outcome { took: now, sent, stalled, estimate });
        }
        if first.is_some() {
            stalled = stalled.max(now - progress);
        }
        if owes && last_receipt.is_none_or(|last| now >= last + interval) {
            owes = false;
            last_receipt = Some(now);
            if rng.below(1000) >= link.loss {
                order += 1;
                to_server.push(Reverse((now + jittered(&mut rng, link), order, held.clone())));
            }
        }
        while to_server.peek().is_some_and(|Reverse((at, ..))| *at <= now) {
            let Reverse((_, _, bits)) = to_server.pop().expect("peeked");
            if !text.states_next {
                // The one message in flight is the one `next` names: no entry, no bits.
                continue;
            }
            for (index, holds) in bits.into_iter().enumerate() {
                if holds && !covered[index] {
                    covered[index] = true;
                    if text.measures_from_the_first_send || sends[index] == 1 {
                        // From the first send: of a fragment sent again it reads long,
                        // by the wait for the resend, and never short.
                        let measure = now - first_sent[index].expect("sent");
                        estimate = estimate - estimate / 8 + measure / 8;
                        if text.caps_the_estimate {
                            estimate = estimate.min(MAX_ROUND_TRIP_MILLIS * MICROS);
                        }
                    }
                }
            }
        }
        if now >= next_slot {
            // Sixty a second on the average, whatever the pump's step.
            next_slot += slot;
            let delay = if text.counts_the_interval {
                estimate + estimate / 2 + interval
            } else {
                link.round_trip + link.round_trip / 2
            };
            let due = |index: &usize| {
                !covered[*index] && last_sent[*index].is_some_and(|at| now >= at + delay)
            };
            let again = (0..fragments).find(due);
            let fresh = (0..fragments).find(|&index| last_sent[index].is_none());
            if let Some(index) = again.or(fresh) {
                last_sent[index] = Some(now);
                first_sent[index].get_or_insert(now);
                sends[index] += 1;
                sent += 1;
                if rng.below(1000) >= link.loss {
                    order += 1;
                    to_client.push(Reverse((now + jittered(&mut rng, link), order, index)));
                }
            }
        }
        now += STEP;
    }
    None
}

const LOOPBACK: Link = Link { round_trip: 0, jitter: 0, loss: 0 };
const LAN: Link = Link { round_trip: 2_000, jitter: 0, loss: 0 };
const FAR: Link = Link { round_trip: 100_000, jitter: 10_000, loss: 0 };
const LINKS: [Link; 5] = [
    LOOPBACK,
    LAN,
    Link { round_trip: 20_000, jitter: 2_000, loss: 0 },
    Link { round_trip: 50_000, jitter: 5_000, loss: 0 },
    FAR,
];

/// Reviews A3 and A4. On a link that loses nothing, no fragment is sent twice: the
/// delay is never shorter than the time a receipt takes to come back, whatever the round
/// trip, since it counts the peer's receipt interval and the sender's own measure, which
/// includes that wait.
#[test]
fn a_fragment_is_not_sent_again_before_its_receipt_could_arrive() {
    for link in LINKS {
        for fragments in [20, 129, 256, MAX_FRAGMENTS_PER_MESSAGE] {
            let outcome = run(Text::AS_WRITTEN, fragments, link, 77).expect("whole");
            assert_eq!(outcome.sent, fragments as u64, "{link:?}, {fragments}: {outcome:?}");
            // As fast as the budget allows: a slot a fragment, and the way there.
            let ideal = fragments as u64 * (1_000_000 / PER_SECOND) + link.round_trip;
            assert!(outcome.took <= ideal + 50_000, "{link:?}, {fragments}: {outcome:?}");
        }
    }
}

/// The first draft's delay, a round trip and a half and nothing more: over a loopback
/// and a LAN every fragment is due again at the next slot, before the receipt that
/// covers it has been sent, and the message takes twice the datagrams and twice as long.
#[test]
fn a_delay_of_the_round_trip_alone_sends_every_fragment_twice_on_a_fast_link() {
    let text = Text { counts_the_interval: false, ..Text::AS_WRITTEN };
    for link in [LOOPBACK, LAN] {
        let outcome = run(text, 256, link, 77).expect("whole, in the end");
        assert!(outcome.sent >= 256 * 3 / 2, "{link:?}: {outcome:?}");
        let written = run(Text::AS_WRITTEN, 256, link, 77).expect("whole");
        assert!(outcome.took > written.took * 3 / 2, "{outcome:?} against {written:?}");
    }
}

/// Review A5. The sender's round trip is its own: it starts at
/// `INITIAL_ROUND_TRIP_MILLIS`, and ends between the link's round trip and that with the
/// peer's receipt interval and one pump of each end, whatever the link.
#[test]
fn the_senders_estimate_settles_on_its_own_measure() {
    let interval = RECEIPT_INTERVAL_MILLIS * MICROS;
    for link in LINKS {
        let outcome = run(Text::AS_WRITTEN, 512, link, 5).expect("whole");
        let most = link.round_trip + 2 * link.jitter + interval + 2 * STEP;
        let range = link.round_trip..=most;
        assert!(range.contains(&outcome.estimate), "{link:?}: {outcome:?}");
    }
}

/// Under loss the message is still whole, at a few resends over the loss, and the
/// receiver never stands still for `PARTIAL_MESSAGE_SECONDS`: the limit is on standing
/// still and the largest message, which takes seventeen seconds, is not ended by it.
#[test]
fn the_largest_message_arrives_under_loss_without_standing_still() {
    let largest = MAX_FRAGMENTS_PER_MESSAGE;
    for seed in 0..6 {
        let link = Link { round_trip: 80_000, jitter: 10_000, loss: 30 };
        let outcome = run(Text::AS_WRITTEN, largest, link, seed).expect("whole");
        let resends = outcome.sent - largest as u64;
        assert!(resends <= largest as u64 / 8, "seed {seed}: {outcome:?}");
        assert!(outcome.took > 17_000_000, "seventeen seconds at sixty a second: {outcome:?}");
        assert!(outcome.took < 22_000_000, "seed {seed}: {outcome:?}");
        assert!(outcome.stalled < 2_000_000, "seed {seed}: {outcome:?}");
        assert!(outcome.stalled < PARTIAL_MESSAGE_SECONDS * 1_000_000);
    }
}

// ---- A round trip the clock must learn (the second review's N2) ----

/// A link that is `first` until `at`, in microseconds, and `then` from there.
fn stepped(first: Link, at: u64, then: Link) -> impl Fn(u64) -> Link {
    move |now| if now < at { first } else { then }
}

const HOME: Link = Link { round_trip: 50_000, jitter: 10_000, loss: 10 };
const HOME_FULL: Link = Link { round_trip: 250_000, ..HOME };

/// How many fragment datagrams a run sent for each fragment of its message, in
/// hundredths.
fn sent_per_fragment(outcome: &Outcome, fragments: usize) -> u64 {
    outcome.sent * 100 / fragments as u64
}

/// A round trip of 450 ms from the start, longer than the first delay of a round trip
/// and a half of `INITIAL_ROUND_TRIP_MILLIS` and an interval: the first fragments go
/// twice, their receipts are measured from their first sends, and the clock has learnt
/// the link within a second. Measured by the fragments sent once alone, none is ever
/// measured, the estimate stands at its first value, and the whole message goes twice.
#[test]
fn a_round_trip_longer_than_the_first_delay_is_learnt() {
    let largest = MAX_FRAGMENTS_PER_MESSAGE;
    let slow = Link { round_trip: 450_000, jitter: 0, loss: 0 };
    let outcome = run(Text::AS_WRITTEN, largest, slow, 77).expect("whole");
    assert!(sent_per_fragment(&outcome, largest) <= 110, "{outcome:?}");
    assert!(outcome.estimate >= slow.round_trip, "{outcome:?}");
    assert!(outcome.took < 19_000_000, "{outcome:?}");

    let deaf = run(Text::SENT_ONCE_ALONE, largest, slow, 77).expect("whole, in the end");
    println!("from the first send {outcome:?}, by the fragments sent once {deaf:?}");
    assert!(sent_per_fragment(&deaf, largest) >= 190, "{deaf:?}");
    assert_eq!(deaf.estimate, INITIAL_ROUND_TRIP_MILLIS * MICROS, "nothing was measured");
    assert!(deaf.took > 30_000_000, "{deaf:?}");
}

/// A link that slows from 50 ms to 250 ms three seconds into a message, as a home uplink
/// does when its buffer fills: the clock follows it. Measured by the fragments sent once
/// alone, the estimate is stuck near what the fast link taught it, and from the step on
/// every fragment is sent again before its receipt, into the link that just slowed.
#[test]
fn a_link_that_slows_down_is_followed() {
    let largest = MAX_FRAGMENTS_PER_MESSAGE;
    for seed in 0..6 {
        let link = stepped(HOME, 3_000_000, HOME_FULL);
        let outcome = run_on(Text::AS_WRITTEN, largest, &link, seed).expect("whole");
        assert!(sent_per_fragment(&outcome, largest) <= 110, "seed {seed}: {outcome:?}");
        assert!(outcome.estimate >= HOME_FULL.round_trip, "seed {seed}: {outcome:?}");

        let deaf = run_on(Text::SENT_ONCE_ALONE, largest, &link, seed).expect("whole");
        println!("seed {seed}: from the first send {outcome:?}, sent once {deaf:?}");
        assert!(sent_per_fragment(&deaf, largest) >= 150, "seed {seed}: {deaf:?}");
        assert!(deaf.estimate < HOME_FULL.round_trip / 2, "seed {seed}: {deaf:?}");
    }
}

/// The same link when it speeds up again ten seconds later: the estimate comes back down
/// to the fast link's, so a fragment lost after it does not wait the slow link's delay.
/// Measured by the fragments sent once alone, the ten slow seconds were sent twice.
#[test]
fn a_link_that_slows_down_and_recovers_is_followed_both_ways() {
    let largest = MAX_FRAGMENTS_PER_MESSAGE;
    let interval = RECEIPT_INTERVAL_MILLIS * MICROS;
    for seed in 0..6 {
        let slow = stepped(HOME, 3_000_000, HOME_FULL);
        let link = move |now| if now < 13_000_000 { slow(now) } else { HOME };
        let outcome = run_on(Text::AS_WRITTEN, largest, &link, seed).expect("whole");
        assert!(sent_per_fragment(&outcome, largest) <= 110, "seed {seed}: {outcome:?}");
        // Back where a run over the fast link alone ends, with the resends' long measures.
        let most = 2 * (HOME.round_trip + 2 * HOME.jitter + interval + 2 * STEP);
        assert!(outcome.estimate <= most, "seed {seed}: {outcome:?}");

        let deaf = run_on(Text::SENT_ONCE_ALONE, largest, &link, seed).expect("whole");
        println!("seed {seed}: from the first send {outcome:?}, sent once {deaf:?}");
        assert!(sent_per_fragment(&deaf, largest) >= 120, "seed {seed}: {deaf:?}");
    }
}

/// What the measure from the first send costs, and what bounds it. At half the datagrams
/// lost, most fragments are covered by a later send, so most measures hold a resend
/// delay: the estimate reads far above the link's 80 ms, never above the cap, and the
/// message is still whole, in half a minute, with its receiver never standing still for
/// `PARTIAL_MESSAGE_SECONDS`. With no cap each long measure lengthens the next delay,
/// the estimate passes the cap, and no run is whole in two minutes.
#[test]
fn under_heavy_loss_the_estimate_reads_long_and_the_cap_bounds_it() {
    let cap = MAX_ROUND_TRIP_MILLIS * MICROS;
    let link = Link { round_trip: 80_000, jitter: 10_000, loss: 500 };
    let uncapped = Text { caps_the_estimate: false, ..Text::AS_WRITTEN };
    let mut past = 0;
    for seed in 0..6 {
        let outcome = run(Text::AS_WRITTEN, 512, link, seed).expect("whole");
        assert!(outcome.estimate > link.round_trip, "seed {seed}: {outcome:?}");
        assert!(outcome.estimate <= cap, "seed {seed}: {outcome:?}");
        assert!(outcome.took < 40_000_000, "seed {seed}: {outcome:?}");
        assert!(outcome.stalled < PARTIAL_MESSAGE_SECONDS * 1_000_000, "seed {seed}: {outcome:?}");
        println!("seed {seed}: capped {outcome:?}");
        if let Some(outcome) = run(uncapped, 512, link, seed) {
            println!("seed {seed}: no cap {outcome:?}");
            past += u32::from(outcome.estimate > cap);
        } else {
            println!("seed {seed}: no cap, not whole in two minutes");
            past += 1;
        }
    }
    assert_eq!(past, 6, "a run kept its estimate under the cap without it");
}

/// Review A13. A receipt states the message `next` names when the receiver holds part of
/// it. Read as leaving it out, the one message in flight is never covered, every
/// fragment comes due again, a resend goes before a fragment never sent, and a message
/// longer than the delay's worth of slots is never whole.
#[test]
fn a_receipt_that_leaves_out_the_next_message_never_finishes_a_long_one() {
    let text = Text { states_next: false, ..Text::AS_WRITTEN };
    for link in [LAN, FAR] {
        assert!(run(text, 47, link, 5).is_none(), "{link:?}");
        assert!(run(Text::AS_WRITTEN, 47, link, 5).is_some(), "{link:?}");
    }
}

// ---- The receipt's bytes ----

/// The receipt datagram as the text states it: the kind; `next`; the count; then for each
/// message held in part, ascending from `next`, its sequence, its fragment count and one
/// bit a fragment in as few bytes as hold them.
fn receipt(next: u16, entries: &[(u16, &[bool])]) -> Vec<u8> {
    let mut out = vec![DATAGRAM_RECEIPT];
    out.extend_from_slice(&next.to_le_bytes());
    out.push(u8::try_from(entries.len()).expect("at most the window"));
    for &(message, held) in entries {
        out.extend_from_slice(&message.to_le_bytes());
        out.extend_from_slice(&u16::try_from(held.len()).expect("at most the cap").to_le_bytes());
        let mut bits = vec![0_u8; held.len().div_ceil(8)];
        for (index, _) in held.iter().enumerate().filter(|&(_, &held)| held) {
            bits[index / 8] |= 1 << (index % 8);
        }
        out.extend_from_slice(&bits);
    }
    out
}

/// The text's own example, byte for byte.
#[test]
fn the_receipts_example_is_fourteen_bytes() {
    let bytes = receipt(7, &[(7, &[true, true, false, true, false]), (9, &[true])]);
    let stated = [0x07, 0x00, 0x02, 0x07, 0x00, 0x05, 0x00, 0x0b, 0x09, 0x00, 0x01, 0x00, 0x01];
    assert_eq!((bytes[0], &bytes[1..]), (DATAGRAM_RECEIPT, &stated[..]));
    assert_eq!(bytes.len(), 14);
}

/// Reviews A8 and A9. A receipt states every message in flight in one datagram: whatever
/// a receiver may hold part of, counted as a sender counts it (every fragment of each
/// such message, at `FRAGMENT_PAYLOAD_BYTES` a fragment, to `MAX_REASSEMBLY_BYTES`), its
/// receipt is at most `RECEIPT_BYTES_MAX`.
#[test]
fn a_receipt_of_everything_a_receiver_may_hold_fits_its_cap() {
    let fragments = MAX_REASSEMBLY_BYTES / FRAGMENT_PAYLOAD_BYTES;
    let window = MAX_MESSAGES_IN_FLIGHT;
    let length = |counts: &[usize]| {
        assert!(counts.iter().sum::<usize>() <= fragments && counts.len() <= window);
        assert!(counts.iter().all(|count| (1..=MAX_FRAGMENTS_PER_MESSAGE).contains(count)));
        let held: Vec<Vec<bool>> = counts.iter().map(|&count| vec![true; count]).collect();
        let entries: Vec<(u16, &[bool])> =
            held.iter().zip(0_u16..).map(|(held, message)| (message, held.as_slice())).collect();
        receipt(0, &entries).len()
    };

    // The longest: every message of the window one fragment past a whole byte of bits.
    let bytes = (fragments - window) / 8;
    let worst: Vec<usize> =
        (0..window).map(|at| 1 + 8 * (bytes / window + usize::from(at < bytes % window))).collect();
    let longest = length(&worst);
    assert!(longest <= RECEIPT_BYTES_MAX, "{longest} against {RECEIPT_BYTES_MAX}");
    // The cap is near what can be reached: it has no slack to spend elsewhere.
    assert!(longest + 8 >= RECEIPT_BYTES_MAX, "{longest} against {RECEIPT_BYTES_MAX}");

    // Any other share of the fragments among the window's messages is no longer.
    let mut rng = Rng::new(3);
    for _ in 0..400 {
        let mut counts = Vec::new();
        let mut left = fragments;
        while counts.len() < window && left > 0 {
            let most = left.min(MAX_FRAGMENTS_PER_MESSAGE) as u64;
            let count = 1 + usize::try_from(rng.below(most)).expect("small");
            counts.push(count);
            left -= count;
        }
        assert!(length(&counts) <= longest, "{counts:?}");
    }
}
