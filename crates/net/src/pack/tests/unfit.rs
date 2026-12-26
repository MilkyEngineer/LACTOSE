//! What does not fit, and what becomes of it.

use std::time::Duration;

use lactose_core::{StableKey, Tick};
use lactose_ecs::{RegionId, RegionMode};
use lactose_net_api::{RegionChange, TombstoneCause};
use lactose_net_host::interest::SendBudget;
use lactose_net_host::message::EndReason;
use lactose_net_host::transport::ConnectionId;
use lactose_net_host::wire::MAX_ENTITIES_PER_CLIENT;
use lactose_reflect::Reflect;

use super::hand::*;
use crate::pack::{CUT_RETRY_TICKS, MAX_FULL_FRAME_RECUTS, PackerInput};

const OWN: u64 = 1;

/// A session of `regions` with one player in the first, not yet admitted.
fn session(regions: &[RegionId]) -> Hand {
    let mut hand = Hand::new(regions);
    hand.spawn(key(OWN), regions[0], &[count(1)]);
    hand.step();
    hand
}

/// The regions of each request for a full frame.
fn cuts(hand: &Hand) -> Vec<Vec<RegionId>> {
    let full = hand.requests.iter().filter(|(_, request)| request.full);
    full.map(|(_, request)| request.regions.clone()).collect()
}

/// The tombstones a peer was sent by handle, with the key each handle had, and by key.
fn by_key(hand: &mut Hand, connection: ConnectionId, key: StableKey) -> Vec<TombstoneCause> {
    let states = &hand.peer(connection).states;
    let tombstones = states.iter().flat_map(|state| &state.key_tombstones);
    tombstones.filter(|(of, _)| *of == key).map(|(_, tombstone)| tombstone.cause).collect()
}

/// Whether any datagram from the `from`th on spawned the entity.
fn spawned(hand: &mut Hand, connection: ConnectionId, from: usize, key: StableKey) -> bool {
    let states = &hand.peer(connection).states[from..];
    states.iter().flat_map(|state| &state.spawns).any(|spawn| spawn.key() == key)
}

#[test]
fn a_full_frame_over_the_message_is_cut_again_without_its_farthest_region() {
    let mut hand = session(&[R1, R2, R3, R4]);
    // Any three together are too much, two are not.
    for region in [R1, R2, R3, R4] {
        hand.tables.insert(region, 30_000);
    }
    let connection = hand.admit(1, key(OWN));
    hand.steps(2600);
    assert_eq!(cuts(&hand), [vec![R1, R2, R3, R4], vec![R1, R2, R3], vec![R1, R2]]);
    let frames = hand.peer(connection).frames();
    assert_eq!(frames.len(), 1);
    let regions: Vec<RegionId> = frames[0].1.regions.iter().map(|region| region.region).collect();
    assert_eq!(regions, [R1, R2]);
    assert_eq!(hand.counters().too_large, 2);
    // Each of the others enters as any region does, no sooner than it may be asked for.
    let entered = |hand: &Hand, region| {
        let mut asked = hand.requests.iter().filter(|(_, request)| !request.full);
        asked.find(|(_, request)| request.regions.contains(&region)).map(|&(tick, _)| tick)
    };
    let from = hand.requests[0].0;
    for region in [R3, R4] {
        let at = entered(&hand, region).expect("asked for");
        assert!(at >= from + CUT_RETRY_TICKS, "{region:?} at {at}, the cut at {from}");
        let changes = hand.peer(connection).changes(region);
        assert!(matches!(changes[..], [RegionChange::Relevant(_)]), "{region:?}");
        assert!(hand.interest(connection).regions.is_ready(region));
    }
    assert_eq!(hand.peer(connection).ended, None);
}

