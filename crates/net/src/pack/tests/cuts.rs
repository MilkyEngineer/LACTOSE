//! Cuts and their documents: what a late one is worth, and what waits behind one.

use lactose_asset_api::{AssetFailure, AssetId, VersionTable};
use lactose_core::{ErrorKind, Tick};
use lactose_ecs::{RegionId, RegionMode};
use lactose_net_api::RegionChange;
use lactose_net_host::message::ClientReady;
use lactose_net_host::transport::ConnectionId;
use lactose_sim::{AssetFailureEvent, TimeScale};

use super::hand::*;
use crate::pack::{CUT_RETRY_TICKS, CutRequest, PackerInput, PackerOutput};
use crate::wire::ServerMessage;

const OWN: u64 = 1;

/// One player joined in `R1`, and `R2` not yet of its relevance.
fn joined() -> (Hand, ConnectionId) {
    let mut hand = Hand::new(&[R1]);
    hand.spawn(key(OWN), R1, &[count(1)]);
    hand.spawn(key(2), R2, &[count(2)]);
    hand.step();
    let connection = hand.admit(1, key(OWN));
    hand.steps(4);
    hand.requests.clear();
    (hand, connection)
}

/// `R2` asked for and cut, its document not handed over.
fn entering() -> (Hand, ConnectionId, CutRequest, u32) {
    let (mut hand, connection) = joined();
    hand.documents = false;
    hand.packer.shared.config.atlas = row(&[R1, R2]);
    hand.step();
    let (tick, request) = hand.requests.pop().expect("asked for");
    assert_eq!((request.full, &request.regions[..]), (false, &[R2][..]));
    (hand, connection, request, tick)
}

fn region(hand: &mut Hand, stamp: u32, change: RegionChange) {
    hand.packer.handle(PackerInput::Region { stamp: Tick(stamp), region: R2, change });
}

fn small(seed: u64) -> VersionTable {
    table(seed, 2)
}

fn failure(tick: u32) -> AssetFailureEvent {
    let id = AssetId::from_bits(u64::from(tick));
    let failure = AssetFailure { id, version: None, kind: ErrorKind::NotFound };
    AssetFailureEvent { tick: Tick(tick), failure }
}

#[test]
fn what_is_stamped_after_a_cut_waits_behind_the_document_the_last_of_each_alone() {
    let (mut hand, connection, request, cut) = entering();
    // At the cut: the document has it.
    region(&mut hand, cut, RegionChange::Mode(RegionMode::Frozen));
    hand.steps(2);
    region(&mut hand, cut + 1, RegionChange::Mode(RegionMode::Frozen));
    region(&mut hand, cut + 1, RegionChange::Assets(small(1)));
    region(&mut hand, cut + 2, RegionChange::Mode(RegionMode::Simulated));
    region(&mut hand, cut + 2, RegionChange::Assets(small(2)));
    hand.steps(3);
    assert!(hand.peer(connection).changes(R2).is_empty(), "nothing before the document");
    hand.hand_over(request.id, R2, cut);
    hand.steps(3);
    let changes = hand.peer(connection).changes(R2);
    assert_eq!(changes.len(), 3, "{changes:?}");
    assert!(matches!(changes[0], RegionChange::Relevant(of) if of.stamp == Tick(cut)));
    let after: Vec<&RegionChange> = changes[1..].to_vec();
    assert!(after.contains(&&RegionChange::Mode(RegionMode::Simulated)));
    assert!(after.contains(&&RegionChange::Assets(small(2))));
    // One of a region that is open goes at once.
    let tick = hand.tick;
    region(&mut hand, tick, RegionChange::Mode(RegionMode::Frozen));
    hand.step();
    let changes = hand.peer(connection).changes(R2);
    assert_eq!(changes.last(), Some(&&RegionChange::Mode(RegionMode::Frozen)));
}

#[test]
fn a_change_at_or_before_a_cut_is_in_the_document_and_is_not_sent() {
    let (mut hand, connection, request, cut) = entering();
    region(&mut hand, cut - 1, RegionChange::Assets(small(1)));
    region(&mut hand, cut, RegionChange::Mode(RegionMode::Frozen));
    hand.hand_over(request.id, R2, cut);
    region(&mut hand, cut, RegionChange::Assets(small(1)));
    hand.steps(3);
    let changes = hand.peer(connection).changes(R2);
    assert!(matches!(changes[..], [RegionChange::Relevant(_)]), "{changes:?}");
}

