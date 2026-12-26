//! What does not fit, and what becomes of it.

use lactose_core::StableKey;
use lactose_ecs::RegionId;
use lactose_net_api::TombstoneCause;
use lactose_net_host::transport::ConnectionId;
use lactose_net_host::wire::MAX_ENTITIES_PER_CLIENT;
use lactose_reflect::Reflect;

use super::hand::*;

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
