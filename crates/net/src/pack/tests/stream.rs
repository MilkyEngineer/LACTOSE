//! The state datagram: what it names, in what order, how often, and what is said of the
//! ticks a substitute was applied at.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use lactose_core::{NetId, PredictionKey, StableKey, Tick};
use lactose_net_api::TombstoneCause;
use lactose_net_host::interest::SendBudget;
use lactose_net_host::packet::{AckField, EntityHandle, PacketSequence};
use lactose_net_host::transport::ConnectionId;
use lactose_net_host::wire::{
    CLOSE_REPEATS, DATAGRAM_STATE, MAX_ENTITIES_PER_CLIENT, STATE_FIXED_BYTES_MAX,
    SUBSTITUTED_WINDOW_TICKS,
};
use lactose_reflect::Reflect;

use super::hand::*;
use super::model::Rng;
use crate::pack::{MAX_SENT_PER_PUMP, PackerInput, RESYNC_SPACING_TICKS};
use crate::wire::{StateDatagram, WireValue};

const OWN: u64 = 1;
const WINDOW: u32 = SUBSTITUTED_WINDOW_TICKS as u32;

/// One player in one region, joined.
fn joined() -> (Hand, ConnectionId) {
    let mut hand = Hand::new(&[R1]);
    hand.spawn(key(OWN), R1, &[count(1)]);
    hand.step();
    let connection = hand.admit(1, key(OWN));
    hand.steps(5);
    (hand, connection)
}

/// The ticks of the datagrams from the `from`th on that name `owed`.
fn naming(hand: &mut Hand, connection: ConnectionId, from: usize, owed: u32) -> Vec<u32> {
    let states = &hand.peer(connection).states[from..];
    let naming = states.iter().filter(|state| state.substituted.contains(&Tick(owed)));
    naming.map(|state| state.header.tick.0).collect()
}

/// What is destroyed is owed until it is acknowledged, and every datagram walks what is owed.
#[test]
fn a_client_that_acknowledges_nothing_is_cut_a_frame_before_what_it_is_owed_grows_long() {
    const A_TICK: usize = 50;
    for acknowledges in [true, false] {
        let (mut hand, connection) = joined();
        hand.peer(connection).acknowledges = acknowledges;
        let mut most = 0;
        for round in 0..240_u64 {
            let born = || (0..2 * A_TICK as u64).map(|n| key(10 + 1000 * round + n));
            born().for_each(|key| hand.spawn(key, R1, &[count(round)]));
            hand.step();
            born().for_each(|key| hand.despawn(key));
            hand.step();
            most = most.max(hand.interest(connection).entities.len());
        }
        let frames = hand.peer(connection).frames().len();
        assert_eq!(hand.peer(connection).ended, None);
        if acknowledges {
            assert_eq!(frames, 1, "it is owed {most} at most");
        } else {
            // Beside the bound, what is destroyed until the next may be asked for and is cut.
            let spacing = RESYNC_SPACING_TICKS as usize + 4;
            assert!(most <= 2 * MAX_ENTITIES_PER_CLIENT + A_TICK * spacing, "{most}");
            assert_eq!(frames, 3, "{most}");
        }
    }
}

// ---- Substituted ticks ----

#[test]
fn a_substituted_tick_is_named_until_a_datagram_that_named_it_is_acknowledged() {
    let (mut hand, connection) = joined();
    let from = hand.peer(connection).states.len();
    hand.peer(connection).loses = true;
    let owed = hand.tick + 1;
    hand.apply(connection, true);
    hand.steps(6);
    hand.peer(connection).loses = false;
    // This one is acknowledged, before the next.
    hand.steps(1);
    let through = hand.tick;
    hand.steps(10);
    let expected: Vec<u32> = (owed..=through).collect();
    assert_eq!(naming(&mut hand, connection, from, owed), expected);
    // A tick applied from a sample is named by none.
    hand.apply(connection, false);
    hand.steps(3);
    let state = hand.peer(connection).states.last().expect("sent").clone();
    assert!(state.substituted.is_empty());
    assert_eq!((state.applied_input, state.margin), (Tick(through + 11), 2));
}