/// A server that answers each request later than a region may be asked for again: what was
/// left out of the frame stays out of it.
#[test]
fn a_region_left_out_of_a_frame_stays_out_until_it_is_queued() {
    let mut hand = session(&[R1, R2, R3, R4]);
    for region in [R1, R2, R3, R4] {
        hand.tables.insert(region, 30_000);
    }
    hand.answers = false;
    let connection = hand.admit(1, key(OWN));
    for cut in 0..3 {
        hand.step();
        assert_eq!(hand.requests.len(), cut + 1);
        hand.steps(CUT_RETRY_TICKS + 5);
        let (_, request) = hand.requests[cut].clone();
        hand.answer(&request);
    }
    hand.until(2600, |hand| !hand.peers[&connection].frames().is_empty());
    assert_eq!(cuts(&hand), [vec![R1, R2, R3, R4], vec![R1, R2, R3], vec![R1, R2]]);
}

#[test]
fn a_connection_ends_for_size_only_when_the_players_own_region_does_not_fit() {
    let regions: Vec<RegionId> = (1..=7).map(RegionId).collect();
    for own_fits in [true, false] {
        let mut hand = session(&regions);
        hand.tables = regions.iter().map(|&region| (region, 88_000 / 2)).collect();
        hand.tables.insert(R1, if own_fits { 60_000 } else { OVER });
        let connection = hand.admit(1, key(OWN));
        hand.steps(30);
        let cuts = cuts(&hand);
        // At most so often, and the last time of the player's own region alone.
        assert_eq!(cuts.len(), 1 + MAX_FULL_FRAME_RECUTS as usize);
        assert_eq!(cuts.last(), Some(&vec![R1]));
        let ended = if own_fits { None } else { Some(EndReason::JoinEnded) };
        assert_eq!(hand.peer(connection).ended, ended);
        assert!(hand.packer.joining().is_empty() || own_fits);
        if own_fits {
            // Together the others are more than the channel keeps, which would end the
            // connection: they wait for each other.
            hand.steps(60 * 100);
            assert_eq!(hand.peer(connection).ended, None);
            assert_eq!(hand.peer(connection).frames().len(), 1);
            assert_eq!(hand.interest(connection).regions.len(), regions.len());
        }
    }
}

#[test]
fn a_region_whose_message_does_not_fit_leaves_and_is_asked_for_again_later() {
    let mut hand = session(&[R1, R2]);
    hand.unavailable.insert(R2);
    let connection = hand.admit(1, key(OWN));
    hand.steps(3);
    hand.unavailable.clear();
    hand.tables.insert(R2, OVER);
    hand.requests.clear();
    // Its document, over and over; never sent, and the client is told of a region it does
    // not hold, which changes nothing there.
    hand.steps(200);
    let asked: Vec<u32> = hand.requests.iter().map(|&(tick, _)| tick).collect();
    assert!(asked.len() >= 2, "{asked:?}");
    assert!(asked.windows(2).all(|pair| pair[1] - pair[0] == CUT_RETRY_TICKS), "{asked:?}");
    assert_eq!(hand.counters().too_large, asked.len() as u64);
    assert!(hand.interest(connection).regions.get(R2).is_none());
    let changes = hand.peer(connection).changes(R2);
    assert!(changes.iter().all(|change| **change == RegionChange::Irrelevant));

    // It fits, and then a table of it does not.
    hand.tables.clear();
    hand.steps(CUT_RETRY_TICKS + 5);
    assert!(hand.interest(connection).regions.is_ready(R2));
    let (stamp, change) = (Tick(hand.tick), RegionChange::Assets(table(5, OVER)));
    hand.packer.handle(PackerInput::Region { stamp, region: R2, change });
    assert!(hand.interest(connection).regions.get(R2).is_none());
    assert_eq!(hand.counters().too_large, asked.len() as u64 + 1);
    let from = hand.tick;
    hand.requests.clear();
    hand.steps(CUT_RETRY_TICKS + 5);
    assert_eq!(hand.requests.len(), 1);
    assert!(hand.requests[0].0 >= from + CUT_RETRY_TICKS);
    assert!(hand.interest(connection).regions.is_ready(R2));
    assert_eq!(hand.peer(connection).ended, None);
}