#[test]
fn a_document_of_a_region_that_left_or_was_cut_again_is_dropped_and_counted() {
    // It left.
    let (mut hand, connection, request, cut) = entering();
    hand.packer.shared.config.atlas = row(&[R1]);
    hand.steps(2);
    let changes = hand.peer(connection).changes(R2);
    assert_eq!(changes, [&RegionChange::Irrelevant], "at once, before any document");
    hand.hand_over(request.id, R2, cut);
    hand.steps(2);
    assert_eq!(hand.counters().stale_documents, 1);
    // It came back, was cut again, and the first document comes once more.
    hand.packer.shared.config.atlas = row(&[R1, R2]);
    hand.step();
    let (again, second) = hand.requests.pop().expect("asked for");
    hand.hand_over(request.id, R2, cut);
    hand.refused.insert(R2);
    hand.hand_over(request.id, R2, cut);
    hand.refused.clear();
    assert_eq!(hand.counters().stale_documents, 3, "a refusal is held to the same rule");
    // Its own request's, of another stamp than the cut's.
    hand.hand_over(second.id, R2, cut);
    assert_eq!(hand.counters().stale_documents, 4);
    hand.hand_over(second.id, R2, again);
    hand.steps(3);
    let relevant: Vec<Tick> = hand
        .peer(connection)
        .changes(R2)
        .iter()
        .filter_map(
            |change| {
                if let RegionChange::Relevant(of) = change { Some(of.stamp) } else { None }
            },
        )
        .collect();
    assert_eq!(relevant, [Tick(again)]);
    assert!(hand.interest(connection).regions.is_ready(R2));
    // Handed over twice.
    hand.hand_over(second.id, R2, again);
    assert_eq!(hand.counters().stale_documents, 5);

    // A full frame has been cut since.
    let (mut hand, connection, request, cut) = entering();
    hand.documents = true;
    hand.ask(connection);
    hand.step();
    hand.hand_over(request.id, R2, cut);
    hand.steps(3);
    assert_eq!(hand.counters().stale_documents, 1);
    assert_eq!(hand.peer(connection).frames().len(), 2);
    let changes = hand.peer(connection).changes(R2);
    assert!(changes.is_empty(), "the frame has the region: {changes:?}");
}

#[test]
fn an_answer_for_another_tick_is_void_and_the_request_is_made_again() {
    let (mut hand, connection) = joined();
    hand.answers = false;
    hand.packer.shared.config.atlas = row(&[R1, R2]);
    hand.step();
    let (tick, first) = hand.requests.pop().expect("asked for");
    let void = |request: &CutRequest| PackerInput::Cut {
        request: request.id,
        tick: Tick(tick - 1),
        unavailable: Vec::new(),
    };
    hand.packer.handle(void(&first));
    assert_eq!(hand.counters().void_cuts, 1);
    assert!(hand.interest(connection).regions.get(R2).is_none());
    hand.step();
    let (_, second) = hand.requests.pop().expect("again");
    assert_eq!(second.regions, [R2]);
    assert_ne!(second.id, first.id);
    hand.answer(&second);
    hand.answers = true;
    hand.steps(3);
    assert!(hand.interest(connection).regions.is_ready(R2));

    hand.answers = false;
    hand.ask(connection);
    hand.step();
    let (tick, first) = hand.requests.pop().expect("asked for");
    assert!(first.full);
    hand.packer.handle(PackerInput::Cut {
        request: first.id,
        tick: Tick(tick + 5),
        unavailable: Vec::new(),
    });
    hand.answers = true;
    hand.steps(3);
    let (_, second) = hand.requests.last().expect("again");
    assert!(second.full && second.id != first.id);
    assert_eq!((hand.counters().void_cuts, hand.peer(connection).frames().len()), (2, 2));
}