#[test]
fn a_substituted_tick_is_dropped_for_its_age_and_asks_for_no_frame() {
    let (mut hand, connection) = joined();
    let from = hand.peer(connection).states.len();
    let requests = hand.requests.len();
    hand.peer(connection).loses = true;
    let owed = hand.tick + 1;
    hand.apply(connection, true);
    hand.steps(WINDOW + 8);
    hand.peer(connection).loses = false;
    hand.steps(20);
    let expected: Vec<u32> = (owed..owed + WINDOW).collect();
    assert_eq!(naming(&mut hand, connection, from, owed), expected);
    assert_eq!(hand.requests.len(), requests, "no cut is asked for");
    assert!(hand.packer.waiting().is_empty() && hand.packer.joining().is_empty());
    assert_eq!(hand.peer(connection).frames().len(), 1);
    assert_eq!(hand.peer(connection).ended, None);
}

#[test]
fn an_acknowledgement_of_a_datagram_that_did_not_name_a_tick_does_not_clear_it() {
    let (mut hand, connection) = joined();
    hand.peer(connection).acknowledges = false;
    hand.steps(2);
    let before = hand.peer(connection).acks;
    let from = hand.peer(connection).states.len();
    let owed = hand.tick + 1;
    hand.apply(connection, true);
    hand.steps(2);
    let named = hand.peer(connection).acks;
    hand.acknowledge(connection, before);
    hand.steps(2);
    assert_eq!(naming(&mut hand, connection, from, owed).len(), 4);
    // One the server never sent changes nothing either.
    let latest = hand.peer(connection).states.last().expect("sent").header.sequence;
    let never = AckField { latest: PacketSequence(latest.0.wrapping_add(9)), bits: u32::MAX };
    hand.acknowledge(connection, Some(never));
    hand.steps(1);
    assert_eq!(naming(&mut hand, connection, from, owed).len(), 5);
    hand.acknowledge(connection, named);
    hand.steps(5);
    assert_eq!(naming(&mut hand, connection, from, owed).len(), 5);
}

#[test]
fn every_owed_tick_is_named_at_the_smallest_budget_that_carries_an_entity() {
    let mut hand = Hand::new(&[R1]);
    // A spawn of one component of eight bytes, whose form takes one, its move, and its statement as claimed.
    let spawn = 3 + 4 + 8 + 8 + 1 + 1 + 8 + 1 + 8;
    let smallest = STATE_FIXED_BYTES_MAX + spawn + (3 + 4 + 8) + (3 + 4 + 1);
    hand.packer.shared.config.budget.bytes_per_packet = u32::try_from(smallest).expect("small");
    hand.spawn(key(OWN), R1, &[count(1)]);
    hand.step();
    let connection = hand.admit(1, key(OWN));
    hand.steps(5);
    hand.peer(connection).loses = true;
    let first = hand.tick + 1;
    let mut widest = 0;
    for n in 0..3 * WINDOW {
        hand.apply(connection, true);
        if n % 8 == 0 {
            hand.spawn(key(u64::from(n) + 10), R1, &[count(7)]);
        }
        hand.step();
        let state = hand.peer(connection).states.last().expect("sent").clone();
        let oldest = first.max((hand.tick + 1).saturating_sub(WINDOW));
        let mut owed: Vec<Tick> = (oldest..=hand.tick).map(Tick).collect();
        let mut named = state.substituted.clone();
        named.sort_unstable();
        owed.sort_unstable();
        assert_eq!(named, owed);
        widest = widest.max(state.spawns.len());
    }
    assert_eq!(widest, 1, "an entity beside all thirty-two");
    assert_eq!(hand.counters().oversize, 0);
    // A byte less and it carries none.
    hand.packer.shared.config.budget.bytes_per_packet -= 1;
    hand.spawn(key(9), R1, &[count(7)]);
    hand.steps(2);
    assert!(hand.interest(connection).unnamed.contains(&key(9)));
}