/// Documents of most of a message each, for a client that reports at its own pace: thirty
/// fragments a second, as the default budget sends them, and one every five seconds.
#[test]
fn a_client_whose_reports_come_late_keeps_its_own_region_and_its_connection() {
    for (entering, every, seconds) in [(4, 33, 100), (8, 5000, 100)] {
        let regions: Vec<RegionId> = (1..=1 + entering).map(RegionId).collect();
        let mut hand = session(&[R1]);
        let budget = SendBudget::default();
        hand.packer.shared.config.budget = budget;
        hand.packer.shared.config.policy.radius = 16;
        let connection = hand.admit(1, key(OWN));
        hand.steps(6);
        hand.requests.clear();
        for &region in &regions[1..] {
            hand.tables.insert(region, 60_000);
        }
        hand.peer(connection).dribble = Some(Duration::from_millis(every));
        hand.packer.shared.config.atlas = row(&regions);
        for second in 0..seconds {
            hand.steps(60);
            // Of the player's own region: one fragment.
            let modes = [RegionMode::Frozen, RegionMode::Simulated];
            let change = RegionChange::Mode(modes[second % 2]);
            let stamp = Tick(hand.tick);
            hand.packer.handle(PackerInput::Region { stamp, region: R1, change });
            assert_eq!(hand.peer(connection).ended, None, "after {second} s");
            assert!(hand.interest(connection).regions.is_ready(R1), "after {second} s");
        }
        // Each asked for once, and again only once it had the room.
        let asked: usize = hand.requests.iter().map(|(_, request)| request.regions.len()).sum();
        assert!(asked <= 2 * entering as usize, "{asked} documents");
    }
}

/// What a region's message leaves room for: the frame that a client asks for behind it.
#[test]
fn a_region_is_not_queued_unless_a_message_of_any_length_fits_behind_it() {
    let regions = [R1, R2, R3, R4, RegionId(5), RegionId(6)];
    let mut hand = session(&[R1]);
    let connection = hand.admit(1, key(OWN));
    hand.steps(4);
    for region in &regions[1..] {
        hand.tables.insert(*region, 60_000);
    }
    hand.peer(connection).silent = true;
    hand.packer.shared.config.atlas = row(&regions);
    hand.step();
    // 805 fragments each of 3,515. The fourth fits, and nothing behind it would.
    assert_eq!(hand.counters().too_large, 2);
    assert_eq!(hand.interest(connection).regions.len(), 4);
    // The player's own region alone, in the end, and it fits behind the three.
    hand.tables.insert(R1, 60_000);
    hand.ask(connection);
    hand.steps(6);
    assert_eq!(cuts(&hand).last(), Some(&vec![R1]));
    assert_eq!((hand.counters().full_frames, hand.peer(connection).ended), (2, None));
}

#[test]
fn nothing_follows_a_region_that_left_by_a_change_that_waited_for_its_document() {
    let mut hand = session(&[R1]);
    let connection = hand.admit(1, key(OWN));
    hand.steps(4);
    hand.documents = false;
    hand.packer.shared.config.atlas = row(&[R1, R2]);
    hand.step();
    let (cut, request) = hand.requests.pop().expect("asked for");
    let stamp = Tick(cut + 1);
    for change in [RegionChange::Assets(table(5, OVER)), RegionChange::Mode(RegionMode::Frozen)] {
        hand.packer.handle(PackerInput::Region { stamp, region: R2, change });
    }
    hand.step();
    hand.hand_over(request.id, R2, cut);
    hand.steps(3);
    let changes = hand.peer(connection).changes(R2);
    assert!(
        matches!(changes[..], [RegionChange::Relevant(_), RegionChange::Irrelevant]),
        "{} changes",
        changes.len()
    );
}

/// The player's own region is the one no frame goes without, from when it is that.
#[test]
fn a_region_left_out_that_becomes_the_players_own_is_asked_for_at_once() {
    let mut hand = session(&[R1, R2, R3]);
    hand.documents = false;
    let connection = hand.admit(1, key(OWN));
    hand.step();
    let (_, first) = hand.requests[0].clone();
    hand.packer.handle(PackerInput::Refused { request: first.id, region: R2 });
    hand.step();
    let (_, second) = hand.requests[1].clone();
    hand.move_to(key(OWN), R2);
    hand.step();
    hand.documents = true;
    hand.packer.handle(PackerInput::Refused { request: second.id, region: R3 });
    hand.steps(3);
    assert_eq!(cuts(&hand), [vec![R1, R2, R3], vec![R1, R3], vec![R1, R2]]);
    assert_eq!(hand.peer(connection).frames().len(), 1);
}

