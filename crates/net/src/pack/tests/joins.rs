//! The join budget: who is given a place and when, how long it is held, and how often a
//! client may ask.

use std::time::Duration;

use lactose_net_host::message::EndReason;
use lactose_net_host::transport::ConnectionId;
use lactose_net_host::wire::UNREPORTED_STALL_SECONDS;

use super::hand::*;
use crate::pack::{JoinBudget, PackerOutput, RESYNC_SPACING_TICKS};

const STALL_TICKS: u32 = UNREPORTED_STALL_SECONDS as u32 * 60;

/// A server of one region and `n` players' entities in it, with `places` in its budget.
fn session(n: u64, places: usize) -> Hand {
    let mut hand = Hand::new(&[R1]);
    hand.packer.shared.config.join.clients = places;
    for own in 1..=n {
        hand.spawn(key(own), R1, &[count(own)]);
    }
    hand.step();
    hand
}

/// The connections the full frames were asked for, in order, with the tick.
fn asked(hand: &Hand) -> Vec<(u32, u32)> {
    let full = hand.requests.iter().filter(|(_, request)| request.full);
    full.map(|(tick, request)| (*tick, request.connection.0)).collect()
}

fn asked_of(hand: &Hand, connection: ConnectionId) -> Vec<u32> {
    let of = asked(hand).into_iter().filter(|&(_, of)| of == connection.0);
    of.map(|(tick, _)| tick).collect()
}

#[test]
fn places_are_given_in_the_order_of_asking() {
    let mut hand = session(6, 2);
    for n in [5, 3, 6, 1, 4, 2] {
        hand.admit(n, key(n));
    }
    let ids = |ids: Vec<ConnectionId>| ids.into_iter().map(|id| id.0).collect::<Vec<_>>();
    assert_eq!(ids(hand.packer.waiting()), [5, 3, 6, 1, 4, 2]);
    hand.gather();
    hand.pack_at(hand.now());
    assert_eq!(ids(hand.packer.joining()), [5, 3]);
    assert_eq!(ids(hand.packer.waiting()), [6, 1, 4, 2]);
    hand.steps(20);
    let order: Vec<u32> = asked(&hand).into_iter().map(|(_, connection)| connection).collect();
    assert_eq!(order, [5, 3, 6, 1, 4, 2]);
    assert!(hand.packer.joining().is_empty() && hand.packer.waiting().is_empty());

    // One input makes all of them ask: ascending by connection. Two that asked before it
    // stand before the rest.
    hand.requests.clear();
    hand.ask(ConnectionId(4));
    hand.ask(ConnectionId(2));
    hand.regather();
    hand.steps(20);
    let order: Vec<u32> = asked(&hand).into_iter().map(|(_, connection)| connection).collect();
    assert_eq!(order, [4, 2, 1, 3, 5, 6]);
}

#[test]
fn four_clients_delivered_and_not_yet_acknowledged_hold_no_place() {
    let mut hand = session(5, 4);
    for n in 1..=4 {
        let connection = hand.admit(n, key(n));
        hand.peer(connection).loads = false;
    }
    hand.steps(3);
    for n in 1..=4 {
        assert_eq!(hand.peer(ConnectionId(n)).frames().len(), 1);
        let region = hand.interest(ConnectionId(n)).regions.get(R1).expect("cut");
        assert!(region.open && !region.ready, "named by the frame, not acknowledged");
    }
    assert!(hand.packer.joining().is_empty());
    let fifth = hand.admit(5, key(5));
    hand.step();
    assert_eq!(asked_of(&hand, fifth), [hand.tick]);
    assert!(!hand.told.iter().any(|told| matches!(told, PackerOutput::Ready { .. })));
}

#[test]
fn four_connections_that_report_nothing_give_their_places_back_within_the_limit() {
    let mut hand = session(5, 4);
    for n in 1..=4 {
        let connection = hand.admit(n, key(n));
        hand.peer(connection).silent = true;
    }
    let honest = hand.admit(5, key(5));
    hand.step();
    let from = hand.tick;
    assert_eq!(hand.packer.joining().len(), 4);
    assert_eq!(hand.packer.waiting(), [honest]);
    let took = hand.until(STALL_TICKS + 60, |hand| hand.packer.waiting().is_empty());
    assert!(hand.tick - from <= STALL_TICKS + 1, "{took} ticks");
    for n in 1..=4 {
        assert_eq!(hand.peer(ConnectionId(n)).ended, Some(EndReason::Protocol));
        assert!(hand.packer.interest(ConnectionId(n)).is_none());
    }
    assert_eq!(hand.counters().stalled, 4);
    hand.steps(3);
    assert_eq!(hand.peer(honest).frames().len(), 1);
}