/// The packer over a link that loses and reorders, and a client that stages what the receiver
/// rules stage.
#[test]
fn no_staged_datagram_first_names_a_tick_the_one_before_it_could_have_named() {
    for seed in 1..=60_u64 {
        println!("seed {seed}");
        let (mut hand, connection) = joined();
        hand.peer(connection).acknowledges = false;
        let mut rng = Rng::new(seed);
        let first = hand.peer(connection).states.len();
        let mut down: Vec<(u32, StateDatagram)> = Vec::new();
        let mut up: Vec<(u32, AckField)> = Vec::new();
        let mut staged: Vec<StateDatagram> = Vec::new();
        let mut acks: Option<AckField> = None;
        let mut substituted = Vec::new();
        // Thirty ticks of silence, and one longer than the window.
        let silent = |n: u32| (200..230).contains(&n) || (400..400 + WINDOW + 20).contains(&n);
        for n in 0..700_u32 {
            let substitutes = rng.below(100) < if silent(n) { 100 } else { 25 };
            if substitutes {
                substituted.push(hand.tick + 1);
            }
            hand.apply(connection, substitutes);
            for (_, ack) in up.extract_if(.., |(at, _)| *at <= n) {
                hand.acknowledge(connection, Some(ack));
            }
            hand.step();
            let state = hand.peer(connection).states.last().expect("sent").clone();
            if rng.below(100) >= 30 && !silent(n) {
                down.push((n + 1 + rng.below(6) as u32, state));
            }
            for (_, state) in down.extract_if(.., |(at, _)| *at <= n) {
                let tick = state.header.tick;
                if staged.last().is_none_or(|last| last.header.tick < tick) {
                    acks = Some(AckField::received(acks, state.header.sequence));
                    staged.push(state);
                }
            }
            if let Some(acks) = acks
                && rng.below(100) >= 30
                && !silent(n)
            {
                up.push((n + 1 + rng.below(6) as u32, acks));
            }
        }
        assert!(hand.peer(connection).states.len() - first == 700);
        for pair in staged.windows(2) {
            let (before, state) = (&pair[0], &pair[1]);
            for owed in &state.substituted {
                assert!(
                    *owed > before.header.tick || before.substituted.contains(owed),
                    "seed {seed}: {:?} names {owed:?} and {:?} did not",
                    state.header.tick,
                    before.header.tick
                );
                assert!(state.header.tick.0 - owed.0 < WINDOW);
            }
        }
        // And each is told, but for one no datagram staged could have named.
        let mut untold = 0;
        for owed in substituted {
            let could =
                |state: &&StateDatagram| (owed..owed + WINDOW).contains(&state.header.tick.0);
            if let Some(state) = staged.iter().find(could) {
                assert!(state.substituted.contains(&Tick(owed)), "seed {seed}: tick {owed}");
            } else {
                untold += 1;
            }
        }
        assert!(untold >= 15, "seed {seed}: the long silence hides some, {untold}");
        assert_eq!(hand.requests.len(), 1, "seed {seed}: no frame is wanted for any of it");
    }
}

// ---- What is sent of an entity ----

#[test]
fn only_what_changed_is_sent_of_an_unclaimed_entity_and_nothing_twice() {
    let (mut hand, connection) = joined();
    hand.spawn(key(2), R1, &[count(1), bulk(3)]);
    hand.steps(3);
    let from = hand.peer(connection).states.len();
    hand.steps(4);
    hand.set(key(2), count(2));
    hand.steps(4);
    let states = &hand.peer(connection).states[from..];
    let rows: Vec<usize> = states.iter().map(|state| state.rows.len()).collect();
    assert_eq!(rows, [0, 0, 0, 0, 1, 0, 0, 0]);
    assert_eq!(states[4].rows[0].component.component, Count::KEY);
    assert!(states.iter().all(|state| state.spawns.is_empty() && state.moves.is_empty()));

    // What was lost goes in a later tick's datagram, at the value it has then. The packer
    // knows a loss by a later datagram that was staged.
    hand.set(key(2), count(3));
    hand.peer(connection).loses = true;
    hand.step();
    hand.peer(connection).loses = false;
    hand.set(key(2), bulk(4));
    let from = hand.peer(connection).states.len();
    hand.steps(3);
    let rows = |state: &StateDatagram| -> Vec<_> {
        state.rows.iter().map(|row| row.component.component).collect()
    };
    let states = &hand.peer(connection).states[from..];
    assert_eq!(rows(&states[0]).len(), 2, "what changed since the tick acknowledged");
    assert!(rows(&states[1]).is_empty() && rows(&states[2]).is_empty());
}