#[test]
fn an_entity_too_large_for_a_datagram_is_held_unnamed_after_each_full_frame() {
    let mut hand = session(&[R1]);
    let large = key(7);
    hand.spawn(large, R1, &[bulk(1), ballast(1)]);
    let connection = hand.admit(1, key(OWN));
    hand.steps(3);
    for _ in 0..2 {
        assert!(hand.interest(connection).unnamed.contains(&large));
        assert!(!hand.interest(connection).entities.contains_key(&large));
        hand.regather();
        hand.steps(3);
    }
    assert_eq!(hand.peer(connection).frames().len(), 3);
    let named = |hand: &mut Hand| {
        let frames = hand.peer(connection).frames();
        frames.iter().any(|(_, frame)| frame.spawns.iter().any(|spawn| spawn.key() == large))
    };
    assert!(!named(&mut hand) && !spawned(&mut hand, connection, 0, large));
    assert!(hand.counters().oversize > 0);
    // The client's copy came with the region's document, so its end is owed by key.
    assert!(hand.interest(connection).unnamed.contains(&large));
    hand.despawn(large);
    hand.steps(3);
    assert_eq!(by_key(&mut hand, connection, large), [TombstoneCause::Destroyed]);
    let interest = hand.interest(connection);
    assert!(!interest.unnamed.contains(&large) && !interest.entities.contains_key(&large));
}

#[test]
fn an_entity_that_outgrows_a_datagram_releases_its_handle_and_enters_once_it_fits() {
    let mut hand = session(&[R1]);
    let grows = key(7);
    hand.spawn(grows, R1, &[bulk(1)]);
    let connection = hand.admit(1, key(OWN));
    hand.steps(3);
    let handle = hand.interest(connection).entities[&grows].handle;
    hand.set(grows, ballast(1));
    hand.steps(4);
    let states = &hand.peer(connection).states;
    let left: Vec<_> = states.iter().flat_map(|state| &state.tombstones).copied().collect();
    let tombstone = left[0].1;
    assert!(left.iter().all(|&(of, _)| of == handle), "{left:?}");
    assert_eq!((tombstone.region, tombstone.cause), (R1, TombstoneCause::Left));
    let interest = hand.interest(connection);
    assert!(interest.unnamed.contains(&grows) && !interest.entities.contains_key(&grows));
    let from = hand.peer(connection).states.len();
    hand.steps(5);
    assert!(!spawned(&mut hand, connection, from, grows));
    hand.unset(grows, Bulk::KEY);
    hand.steps(3);
    assert!(spawned(&mut hand, connection, from, grows), "whole, once it fits");
    assert!(!hand.interest(connection).unnamed.contains(&grows));
}

/// Four more than the cap, whose last keys stand past it.
fn past_the_cap() -> (Hand, ConnectionId, u64) {
    let mut hand = Hand::new(&[R1, R2]);
    let cap = MAX_ENTITIES_PER_CLIENT as u64;
    // The player's own key is the greatest of all.
    let own = cap + 4;
    for n in 1..own {
        hand.spawn(key(n), if n > cap { R2 } else { R1 }, &[]);
    }
    hand.spawn(key(own), R1, &[count(1)]);
    hand.step();
    let connection = hand.admit(1, key(own));
    (hand, connection, own)
}