/// The other side of the same limit: what stands still is the server.
#[test]
fn a_place_whose_frame_the_server_does_not_make_ends_its_connection() {
    // No answer to the cut; then an answer and no document.
    for answers in [false, true] {
        let mut hand = session(1, 4);
        (hand.answers, hand.documents) = (answers, false);
        let connection = hand.admit(1, key(1));
        hand.step();
        assert_eq!(hand.packer.joining(), [connection]);
        hand.steps(STALL_TICKS - 1);
        assert_eq!(hand.peer(connection).ended, None);
        hand.steps(1);
        assert_eq!(hand.peer(connection).ended, Some(EndReason::JoinEnded));
        assert!(hand.packer.joining().is_empty());
        assert_eq!(hand.counters().stalled, 1);
    }
}

/// A client that reports one fragment every nineteen seconds is never without progress for
/// twenty, and asks again every five.
#[test]
fn a_client_that_dribbles_loses_each_place_at_its_limit_and_keeps_its_connection() {
    const FRAGMENTS: u32 = 5;
    let mut hand = session(2, 1);
    // A frame of five fragments.
    hand.tables.insert(R1, 300);
    let slow = hand.admit(1, key(1));
    hand.peer(slow).dribble = Some(Duration::from_secs(19));
    let honest = hand.admit(2, key(2));
    let mut waited = 0;
    let mut longest = 0;
    for n in 0..60 * 130 {
        if n % 300 == 299 {
            hand.ask(slow);
        }
        hand.step();
        waited = if hand.packer.waiting().contains(&honest) { waited + 1 } else { 0 };
        longest = longest.max(waited);
    }
    let fragments = hand.peer(slow).fragments.iter().map(|&(.., count)| u32::from(count)).max();
    assert_eq!(fragments, Some(FRAGMENTS));
    // Twenty seconds, and three times what five fragments take at sixty a second, from the
    // frame's queueing: the tick after the first `pack` that finds it queued.
    let limit = STALL_TICKS + 3 * FRAGMENTS;
    // Its next request waits at every limit, so the `pack` that takes a place from it gives
    // the place to the one that has waited longest: the honest one, and then itself again.
    let asked: Vec<u32> = asked(&hand).into_iter().map(|(tick, _)| tick).collect();
    assert_eq!(asked[1] - asked[0], limit, "{asked:?}");
    let held: Vec<u32> = asked[2..].windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(held.len() >= 4 && held.iter().all(|&held| held == limit), "{held:?}, not {limit}");
    assert_eq!(hand.counters().places_outlasted, held.len() as u64 + 1);
    assert_eq!((hand.counters().stalled, hand.peer(slow).ended), (0, None));
    // The one that waits behind it is served at the first limit.
    assert!(longest <= limit + 1, "{longest} ticks");
    assert_eq!(hand.peer(honest).frames().len(), 1);
    let (cut, delivered) = (asked_of(&hand, slow).len(), hand.peer(slow).frames().len());
    assert!(delivered >= 1 && cut > delivered, "{cut} cut, {delivered} delivered");
    // The rest of its frames leaves at its send rate, whole, once it reports as others do.
    hand.peer(slow).dribble = None;
    hand.steps(60 * 20);
    let cut = asked_of(&hand, slow).len();
    assert_eq!(hand.peer(slow).frames().len(), cut);
}

#[test]
fn the_first_request_after_a_join_is_cut_at_once() {
    let mut hand = session(1, 4);
    let connection = hand.admit(1, key(1));
    hand.steps(3);
    let join = asked_of(&hand, connection);
    assert_eq!(join.len(), 1);
    hand.ask(connection);
    hand.step();
    assert_eq!(asked_of(&hand, connection), [join[0], hand.tick]);
}