#[test]
fn what_is_queued_after_a_full_frames_cut_waits_behind_the_frame() {
    let (mut hand, connection) = joined();
    hand.packer.shared.config.atlas = row(&[R1, R2]);
    hand.steps(4);
    hand.requests.clear();
    hand.documents = false;
    hand.ask(connection);
    hand.step();
    let (cut, request) = hand.requests.pop().expect("asked for");
    let from = hand.peer(connection).messages.len();
    let scale = |thousandths| TimeScale { thousandths };
    let scaled =
        |from, thousandths| PackerInput::TimeScale { from: Tick(from), scale: scale(thousandths) };
    hand.packer.handle(scaled(cut, 500));
    hand.packer.handle(PackerInput::Failure(failure(cut)));
    region(&mut hand, cut, RegionChange::Assets(small(1)));
    hand.steps(2);
    hand.packer.handle(PackerInput::Failure(failure(cut + 1)));
    region(&mut hand, cut + 1, RegionChange::Assets(small(2)));
    hand.packer.handle(scaled(cut + 2, 250));
    hand.packer.handle(PackerInput::Failure(failure(cut + 2)));
    hand.steps(2);
    assert_eq!(hand.peer(connection).messages.len(), from, "nothing before the frame");
    hand.hand_over(request.id, R1, cut);
    hand.steps(2);
    assert_eq!(hand.peer(connection).messages.len(), from, "nor before its last document");
    hand.hand_over(request.id, R2, cut);
    hand.steps(10);
    let messages: Vec<ServerMessage> =
        hand.peer(connection).messages[from..].iter().map(|(_, message)| message.clone()).collect();
    let ServerMessage::Full(frame) = &messages[0] else { panic!("{:?}", messages[0]) };
    assert_eq!((frame.tick, frame.time_scale), (Tick(cut), scale(500)));
    let behind = [
        ServerMessage::Failure(failure(cut + 1)),
        ServerMessage::Region {
            stamp: Tick(cut + 1),
            region: R2,
            change: RegionChange::Assets(small(2)),
        },
        ServerMessage::TimeScale { from: Tick(cut + 2), scale: scale(250) },
        ServerMessage::Failure(failure(cut + 2)),
    ];
    assert_eq!(messages[1..], behind, "what is stamped after it, in the order given");
}

/// A frame that is cut again is of a later tick than the first cut, and has what was stamped
/// between the two.
#[test]
fn what_waited_behind_a_cut_and_is_in_the_next_is_not_sent() {
    let (mut hand, connection) = joined();
    hand.packer.shared.config.atlas = row(&[R1, R2]);
    hand.steps(4);
    hand.requests.clear();
    hand.documents = false;
    hand.ask(connection);
    hand.step();
    let (cut, request) = hand.requests.pop().expect("asked for");
    let from = hand.peer(connection).messages.len();
    let scale = TimeScale { thousandths: 500 };
    hand.packer.handle(PackerInput::TimeScale { from: Tick(cut + 1), scale });
    hand.packer.handle(PackerInput::Failure(failure(cut + 1)));
    hand.packer.handle(PackerInput::Failure(failure(cut + 3)));
    hand.steps(1);
    hand.packer.handle(PackerInput::Refused { request: request.id, region: R2 });
    hand.documents = true;
    hand.steps(4);
    assert_eq!(hand.requests.pop().map(|(tick, _)| tick), Some(cut + 2));
    let messages = &hand.peer(connection).messages[from..];
    let [(_, ServerMessage::Full(frame)), (_, ServerMessage::Failure(behind))] = messages else {
        panic!("{messages:?}");
    };
    assert_eq!((frame.tick, frame.time_scale), (Tick(cut + 2), scale));
    assert_eq!(*behind, failure(cut + 3));
}

/// It was told to nobody then, since nothing is queued before a first frame's cut.
#[test]
fn what_was_given_before_the_first_cut_and_holds_after_it_waits_behind_the_frame() {
    let (mut hand, _) = joined();
    hand.spawn(key(9), R1, &[count(9)]);
    let late = hand.admit(9, key(9));
    let (tick, scale) = (hand.tick, TimeScale { thousandths: 100 });
    hand.packer.handle(PackerInput::Failure(failure(tick + 1)));
    hand.packer.handle(PackerInput::TimeScale { from: Tick(tick + 5), scale });
    hand.packer.handle(PackerInput::Failure(failure(tick + 6)));
    hand.steps(5);
    let messages: Vec<&ServerMessage> =
        hand.peer(late).messages.iter().map(|(_, message)| message).collect();
    let [ServerMessage::Accepted(_), ServerMessage::Full(frame), behind @ ..] = &messages[..]
    else {
        panic!("{messages:?}");
    };
    assert_eq!((frame.tick, frame.time_scale), (Tick(tick + 1), TimeScale::REAL_TIME));
    let owed = [
        ServerMessage::TimeScale { from: Tick(tick + 5), scale },
        ServerMessage::Failure(failure(tick + 6)),
    ];
    assert!(behind.iter().copied().eq(&owed), "{behind:?}");
}