#[test]
fn a_claim_made_between_two_frames_is_whole_in_the_next() {
    let (mut hand, connection) = joined();
    let body = key(2);
    hand.spawn(body, R1, &[count(1), bulk(3), ballast(4)][..2]);
    hand.steps(4);
    hand.claim(body, Some(player(1)));
    hand.set(body, count(2));
    hand.step();
    let handle = hand.interest(connection).entities[&body].handle;
    let state = hand.peer(connection).states.last().expect("sent").clone();
    let spawn = state.spawns.iter().find(|spawn| spawn.handle == handle).expect("whole");
    assert!(spawn.claimed);
    let components: BTreeSet<_> = spawn.components.iter().map(|of| of.component).collect();
    assert_eq!(components, [Count::KEY, Bulk::KEY].into(), "every component, changed or not");
    assert!(spawn.components.iter().all(|of| matches!(of.value, WireValue::Exact(_))));
    assert!(state.statements.iter().any(|(stated, _)| *stated == handle));
    // Then every component as a row, for as long as it is claimed and no longer.
    hand.steps(4);
    let states = &hand.peer(connection).states;
    let whole =
        |state: &StateDatagram| state.rows.iter().filter(|row| row.handle == handle).count() == 2;
    assert!(states[states.len() - 3..].iter().all(whole));
    hand.claim(body, None);
    hand.steps(3);
    let states = &hand.peer(connection).states;
    assert!(!states[states.len() - 3..].iter().any(whole));
}

#[test]
fn a_claim_written_over_another_moves_from_one_client_to_the_other() {
    let mut hand = Hand::new(&[R1]);
    for own in 1..=2 {
        hand.spawn(key(own), R1, &[count(own)]);
    }
    let body = key(7);
    hand.spawn(body, R1, &[count(7)]);
    hand.claim(body, Some(player(1)));
    hand.step();
    let (first, second) = (hand.admit(1, key(1)), hand.admit(2, key(2)));
    hand.steps(4);
    let claimed = |hand: &Hand| {
        [first, second].map(|connection| hand.interest(connection).entities[&body].claimed)
    };
    assert_eq!(claimed(&hand), [true, false]);
    // One statement, of the new player alone.
    hand.claim(body, Some(player(2)));
    hand.step();
    assert_eq!(claimed(&hand), [false, true]);
    let handle = hand.interest(second).entities[&body].handle;
    let state = hand.peer(second).states.last().expect("sent");
    assert!(state.spawns.iter().any(|spawn| spawn.handle == handle), "whole at once");

    // An entity spawned again under its key is claimed by nobody.
    hand.despawn(body);
    hand.step();
    hand.spawn(body, R1, &[count(8)]);
    hand.steps(3);
    assert_eq!(claimed(&hand), [false, false]);
}

#[test]
fn a_predicted_spawn_is_named_by_its_origin_and_the_id_bound_to_it() {
    let (mut hand, connection) = joined();
    let origin = PredictionKey { player: player(1), input_tick: Tick(3), ordinal: 0 };
    let net = NetId::from_bits(77).expect("not zero");
    let predicted = StableKey::Predicted(origin);
    // Not before its bind: a spawn has to state the id.
    hand.spawn(predicted, R1, &[count(5)]);
    hand.steps(2);
    let spawns = |hand: &mut Hand| -> Vec<_> {
        let states = &hand.peer(connection).states;
        states.iter().flat_map(|state| state.spawns.clone()).collect()
    };
    assert!(spawns(&mut hand).iter().all(|spawn| spawn.origin.is_none()));
    hand.bind(origin, net);
    hand.steps(3);
    let named: Vec<_> =
        spawns(&mut hand).into_iter().filter(|spawn| spawn.origin.is_some()).collect();
    assert_eq!(named.len(), 1);
    assert_eq!((named[0].origin, named[0].net, named[0].key()), (Some(origin), net, predicted));
}