#[test]
fn a_second_request_inside_the_spacing_is_deferred_and_not_dropped() {
    let mut hand = session(2, 4);
    let connection = hand.admit(1, key(1));
    let other = hand.admit(2, key(2));
    hand.steps(3);
    hand.requests.clear();
    hand.ask(connection);
    hand.step();
    let first = hand.tick;
    hand.steps(5);
    assert_eq!(hand.peer(connection).frames().len(), 2);
    hand.ask(connection);
    // More of them change nothing.
    hand.steps(1);
    hand.ask(connection);
    assert_eq!(hand.packer.waiting(), [connection]);
    // It does not ask yet: one that does stands before it.
    hand.ask(other);
    assert_eq!(hand.packer.waiting(), [other, connection]);
    let states = hand.peer(connection).states.len();
    hand.steps(RESYNC_SPACING_TICKS - 7);
    assert_eq!(asked_of(&hand, connection), [first], "a tick short of the spacing");
    // And it is sent its state datagrams for as long as it waits.
    assert_eq!(hand.peer(connection).states.len() - states, RESYNC_SPACING_TICKS as usize - 7);
    hand.step();
    assert_eq!(asked_of(&hand, connection), [first, first + RESYNC_SPACING_TICKS]);
    assert_eq!(asked_of(&hand, other).len(), 1);
    hand.steps(3);
    assert_eq!(hand.peer(connection).frames().len(), 3);
}

#[test]
fn a_connection_is_sent_its_state_while_its_request_waits_for_a_place() {
    let mut hand = session(2, 1);
    let connection = hand.admit(1, key(1));
    hand.steps(3);
    let silent = hand.admit(2, key(2));
    hand.peer(silent).silent = true;
    hand.step();
    assert_eq!(hand.packer.joining(), [silent]);
    hand.ask(connection);
    let (from, epoch) = (hand.peer(connection).states.len(), hand.interest(connection).epoch);
    hand.steps(200);
    assert_eq!(hand.packer.waiting(), [connection]);
    let states = &hand.peer(connection).states[from..];
    assert_eq!(states.len(), 200);
    assert!(states.iter().all(|state| state.epoch == epoch));
}

/// The present frame's request and its answer are two calls of the packer, and a client that
/// has staged a datagram of a tick refuses a full frame of that tick.
#[test]
fn no_state_datagram_of_a_full_frames_tick_leaves_before_it_or_after() {
    let mut hand = session(1, 4);
    let connection = hand.admit(1, key(1));
    hand.steps(3);
    hand.answers = false;
    hand.ask(connection);
    hand.steps(4);
    let (_, request) = hand.requests.last().expect("asked").clone();
    assert!(request.full);
    hand.answer(&request);
    let cut = hand.tick;
    hand.pack_at(hand.now());
    hand.answers = true;
    hand.steps(3);
    let states: Vec<u32> =
        hand.peer(connection).states.iter().map(|state| state.header.tick.0).collect();
    assert!(!states.contains(&cut), "{states:?} and a frame of {cut}");
    assert!(states.contains(&(cut + 1)));
    let frames = hand.peer(connection).frames();
    assert_eq!(frames.last().map(|(_, frame)| frame.tick.0), Some(cut));
}

/// A server's frame that runs no step packs twice at one tick, and the request arrives
/// between the two. A gather's frame has answered the client on the way, so it awaits none.
#[test]
fn a_frame_asked_for_after_a_ticks_datagram_left_is_of_a_later_tick() {
    let mut hand = session(2, 1);
    let connection = hand.admit(1, key(1));
    hand.regather();
    hand.steps(4);
    hand.requests.clear();
    hand.gather();
    hand.pack_at(hand.now());
    let state = |hand: &mut Hand| hand.peer(connection).states.last().expect("sent").header.tick.0;
    assert_eq!(state(&mut hand), hand.tick);
    let frames = hand.peer(connection).frames().len();
    hand.ask(connection);
    let again = hand.now() + Duration::from_millis(2);
    hand.pack_at(again);
    assert!(asked(&hand).is_empty());
    assert_eq!(hand.packer.due(), None, "nothing until the next frame");
    assert_eq!(hand.packer.waiting(), [connection]);
    // One that asks later and was sent nothing of the tick goes by it.
    let other = hand.admit(2, key(2));
    assert_eq!(hand.packer.due(), Some(again));
    hand.documents = false;
    hand.pack_at(again);
    assert_eq!((hand.packer.joining(), hand.packer.waiting()), (vec![other], vec![connection]));
    let (tick, request) = hand.requests[0].clone();
    hand.documents = true;
    hand.hand_over(request.id, R1, tick);
    hand.steps(6);
    let last = hand.peer(connection).frames().last().expect("asked for").1.tick.0;
    assert_eq!(hand.peer(connection).frames().len(), frames + 1);
    assert!(last > tick, "a frame of {last} behind a datagram of {tick}");
    assert_eq!(asked_of(&hand, connection), [last]);
}