#[test]
fn past_the_cap_the_players_own_entity_is_named_first_and_what_it_claimed_next() {
    let (mut hand, connection, own) = past_the_cap();
    hand.claim(key(own - 1), Some(player(1)));
    hand.steps(100);
    let frames = hand.peer(connection).frames();
    assert_eq!(frames.len(), 1);
    let frame = frames[0].1;
    assert_eq!(frame.spawns.len(), MAX_ENTITIES_PER_CLIENT);
    let named = |n: u64| frame.spawns.iter().any(|spawn| spawn.key() == key(n));
    assert!(named(own) && named(own - 1));
    let claimed = frame.spawns.iter().filter(|spawn| spawn.claimed).count();
    assert_eq!(claimed, 1);
    let unnamed: Vec<StableKey> = hand.interest(connection).unnamed.iter().copied().collect();
    let cap = MAX_ENTITIES_PER_CLIENT as u64;
    assert_eq!(unnamed, [key(cap - 1), key(cap), key(cap + 1), key(cap + 2)]);
}

#[test]
fn an_entity_past_the_cap_that_is_destroyed_unnamed_is_taken_back_by_key() {
    let (mut hand, connection, own) = past_the_cap();
    hand.steps(100);
    let unnamed: Vec<StableKey> = hand.interest(connection).unnamed.iter().copied().collect();
    assert_eq!(unnamed.len(), 4);
    assert!(hand.counters().over_cap > 0);
    hand.despawn(unnamed[2]);
    hand.steps(3);
    assert_eq!(by_key(&mut hand, connection, unnamed[2]), [TombstoneCause::Destroyed]);
    // As handles come free the rest enter, the least key first.
    hand.despawn(key(3));
    let from = hand.peer(connection).states.len();
    hand.until(100, |hand| hand.interest(connection).unnamed.len() == 2);
    hand.steps(2);
    assert!(spawned(&mut hand, connection, from, unnamed[0]));
    assert!(!spawned(&mut hand, connection, from, unnamed[1]));
    assert_ne!(own, 3);
}

#[test]
fn an_entity_whose_region_leaves_while_it_is_unnamed_is_taken_back_by_key() {
    let mut hand = session(&[R1, R2]);
    let large = key(7);
    hand.spawn(large, R2, &[bulk(1), ballast(1)]);
    let connection = hand.admit(1, key(OWN));
    hand.steps(3);
    assert!(hand.interest(connection).unnamed.contains(&large));
    hand.packer.shared.config.atlas = row(&[R1]);
    hand.steps(3);
    assert_eq!(by_key(&mut hand, connection, large), [TombstoneCause::Left]);
    let interest = hand.interest(connection);
    assert!(!interest.unnamed.contains(&large) && interest.regions.get(R2).is_none());

    // One that moves out of the client's regions while it is unnamed, the same.
    let mut hand = session(&[R1]);
    hand.spawn(large, R1, &[bulk(1), ballast(1)]);
    let connection = hand.admit(1, key(OWN));
    hand.steps(3);
    hand.move_to(large, R2);
    hand.steps(3);
    assert_eq!(by_key(&mut hand, connection, large), [TombstoneCause::Left]);
}

/// Refusals are the other way a frame is cut again, under the same bound.
#[test]
fn a_document_refused_leaves_its_region_out_and_all_refusals_of_a_pass_count_once() {
    let mut hand = session(&[R1, R2, R3, R4]);
    hand.refused.extend([R2, R4]);
    let connection = hand.admit(1, key(OWN));
    hand.steps(3);
    assert_eq!(cuts(&hand), [vec![R1, R2, R3, R4], vec![R1, R3]]);
    assert_eq!(hand.peer(connection).frames().len(), 1);

    // The player's own: the place is given back, and the connection asks again later.
    let mut hand = session(&[R1, R2]);
    hand.refused.insert(R1);
    let connection = hand.admit(1, key(OWN));
    hand.steps(3);
    assert_eq!(cuts(&hand).len(), 1);
    assert!(hand.packer.joining().is_empty());
    assert_eq!(hand.packer.waiting(), [connection]);
    hand.refused.clear();
    hand.steps(CUT_RETRY_TICKS - 3);
    assert_eq!(cuts(&hand).len(), 1);
    hand.steps(3);
    assert_eq!(cuts(&hand), [vec![R1, R2], vec![R1, R2]]);
    assert_eq!(hand.peer(connection).frames().len(), 1);
    assert_eq!(hand.peer(connection).ended, None);
}