#[test]
fn nothing_is_sent_of_an_entity_outside_the_clients_regions() {
    let mut hand = Hand::new(&[R1, R2]);
    hand.packer.shared.config.atlas = row(&[R1]);
    hand.spawn(key(OWN), R1, &[count(1)]);
    hand.spawn(key(2), R2, &[count(2)]);
    hand.spawn(key(3), R1, &[count(3)]);
    hand.step();
    let connection = hand.admit(1, key(OWN));
    for n in 0..20 {
        hand.set(key(2), count(100 + n));
        hand.step();
    }
    assert!(!hand.interest(connection).entities.contains_key(&key(2)));
    let handle = hand.interest(connection).entities[&key(3)].handle;
    // One that leaves them is released, and its slot free, once the client has said so:
    // three ticks.
    hand.move_to(key(3), R2);
    let from = hand.peer(connection).states.len();
    let took = hand.until(10, |hand| !hand.interest(connection).entities.contains_key(&key(3)));
    assert!(took <= 3, "{took}");
    let peer = hand.peer(connection);
    let left = peer.states[from..].iter().flat_map(|state| &state.tombstones);
    let left: Vec<_> = left.map(|&(of, tombstone)| (of, tombstone.cause)).collect();
    assert_eq!(left, [(handle, TombstoneCause::Left)]);
    let known: BTreeSet<EntityHandle> =
        [hand.interest(connection).entities[&key(1)].handle, handle].into();
    let peer = hand.peer(connection);
    let named = peer.states.iter().flat_map(|state| {
        let rows = state.rows.iter().map(|row| row.handle);
        rows.chain(state.spawns.iter().map(|spawn| spawn.handle))
    });
    assert!(named.into_iter().all(|handle| known.contains(&handle)));
}

/// It enters whole beside its move: the client may have dropped its rows with the region it
/// left, which a delta would not bring back.
#[test]
fn an_entity_that_moves_between_two_of_the_clients_regions_is_sent_whole_beside_its_move() {
    let mut hand = Hand::new(&[R1, R2]);
    hand.spawn(key(OWN), R1, &[count(1)]);
    hand.spawn(key(2), R1, &[count(2), bulk(2)]);
    hand.step();
    let connection = hand.admit(1, key(OWN));
    hand.steps(5);
    hand.move_to(key(2), R2);
    hand.step();
    let state = hand.peer(connection).states.last().expect("sent").clone();
    let handle = hand.interest(connection).entities[&key(2)].handle;
    assert_eq!(state.moves, [(handle, R2)]);
    let spawn = &state.spawns[0];
    assert_eq!((state.spawns.len(), spawn.key(), spawn.region), (1, key(2), R2));
    assert_eq!(spawn.components.len(), 2);
}

// ---- The budget ----

/// `n` entities beside the player's own, which the player has claimed, that all change at
/// every tick, a third of them in the player's region and the rest in the next two.
fn crowd(hand: &mut Hand, n: u64) {
    hand.spawn(key(OWN), R1, &[count(0)]);
    hand.claim(key(OWN), Some(player(1)));
    for other in 2..=n + 1 {
        hand.spawn(key(other), [R1, R2, R3][other as usize % 3], &[count(0)]);
    }
    hand.step();
}

#[test]
fn a_tenth_of_the_budget_updates_every_entity_within_three_and_a_half_seconds() {
    const ENTITIES: u64 = 60;
    let mut hand = Hand::new(&[R1, R2, R3]);
    let budget = SendBudget { bytes_per_packet: 110, ..SendBudget::default() };
    hand.packer.shared.config.budget = budget;
    crowd(&mut hand, ENTITIES);
    let connection = hand.admit(1, key(OWN));
    hand.steps(60);
    let from = hand.tick;
    for n in 0..60 * 20 {
        for key_of in 1..=ENTITIES + 1 {
            hand.set(key(key_of), count(n));
        }
        hand.step();
    }
    let handles: BTreeMap<EntityHandle, StableKey> =
        hand.interest(connection).entities.iter().map(|(&key, of)| (of.handle, key)).collect();
    assert_eq!(handles.len() as u64, ENTITIES + 1);
    let mut last: BTreeMap<StableKey, u32> = handles.values().map(|&key| (key, from)).collect();
    let mut longest = 0;
    let end = hand.tick;
    let peer = hand.peer(connection);
    for state in peer.states.iter().filter(|state| state.header.tick.0 > from) {
        for row in &state.rows {
            let at = last.get_mut(&handles[&row.handle]).expect("known");
            longest = longest.max(state.header.tick.0 - *at);
            *at = state.header.tick.0;
        }
    }
    longest = longest.max(last.values().map(|&at| end - at).max().expect("some"));
    println!("the longest between two updates of one entity: {longest} ticks");
    assert!(longest <= 210, "{longest} ticks");
    let mut states = peer.datagrams.iter().filter(|(_, bytes)| bytes[0] == DATAGRAM_STATE);
    assert!(states.all(|(_, bytes)| bytes.len() <= 110), "none is over the budget");
}