#[test]
fn a_gathers_frame_answers_a_request_that_waits_at_once_and_uncounted() {
    let mut hand = session(1, 4);
    let connection = hand.admit(1, key(1));
    hand.steps(3);
    hand.requests.clear();
    hand.ask(connection);
    hand.step();
    let first = hand.tick;
    hand.steps(99);
    hand.ask(connection);
    hand.steps(50);
    assert_eq!(hand.packer.waiting(), [connection]);
    hand.regather();
    hand.step();
    let gathers = hand.tick;
    assert_eq!(asked_of(&hand, connection), [first, gathers], "at once");
    hand.steps(3);
    assert!(hand.packer.waiting().is_empty(), "it answered the request");
    // The next is spaced from the first the client asked for, which this one is not.
    hand.steps(first + RESYNC_SPACING_TICKS - hand.tick);
    assert_eq!(asked_of(&hand, connection).len(), 2);
    hand.ask(connection);
    hand.step();
    assert_eq!(asked_of(&hand, connection), [first, gathers, hand.tick]);
}

#[test]
fn due_is_the_next_instant_a_pack_has_something() {
    let mut hand = session(2, 1);
    let due = |hand: &Hand| hand.packer.due();
    let now = hand.now();
    hand.pack_at(now);
    assert_eq!(due(&hand), None, "nobody is admitted");
    // A free place and one that asks for it.
    let first = hand.admit(1, key(1));
    assert_eq!(due(&hand), Some(now));
    hand.documents = false;
    hand.gather();
    hand.pack_at(hand.now());
    // The frame lacks its document: the place's own limit.
    let stall = Duration::from_secs(UNREPORTED_STALL_SECONDS);
    assert_eq!(due(&hand), Some(hand.now() + stall));
    // No place is free for the second.
    hand.admit(2, key(2));
    assert_eq!(due(&hand), Some(hand.now() + stall));
    // A refusal makes the cut void, and the next `pack` says what of it.
    let (_, request) = hand.requests[0].clone();
    hand.refused.insert(R1);
    hand.hand_over(request.id, R1, hand.tick);
    assert_eq!(due(&hand), Some(hand.now()));
    (hand.documents, hand.answers) = (true, true);
    hand.refused.clear();
    hand.steps(90);
    assert!(hand.packer.waiting().is_empty() && hand.packer.joining().is_empty());
    // Both are idle: a frame, and the send interval after it.
    assert_eq!(due(&hand), None);
    hand.gather();
    let sent = hand.peer(first).states.len();
    let next = due(&hand).expect("a frame to send of");
    assert!(next <= hand.now(), "the interval has passed");
    hand.pack_at(next.max(hand.now()));
    assert_eq!(hand.peer(first).states.len(), sent + 1);
    assert_eq!(due(&hand), None, "until the next frame");
}

/// The rates: a frame in its place at the join's, one that outlasted it at the connection's.
#[test]
fn a_frame_leaves_at_the_joins_rate_while_it_has_its_place() {
    let mut hand = session(1, 4);
    hand.packer.shared.config.budget.packets_per_second = 20;
    hand.packer.shared.config.join = JoinBudget { packets_per_second: 60, clients: 1 };
    hand.tables.insert(R1, 370 * 12);
    let connection = hand.admit(1, key(1));
    hand.steps(200);
    let fragments = &hand.peer(connection).fragments;
    let count = usize::from(fragments.iter().map(|&(.., count)| count).max().expect("a frame"));
    assert!(count > 50, "{count}");
    let first = fragments.iter().position(|&(.., count)| count > 1).expect("a frame");
    let took = fragments[first + count - 1].0 - fragments[first].0;
    let sixtieth = Duration::from_secs(1) / 60;
    let least = sixtieth * (count as u32 - 1);
    assert!((least..least + 2 * sixtieth).contains(&took), "{took:?} for {count}");
}