/// The stamp of a cut is a tick, which a client can guess.
#[test]
fn a_ready_that_comes_before_its_document_is_queued_is_ignored() {
    let ready = |hand: &mut Hand, connection, region, cut| {
        let ready = ClientReady { region, tick: Tick(cut) };
        hand.packer.handle(PackerInput::Ready { connection, ready });
    };
    let readied = |hand: &Hand| {
        hand.told.iter().filter(|told| matches!(told, PackerOutput::Ready { .. })).count()
    };
    let (mut hand, connection, request, cut) = entering();
    hand.told.clear();
    ready(&mut hand, connection, R2, cut);
    hand.steps(3);
    assert!(!hand.interest(connection).regions.is_open(R2));
    assert_eq!(readied(&hand), 0);
    hand.hand_over(request.id, R2, cut);
    hand.steps(3);
    assert_eq!((hand.counters().stale_documents, readied(&hand)), (0, 1));
    assert!(hand.interest(connection).regions.is_ready(R2));

    // Of a full frame's, which is open from its cut.
    hand.ask(connection);
    hand.step();
    let (cut, request) = hand.requests.pop().expect("asked for");
    hand.told.clear();
    ready(&mut hand, connection, R1, cut);
    hand.steps(3);
    assert_eq!(readied(&hand), 0);
    for region in [R1, R2] {
        hand.hand_over(request.id, region, cut);
    }
    hand.steps(3);
    assert_eq!(readied(&hand), 2);
}

#[test]
fn a_client_admitted_later_learns_the_time_scale_and_no_earlier_failure() {
    let (mut hand, _) = joined();
    let scale = TimeScale { thousandths: 100 };
    let tick = hand.tick;
    hand.packer.handle(PackerInput::TimeScale { from: Tick(tick), scale });
    hand.packer.handle(PackerInput::Failure(failure(tick)));
    hand.spawn(key(9), R1, &[count(9)]);
    hand.step();
    let late = hand.admit(9, key(9));
    hand.steps(5);
    let peer = hand.peer(late);
    assert!(matches!(peer.messages[0].1, ServerMessage::Accepted(_)));
    assert!(matches!(&peer.messages[1].1, ServerMessage::Full(frame) if frame.time_scale == scale));
    assert_eq!(peer.messages.len(), 2);
}

/// The regions of the interest follow the player's own entity, and the server is told of each
/// that comes and goes.
#[test]
fn relevance_follows_the_player() {
    let mut hand = Hand::new(&[R1, R2, R3, R4]);
    hand.packer.shared.config.policy.radius = 1;
    hand.spawn(key(OWN), R1, &[count(1)]);
    hand.step();
    let connection = hand.admit(1, key(OWN));
    let ready = |hand: &Hand| -> Vec<RegionId> {
        let regions = hand.interest(connection).regions.iter();
        regions.filter(|(_, state)| state.ready).map(|(region, _)| region).collect()
    };
    hand.steps(4);
    assert_eq!(ready(&hand), [R1, R2]);
    for (to, holds) in [(R2, vec![R1, R2, R3]), (R3, vec![R2, R3, R4]), (R4, vec![R3, R4])] {
        hand.move_to(key(OWN), to);
        hand.steps(4);
        assert_eq!(ready(&hand), holds, "the player in {to:?}");
    }
}

#[test]
fn a_ready_region_that_leaves_is_reported_unready_once() {
    let (mut hand, connection) = joined();
    hand.packer.shared.config.atlas = row(&[R1, R2]);
    hand.steps(4);
    hand.told.clear();
    hand.packer.shared.config.atlas = row(&[R1]);
    hand.steps(4);
    let left = PackerOutput::Unready { connection, player: player(1), region: R2 };
    assert_eq!(hand.told, [left]);
    // One that was not ready is not reported.
    let (mut hand, connection, ..) = entering();
    hand.told.clear();
    hand.packer.shared.config.atlas = row(&[R1]);
    hand.steps(4);
    assert!(hand.interest(connection).regions.get(R2).is_none());
    assert_eq!(hand.told, []);
}

#[test]
fn a_region_the_server_lets_go_leaves_and_is_asked_for_again_later() {
    let (mut hand, connection) = joined();
    hand.packer.shared.config.atlas = row(&[R1, R2]);
    hand.steps(4);
    assert!(hand.interest(connection).regions.is_ready(R2));
    hand.requests.clear();
    let tick = hand.tick;
    region(&mut hand, tick, RegionChange::Irrelevant);
    hand.steps(3);
    assert!(hand.interest(connection).regions.get(R2).is_none());
    assert_eq!(hand.peer(connection).changes(R2).last(), Some(&&RegionChange::Irrelevant));
    assert!(hand.requests.is_empty());
    hand.steps(CUT_RETRY_TICKS + 2);
    assert_eq!(hand.requests.len(), 1);
    assert!(hand.requests[0].0 >= tick + CUT_RETRY_TICKS);
    assert!(hand.interest(connection).regions.is_ready(R2));
}