#[test]
fn state_datagrams_never_pass_the_bytes_a_second_of_the_budget() {
    let mut hand = Hand::new(&[R1, R2, R3]);
    let budget = SendBudget::default();
    hand.packer.shared.config.budget = budget;
    crowd(&mut hand, 400);
    let connection = hand.admit(1, key(OWN));
    hand.steps(60);
    let from = hand.now();
    for n in 0..300 {
        for key_of in 1..=401 {
            hand.set(key(key_of), count(n));
        }
        // Three calls a tick, as a packer that is woken for other things is called.
        hand.gather();
        for third in 0..3 {
            hand.pack_at(hand.now() + Duration::from_millis(5) * third);
        }
        let acks = hand.peer(connection).acks;
        hand.acknowledge(connection, acks);
    }
    let second = Duration::from_secs(1);
    let most = budget.packets_per_second as usize * budget.bytes_per_packet as usize;
    let sent: Vec<_> =
        hand.peer(connection).datagrams.iter().filter(|(at, _)| *at > from).cloned().collect();
    assert!(sent.len() > 140, "{}", sent.len());
    for (n, (at, _)) in sent.iter().enumerate() {
        let window = sent[n..].iter().take_while(|(next, _)| *next < *at + second);
        let bytes: usize = window.map(|(_, bytes)| bytes.len()).sum();
        // The grid's own slack: the one that begins the window may have left late.
        assert!(bytes <= most + budget.bytes_per_packet as usize, "{bytes} in a second");
        assert!(sent[n].1.len() <= budget.bytes_per_packet as usize);
    }
}

#[test]
fn a_pump_of_one_connection_is_never_more_than_its_limit() {
    let mut hand = Hand::new(&[R1]);
    hand.packer.shared.config.join.packets_per_second = 60_000;
    hand.tables.insert(R1, 370 * 40);
    hand.spawn(key(OWN), R1, &[count(1)]);
    hand.step();
    let connection = hand.admit(1, key(OWN));
    hand.steps(30);
    assert_eq!(hand.peer(connection).frames().len(), 1);
    // The rest is kept for a receipt and an end with its repeats.
    assert_eq!(hand.burst, MAX_SENT_PER_PUMP - 1 - CLOSE_REPEATS);
}

#[test]
fn the_same_inputs_at_the_same_instants_make_the_same_bytes() {
    let run = || {
        let mut hand = Hand::new(&[R1, R2, R3]);
        crowd(&mut hand, 90);
        hand.packer.shared.config.budget =
            SendBudget { bytes_per_packet: 400, ..SendBudget::default() };
        let mut rng = Rng::new(0x5eed);
        for n in 1..=3 {
            let connection = hand.connect(n);
            let entity = key(n);
            hand.packer.handle(PackerInput::Admit { connection, player: player(n), entity });
        }
        for n in 0..400 {
            for _ in 0..20 {
                hand.set(key(1 + rng.below(91)), count(rng.below(1000)));
            }
            let at = ConnectionId(1 + rng.below(3) as u32);
            hand.peer(at).loses = rng.below(4) == 0;
            hand.apply(at, rng.below(4) == 0);
            match n % 100 {
                40 => hand.ask(at),
                60 => hand.packer.shared.config.atlas = row(&[R1, R2]),
                80 => hand.packer.shared.config.atlas = row(&[R1, R2, R3]),
                _ => {}
            }
            hand.step();
        }
        hand.sent
    };
    let (first, second) = (run(), run());
    assert!(first.len() > 500, "{}", first.len());
    assert!(first == second);
}
