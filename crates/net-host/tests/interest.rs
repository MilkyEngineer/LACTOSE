//! Per-client interest (README, "Interest and the packer"): whole sends until an
//! acknowledgement and for claimed entities always; an acknowledgement advances exactly
//! the entities a packet carried and clears exactly the acknowledged `in_flight`; a lost,
//! expired or evicted packet re-queues its entities; an acknowledged tombstone releases
//! the handle, or re-enters an entity that became relevant again; a whole resend is not
//! undone by an older packet's acknowledgement; a resync clears and refills the handles.
//! Then the regions of a client (README, "What opens a region" and "What leaves a region
//! before it opens"): a region opens and is ready at the acknowledgement of its current
//! stamp alone; a full frame opens every region and readies none; an entity joins the
//! sets of the documents that placed it; a set ends at its region's opening or at the
//! delivery of its leave; and what an entity of a set that ended is sent.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use lactose_core::{ErrorKind, NetId, PlayerId, StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_net_api::{Tombstone, TombstoneCause};
use lactose_net_host::interest::{
    ClientInterest, Priority, ReadyOutcome, RegionInterest, RegionLeft, RegionState, SendBudget,
};
use lactose_net_host::message::{ClientReady, MessageSequence};
use lactose_net_host::packet::{
    AckField, EntityHandle, PacketRecord, PacketRing, PacketSequence, TickHeader,
};
use lactose_net_host::transport::ConnectionId;
use lactose_net_host::wire::MAX_ENTITIES_PER_CLIENT;

fn key(n: u64) -> StableKey {
    StableKey::Net(
        NetId::runtime(NonZeroU64::new(n).expect("non-zero")).expect("a runtime counter"),
    )
}

fn client() -> ClientInterest {
    ClientInterest::new(PlayerId(1), ConnectionId(1), SendBudget::default())
}

/// A packet carrying the state of `keys` at `tick`.
fn carrying(client: &ClientInterest, sequence: u16, tick: u32, keys: &[u64]) -> PacketRecord {
    PacketRecord {
        sequence: PacketSequence(sequence),
        tick: Tick(tick),
        entities: keys.iter().map(|&n| (client.entities[&key(n)].handle, Tick(tick))).collect(),
        tombstones: Vec::new(),
    }
}

/// A packet carrying the tombstones `client` owes for `keys`.
fn tombstones(client: &ClientInterest, sequence: u16, tick: u32, keys: &[u64]) -> PacketRecord {
    PacketRecord {
        sequence: PacketSequence(sequence),
        tick: Tick(tick),
        entities: Vec::new(),
        tombstones: keys
            .iter()
            .map(|&n| {
                let entity = &client.entities[&key(n)];
                (entity.handle, entity.tombstone.expect("owed"))
            })
            .collect(),
    }
}

fn left(tick: u32) -> Tombstone {
    Tombstone { region: RegionId(1), tick: Tick(tick), cause: TombstoneCause::Left }
}

fn destroyed(tick: u32) -> Tombstone {
    Tombstone { region: RegionId(1), tick: Tick(tick), cause: TombstoneCause::Destroyed }
}

fn only(sequence: u16) -> AckField {
    AckField { latest: PacketSequence(sequence), bits: 0 }
}

#[test]
fn an_entity_is_sent_whole_until_one_state_is_acknowledged() {
    let mut client = client();
    let handle = client.enter(key(1)).unwrap();
    assert_eq!(client.enter(key(1)).unwrap(), handle, "entering again keeps the state");
    let entity = client.entities[&key(1)];
    assert_eq!((entity.acked, entity.in_flight, entity.tombstone), (None, None, None));
    assert!(entity.sends_whole());

    client.entities.get_mut(&key(1)).unwrap().priority.accumulate(40);
    client.sent(carrying(&client, 10, 5, &[1]));
    let entity = client.entities[&key(1)];
    assert_eq!(entity.in_flight, Some(PacketSequence(10)));
    assert_eq!(entity.priority, Priority::ZERO, "sending resets the priority");
    assert!(entity.sends_whole(), "sent is not acknowledged");

    client.acknowledge(only(10));
    let entity = client.entities[&key(1)];
    assert_eq!((entity.acked, entity.in_flight), (Some(Tick(5)), None));
    assert!(!entity.sends_whole());
    assert!(client.packets.is_empty());
}

#[test]
fn a_claimed_entity_is_whole_in_every_packet() {
    let mut client = client();
    client.enter(key(1)).unwrap();
    client.sent(carrying(&client, 0, 1, &[1]));
    client.acknowledge(only(0));
    assert!(!client.entities[&key(1)].sends_whole());

    client.set_claimed(key(1), true);
    let entity = client.entities[&key(1)];
    assert!(entity.claimed && entity.sends_whole());
    assert_eq!(entity.acked, None, "a change of claim travels as a spawn");
    for sequence in 1..5 {
        client.sent(carrying(&client, sequence, u32::from(sequence) + 1, &[1]));
        client.acknowledge(only(sequence));
        assert!(client.entities[&key(1)].sends_whole(), "claimed, whatever `acked` says");
    }
    assert_eq!(client.entities[&key(1)].acked, Some(Tick(5)));
    client.set_claimed(key(1), true);
    assert_eq!(client.entities[&key(1)].acked, Some(Tick(5)), "no change, nothing voided");
    client.set_claimed(key(1), false);
    assert_eq!(client.entities[&key(1)].acked, None, "released: a spawn again");
    client.set_claimed(key(99), true);
    assert!(!client.entities.contains_key(&key(99)), "not relevant: ignored");
}

#[test]
fn an_acknowledgement_advances_exactly_what_the_packet_carried() {
    let mut client = client();
    for n in 1..=3 {
        client.enter(key(n)).unwrap();
    }
    client.sent(carrying(&client, 20, 7, &[1, 2]));
    client.sent(carrying(&client, 21, 8, &[2, 3]));
    client.acknowledge(only(20));
    let [a, b, c] = [1, 2, 3].map(|n| client.entities[&key(n)]);
    assert_eq!((a.acked, a.in_flight), (Some(Tick(7)), None));
    assert_eq!((b.acked, b.in_flight), (Some(Tick(7)), Some(PacketSequence(21))));
    assert_eq!((c.acked, c.in_flight), (None, Some(PacketSequence(21))));

    // The newer packet acknowledged later; then the older one again changes nothing.
    client.acknowledge(AckField { latest: PacketSequence(21), bits: 1 });
    let [b, c] = [2, 3].map(|n| client.entities[&key(n)]);
    assert_eq!((b.acked, b.in_flight), (Some(Tick(8)), None));
    assert_eq!((c.acked, c.in_flight), (Some(Tick(8)), None));
    assert!(client.packets.is_empty());

    // An acknowledgement of an older state never moves `acked` back.
    client.sent(carrying(&client, 22, 6, &[2]));
    client.acknowledge(only(22));
    assert_eq!(client.entities[&key(2)].acked, Some(Tick(8)));
}

#[test]
fn a_lost_packet_requeues_exactly_its_entities() {
    let mut client = client();
    for n in 1..=2 {
        client.enter(key(n)).unwrap();
    }
    client.sent(carrying(&client, 100, 1, &[1]));
    client.sent(carrying(&client, 101, 2, &[2]));
    // 101 acknowledged; 100 is still in the window, so it is not lost yet.
    client.acknowledge(only(101));
    assert_eq!(client.entities[&key(1)].in_flight, Some(PacketSequence(100)));
    // At 132 the window still reaches 100; at 133 it does not: expired, re-queued.
    client.acknowledge(only(132));
    assert_eq!(client.entities[&key(1)].in_flight, Some(PacketSequence(100)), "still covered");
    client.acknowledge(only(133));
    assert_eq!(client.entities[&key(1)].in_flight, None);
    assert_eq!(client.entities[&key(1)].acked, None);
    assert!(client.packets.is_empty());

    // Eviction from a full ring is a loss too.
    for sequence in 0..PacketRing::DEFAULT_CAPACITY as u16 {
        client.sent(carrying(&client, 200 + sequence, 3, &[2]));
    }
    client.sent(carrying(&client, 300, 3, &[1]));
    client.sent(carrying(&client, 301, 3, &[2]));
    assert_eq!(client.packets.len(), PacketRing::DEFAULT_CAPACITY);
    assert_eq!(client.entities[&key(1)].in_flight, Some(PacketSequence(300)));
    for sequence in 302..302 + PacketRing::DEFAULT_CAPACITY as u16 - 1 {
        client.sent(carrying(&client, sequence, 3, &[2]));
    }
    assert_eq!(client.entities[&key(1)].in_flight, None, "evicted, so lost");
}

#[test]
fn an_acknowledged_tombstone_releases_the_handle() {
    let mut client = client();
    let handle = client.enter(key(1)).unwrap();
    client.enter(key(2)).unwrap();
    client.sent(carrying(&client, 0, 1, &[1]));
    client.leave(key(1), destroyed(4)).unwrap();
    let entity = client.entities[&key(1)];
    assert_eq!((entity.tombstone, entity.in_flight), (Some(destroyed(4)), None));
    client.leave(key(1), destroyed(9)).unwrap();
    assert_eq!(client.entities[&key(1)].tombstone, Some(destroyed(4)), "the first one stays");
    client.leave(key(1), left(9)).unwrap();
    assert_eq!(client.entities[&key(1)].tombstone, Some(destroyed(4)), "the first one stays");
    client.leave(key(77), destroyed(4)).unwrap();
    assert!(!client.entities.contains_key(&key(77)), "not relevant: ignored");

    // A state of the entity acknowledged after it left does not count as the tombstone.
    client.acknowledge(only(0));
    assert!(client.entities.contains_key(&key(1)));
    client.sent(tombstones(&client, 1, 5, &[1]));
    client.acknowledge(only(1));
    assert!(!client.entities.contains_key(&key(1)));
    assert_eq!(client.handles.key_of(handle), None);
    assert_eq!(client.handles.len(), 1);
    // The slot goes to the next entity at the next generation.
    let next = client.enter(key(3)).unwrap();
    assert_eq!(next, EntityHandle { index: handle.index, generation: handle.generation + 1 });
}

#[test]
fn an_entity_relevant_again_reenters_once_its_tombstone_is_acknowledged() {
    let mut client = client();
    let old = client.enter(key(1)).unwrap();
    client.set_claimed(key(1), true);
    client.sent(carrying(&client, 0, 1, &[1]));
    client.acknowledge(only(0));
    client.leave(key(1), left(3)).unwrap();
    assert_eq!(client.enter(key(1)).unwrap(), old, "the old handle until the tombstone");
    assert!(client.entities[&key(1)].reentering);
    client.sent(tombstones(&client, 1, 3, &[1]));
    // Leaving again while the tombstone is owed: forgotten after all, and the later
    // tombstone replaces the one in flight (review r2, N1), so the acknowledgement of the
    // packet that carried the first releases nothing.
    client.leave(key(1), left(4)).unwrap();
    assert!(!client.entities[&key(1)].reentering);
    assert_eq!(client.entities[&key(1)].tombstone, Some(left(4)));
    client.enter(key(1)).unwrap();
    client.acknowledge(only(1));
    assert_eq!(client.entities[&key(1)].handle, old, "the replaced tombstone is still owed");
    client.sent(tombstones(&client, 2, 4, &[1]));
    client.acknowledge(only(2));
    let entity = client.entities[&key(1)];
    assert_ne!(entity.handle, old);
    assert_eq!(client.handles.key_of(old), None);
    assert_eq!(client.handles.key_of(entity.handle), Some(key(1)));
    assert_eq!((entity.acked, entity.tombstone, entity.reentering), (None, None, false));
    assert!(entity.claimed, "the claim is kept");
}

/// Review r1, S1: a field always acknowledges its `latest`, so a header built before
/// anything was received carries none, and the first packet stays unacknowledged.
#[test]
fn a_header_built_before_anything_was_received_acknowledges_nothing() {
    let header = TickHeader { sequence: PacketSequence(0), tick: Tick(1), ack: None };
    assert_eq!(TickHeader::default().ack, None);
    let mut client = client();
    client.enter(key(1)).unwrap();
    client.sent(carrying(&client, 0, 5, &[1]));
    if let Some(ack) = header.ack {
        client.acknowledge(ack);
    }
    let entity = client.entities[&key(1)];
    assert_eq!((entity.acked, entity.in_flight), (None, Some(PacketSequence(0))));
}

/// Review r1, B2, and r2, N1: an entity that left the client's set alive and is destroyed
/// before the Left tombstone is acknowledged owes a Destroyed one instead, since a client
/// whose region was loaded again may have kept the entity for the Left one. The
/// acknowledgement of the packet that carried the Left one no longer releases the handle.
#[test]
fn a_destruction_replaces_an_owed_left_tombstone() {
    let mut client = client();
    let handle = client.enter(key(1)).unwrap();
    client.sent(carrying(&client, 0, 1, &[1]));
    client.acknowledge(only(0));
    client.leave(key(1), left(2)).unwrap();
    client.sent(tombstones(&client, 1, 2, &[1]));
    assert!(client.entities[&key(1)].in_flight.is_some());
    client.leave(key(1), destroyed(3)).unwrap();
    let entity = client.entities[&key(1)];
    assert_eq!((entity.tombstone, entity.in_flight), (Some(destroyed(3)), None));
    client.acknowledge(only(1));
    assert!(client.entities.contains_key(&key(1)), "the Left tombstone is no longer owed");
    client.sent(tombstones(&client, 2, 3, &[1]));
    client.acknowledge(only(2));
    assert!(!client.entities.contains_key(&key(1)));
    assert_eq!(client.handles.key_of(handle), None);
}

#[test]
fn a_whole_resend_is_not_undone_by_an_older_acknowledgement() {
    let mut client = client();
    client.enter(key(1)).unwrap();
    client.enter(key(2)).unwrap();
    client.sent(carrying(&client, 0, 1, &[1, 2]));
    client.acknowledge(only(0));
    client.sent(carrying(&client, 1, 2, &[1, 2]));
    // The entity moves between two regions the client has: owed whole again.
    client.resend_whole(key(1));
    assert_eq!(client.entities[&key(1)].acked, None);
    client.acknowledge(only(1));
    assert_eq!(client.entities[&key(1)].acked, None, "packet 1 was sent before the resend");
    assert_eq!(client.entities[&key(2)].acked, Some(Tick(2)), "the other entity advances");
    client.sent(carrying(&client, 2, 3, &[1]));
    client.acknowledge(only(2));
    assert_eq!(client.entities[&key(1)].acked, Some(Tick(3)));
}

#[test]
fn a_resync_clears_and_refills_the_handles() {
    let mut client = client();
    for n in 1..=5 {
        client.enter(key(n)).unwrap();
    }
    client.set_claimed(key(2), true);
    client.sent(carrying(&client, 0, 1, &[1, 2, 3, 4, 5]));
    client.acknowledge(only(0));
    client.leave(key(3), destroyed(2)).unwrap();
    client.leave(key(4), left(2)).unwrap();
    client.enter(key(4)).unwrap();
    client.handles.release(client.entities[&key(5)].handle);
    client.handles.assign(key(5)).unwrap();
    client.sent(carrying(&client, 1, 3, &[1]));

    // The frame names what the packer's mirror has in its regions, each with its claim.
    let named = [(key(1), false), (key(2), true), (key(4), false), (key(5), false)];
    client.resync(Tick(10), [R1], named);
    assert!(client.packets.is_empty());
    let kept: Vec<StableKey> = client.entities.keys().copied().collect();
    assert_eq!(kept, [key(1), key(2), key(4), key(5)], "the tombstoned entity is gone");
    let handles: Vec<(StableKey, EntityHandle)> = client.handles.iter().collect();
    let fresh: Vec<(StableKey, EntityHandle)> = kept
        .iter()
        .zip(0..)
        .map(|(&key, index)| (key, EntityHandle { index, generation: 1 }))
        .collect();
    assert_eq!(handles, fresh, "fresh handles in ascending key order");
    for (key, entity) in &client.entities {
        assert_eq!(entity.handle, client.handles.handle_of(*key).unwrap());
        assert_eq!(
            (entity.acked, entity.in_flight, entity.tombstone),
            (Some(Tick(10)), None, None)
        );
        assert!(!entity.reentering);
    }
    assert!(client.entities[&key(2)].claimed && client.entities[&key(2)].sends_whole());
    // An acknowledgement of a packet from before the resync finds nothing.
    client.acknowledge(only(1));
    assert_eq!(client.entities[&key(1)].acked, Some(Tick(10)));
}

// ---- The regions of a client, and what leaves one before it opens ----

const R1: RegionId = RegionId(1);
const R2: RegionId = RegionId(2);
const R3: RegionId = RegionId(3);

fn ready(region: RegionId, stamp: u32) -> ClientReady {
    ClientReady { region, tick: Tick(stamp) }
}

/// The keys a region's opening returns.
fn opened(outcome: ReadyOutcome) -> Vec<StableKey> {
    match outcome {
        ReadyOutcome::Opened(keys) => keys,
        other => panic!("not an opening: {other:?}"),
    }
}

#[test]
fn a_region_sent_opens_and_is_ready_at_the_acknowledgement_of_its_stamp_alone() {
    let mut regions = RegionInterest::new();
    assert!(regions.is_empty());
    assert!(regions.send(R1, Tick(10)));
    assert!(!regions.send(R1, Tick(11)), "relevant already: nothing changes");
    let sent = RegionState { stamp: Tick(10), open: false, ready: false };
    assert_eq!(regions.get(R1), Some(sent));
    assert!(regions.contains(R1) && !regions.is_open(R1) && !regions.is_ready(R1));

    let before = regions.clone();
    for stray in [ready(R1, 9), ready(R1, 11), ready(R2, 10)] {
        assert_eq!(regions.acknowledge(stray), ReadyOutcome::Ignored, "{stray:?}");
    }
    assert_eq!(regions, before, "a stray acknowledgement opens nothing and adds no state");

    assert_eq!(regions.acknowledge(ready(R1, 10)), ReadyOutcome::Opened(Vec::new()));
    assert!(regions.is_open(R1) && regions.is_ready(R1) && regions.sets().is_empty());
    assert_eq!(regions.acknowledge(ready(R1, 10)), ReadyOutcome::Ignored, "a repeat");
}

#[test]
fn a_region_that_leaves_and_returns_is_ready_at_none_until_acknowledged_again() {
    let mut regions = RegionInterest::new();
    regions.send(R1, Tick(10));
    regions.acknowledge(ready(R1, 10));
    assert_eq!(regions.leave(R1, MessageSequence(1)), RegionLeft::Open);
    assert_eq!(regions.leave(R1, MessageSequence(2)), RegionLeft::NotRelevant);
    assert!(!regions.contains(R1) && !regions.is_ready(R1) && regions.sets().is_empty());

    assert!(regions.send(R1, Tick(20)));
    assert_eq!(regions.acknowledge(ready(R1, 10)), ReadyOutcome::Ignored, "the old stamp");
    assert!(!regions.is_open(R1) && !regions.is_ready(R1));
    assert_eq!(regions.acknowledge(ready(R1, 20)), ReadyOutcome::Opened(Vec::new()));
    assert!(regions.is_ready(R1));
}

/// Review S1 of milestone 4's facade: a full frame used to open every region the interest
/// held, in the frame or not, so the packer named the entities of a region the client did
/// not hold; and the order of three calls decided whether the frame's own regions opened.
/// One call replaces the regions outright.
#[test]
fn a_full_frame_replaces_the_regions_readies_none_and_ends_every_set() {
    let mut client = client();
    client.regions.send(R1, Tick(10));
    client.regions.acknowledge(ready(R1, 10));
    client.regions.send(R2, Tick(12));
    assert!(client.regions.departed(key(1), R2, Tick(3)));
    assert_eq!(client.epoch, 0);

    // The frame holds R1 and R3: R2 was unavailable when it was cut.
    client.resync(Tick(30), [R3, R1], [(key(2), false)]);
    assert_eq!(client.epoch, 1, "one more full frame cut");
    let regions = &mut client.regions;
    let states: Vec<(RegionId, RegionState)> = regions.iter().collect();
    let frame = RegionState { stamp: Tick(30), open: true, ready: false };
    assert_eq!(states, [(R1, frame), (R3, frame)], "the frame's regions and no other");
    assert_eq!((regions.len(), regions.is_empty()), (2, false));
    assert!(!regions.is_open(R2), "a region out of the frame is named nothing of");
    assert!(regions.sets().is_empty() && !regions.withholds(key(1)));

    assert_eq!(regions.acknowledge(ready(R1, 10)), ReadyOutcome::Ignored, "the old document");
    assert_eq!(regions.acknowledge(ready(R2, 30)), ReadyOutcome::Ignored, "not in the frame");
    assert_eq!(regions.acknowledge(ready(R1, 30)), ReadyOutcome::Readied);
    assert!(regions.is_ready(R1) && !regions.is_ready(R3));
    assert!(regions.send(R2, Tick(31)), "it enters again as any region does");

    // A frame of no region leaves none, and the count wraps.
    client.epoch = u8::MAX;
    client.resync(Tick(40), [], []);
    assert!(client.regions.is_empty() && client.entities.is_empty());
    assert_eq!(client.epoch, 0);
}

/// Review S7 of milestone 4's facade: an entity the cap refused in a region whose
/// document placed it was destroyed, and the client was owed nothing for it. The interest
/// remembers the key as one the client holds unnamed, and its end is owed by key.
#[test]
fn an_entity_the_cap_refused_is_held_unnamed_and_owed_its_end() {
    let mut client = client();
    client.resync(Tick(10), [R1], []);
    for n in 1..=MAX_ENTITIES_PER_CLIENT as u64 {
        client.enter(key(n)).unwrap();
    }
    assert!(client.regions.send(R2, Tick(20)));
    let (resident, moved, departed) = (key(9_000), key(9_001), key(9_002));
    assert!(client.regions.departed(departed, R2, Tick(5)));
    let keys = opened(client.regions.acknowledge(ready(R2, 20)));
    assert_eq!(keys, [departed]);

    // The residents the document placed: refused a handle, and remembered.
    for key in [resident, moved] {
        assert_eq!(client.enter(key).unwrap_err().kind(), ErrorKind::ResourceExhausted);
    }
    assert!(client.unnamed.contains(&resident) && client.unnamed.contains(&moved));
    assert!(!client.entities.contains_key(&resident));
    // One of the set that now stands in an open region: refused too, which is no failure.
    client.settle(departed, Some(R1), R2, Tick(21)).unwrap();
    assert!(client.unnamed.contains(&departed) && !client.entities.contains_key(&departed));

    // Their ends are owed, by key, though the cap is full: a tombstone takes no slot.
    let gone = Tombstone { region: R2, tick: Tick(30), cause: TombstoneCause::Destroyed };
    client.leave(resident, gone).unwrap();
    let owed = client.entities[&resident];
    assert_eq!(owed.tombstone, Some(gone));
    assert!(owed.tombstone_by_key(), "the client holds no handle for it");
    let away = Tombstone { region: R3, tick: Tick(31), cause: TombstoneCause::Left };
    client.leave(moved, away).unwrap();
    assert_eq!(client.entities[&moved].tombstone, Some(away));
    assert!(!client.unnamed.contains(&resident) && !client.unnamed.contains(&moved));
    // One the client was never sent is still ignored.
    client.leave(key(9_999), gone).unwrap();
    assert!(!client.entities.contains_key(&key(9_999)));

    // A handle that comes free names one that waited.
    client.leave(key(1), destroyed(32)).unwrap();
    client.leave(key(2), destroyed(32)).unwrap();
    assert_eq!(client.enter(departed).unwrap_err().kind(), ErrorKind::ResourceExhausted);
    let sequence = 7;
    let mut record = tombstones(&client, sequence, 33, &[1, 2]);
    for key in [resident, moved] {
        record
            .tombstones
            .push((client.entities[&key].handle, client.entities[&key].tombstone.unwrap()));
    }
    client.sent(record);
    client.acknowledge(only(sequence));
    assert!(!client.entities.contains_key(&resident), "acknowledged, so released");
    client.enter(departed).unwrap();
    assert!(!client.unnamed.contains(&departed));

    // A full frame over the cap names the first of what it is given and holds the rest.
    let all = (1..=MAX_ENTITIES_PER_CLIENT as u64 + 3).map(|n| (key(n), false));
    client.resync(Tick(50), [R1], all);
    assert_eq!(client.entities.len(), MAX_ENTITIES_PER_CLIENT);
    let last = MAX_ENTITIES_PER_CLIENT as u64;
    let unnamed: Vec<StableKey> = client.unnamed.iter().copied().collect();
    assert_eq!(unnamed, [key(last + 1), key(last + 2), key(last + 3)]);
}

#[test]
fn an_entity_joins_the_sets_of_the_documents_that_placed_it_and_stays() {
    let mut regions = RegionInterest::new();
    regions.send(R1, Tick(10));
    // In the region since tick 4, so the document cut at 10 placed it.
    assert!(regions.departed(key(1), R1, Tick(4)));
    // Arrived in the tick of the cut, whose gather the document is cut after.
    assert!(regions.departed(key(2), R1, Tick(10)));
    // Arrived after the cut: the document does not hold it.
    assert!(!regions.departed(key(3), R1, Tick(11)));
    // Left another region.
    assert!(!regions.departed(key(4), R2, Tick(4)));
    assert!(regions.withholds(key(1)) && regions.withholds(key(2)));
    assert!(!regions.withholds(key(3)) && !regions.withholds(key(4)));

    // It comes back and leaves again: it is still one that was there at the cut, though
    // its present stay began after it.
    assert!(!regions.departed(key(1), R1, Tick(12)));
    assert!(regions.withholds(key(1)));
    assert_eq!(opened(regions.acknowledge(ready(R1, 10))), [key(1), key(2)]);
    assert!(!regions.withholds(key(1)), "the set ended at the opening");
    assert!(!regions.departed(key(5), R1, Tick(4)), "an open region keeps no set");

    // The comparison wraps with the tick.
    regions.send(R3, Tick(2));
    assert!(regions.departed(key(6), R3, Tick(u32::MAX - 5)));
    assert!(!regions.departed(key(7), R3, Tick(3)));
}

#[test]
fn a_set_of_a_region_that_left_unopened_stands_until_its_leave_is_delivered() {
    let mut regions = RegionInterest::new();
    regions.send(R1, Tick(10));
    regions.departed(key(1), R1, Tick(4));
    assert_eq!(regions.leave(R1, MessageSequence(7)), RegionLeft::Unopened);
    assert!(!regions.contains(R1) && regions.withholds(key(1)));
    assert_eq!(regions.sets()[0].leave, Some(MessageSequence(7)));
    assert!(regions.departed(key(2), R1, Tick(4)), "the client may yet load the document");

    // The region is sent again and opens: only the set of the document acknowledged
    // ends, and an entity both documents placed waits for the older one.
    regions.send(R1, Tick(20));
    assert!(regions.departed(key(3), R1, Tick(15)), "placed by the second document alone");
    assert!(regions.departed(key(4), R1, Tick(4)), "placed by both");
    assert_eq!(regions.acknowledge(ready(R1, 10)), ReadyOutcome::Ignored);
    assert_eq!(opened(regions.acknowledge(ready(R1, 20))), [key(3), key(4)]);
    assert!(regions.withholds(key(4)) && !regions.withholds(key(3)));

    assert_eq!(regions.delivered(MessageSequence(6)), None, "another message");
    let ended = regions.delivered(MessageSequence(7));
    assert_eq!(ended, Some((R1, vec![key(1), key(2), key(4)])));
    assert!(regions.sets().is_empty());
    assert_eq!(regions.delivered(MessageSequence(7)), None, "reported once");
}

#[test]
fn an_entity_of_a_set_that_ended_is_sent_what_became_of_it() {
    let mut client = client();
    client.regions.send(R1, Tick(5));
    client.regions.acknowledge(ready(R1, 5));
    client.regions.send(R2, Tick(10));
    client.regions.send(R3, Tick(11));
    for n in 1..=4 {
        assert!(client.regions.departed(key(n), R2, Tick(1)));
    }
    // The fourth went on into R3, whose document holds it too, and left that as well.
    assert!(client.regions.departed(key(4), R3, Tick(11)));
    let keys = opened(client.regions.acknowledge(ready(R2, 10)));
    assert_eq!(keys, [key(1), key(2), key(3), key(4)]);

    // Destroyed; in an open region; in a region the client does not have; in another set.
    client.settle(key(1), None, R2, Tick(12)).unwrap();
    client.settle(key(2), Some(R1), R2, Tick(12)).unwrap();
    client.settle(key(3), Some(RegionId(9)), R2, Tick(12)).unwrap();
    client.settle(key(4), None, R2, Tick(12)).unwrap();

    let one = client.entities[&key(1)];
    let gone = Tombstone { region: R2, tick: Tick(12), cause: TombstoneCause::Destroyed };
    assert_eq!(one.tombstone, Some(gone));
    assert!(one.tombstone_by_key(), "the client holds it from the document, under no handle");
    let two = client.entities[&key(2)];
    assert!(two.tombstone.is_none() && two.sends_whole(), "whole, beside its move");
    let three = client.entities[&key(3)];
    let moved = Tombstone { region: RegionId(9), tick: Tick(12), cause: TombstoneCause::Left };
    assert_eq!(three.tombstone, Some(moved));
    assert!(three.tombstone_by_key());
    assert!(!client.entities.contains_key(&key(4)), "it waits for the set of R3");
    assert_eq!(client.handles.len(), 3, "a tombstone travels the packet ring under a handle");

    client.sent(tombstones(&client, 0, 12, &[1, 3]));
    client.acknowledge(only(0));
    assert!(!client.entities.contains_key(&key(1)) && !client.entities.contains_key(&key(3)));
    assert_eq!(client.handles.len(), 1, "both handles released");
}

#[test]
fn an_entity_settled_while_a_tombstone_is_owed_under_its_handle_reenters_after_it() {
    let mut client = client();
    client.regions.send(R1, Tick(5));
    client.regions.acknowledge(ready(R1, 5));
    let old = client.enter(key(1)).unwrap();
    client.sent(carrying(&client, 0, 6, &[1]));
    client.acknowledge(only(0));
    // It leaves for R2, which is not relevant; R2 is then sent with it in the document,
    // and it leaves R2 for R1 before R2 opens. The tombstone owed follows it, unsent.
    client
        .leave(key(1), Tombstone { region: R2, tick: Tick(7), cause: TombstoneCause::Left })
        .unwrap();
    client.regions.send(R2, Tick(8));
    assert!(client.regions.departed(key(1), R2, Tick(7)));
    client
        .leave(key(1), Tombstone { region: R1, tick: Tick(9), cause: TombstoneCause::Left })
        .unwrap();
    assert_eq!(opened(client.regions.acknowledge(ready(R2, 8))), [key(1)]);
    client.settle(key(1), Some(R1), R2, Tick(10)).unwrap();

    let entity = client.entities[&key(1)];
    assert_eq!(entity.handle, old, "the old handle, until its tombstone is acknowledged");
    assert!(entity.reentering && entity.tombstone.is_some());
    assert!(!entity.tombstone_by_key(), "the client knows this handle");
    client.sent(tombstones(&client, 1, 10, &[1]));
    client.acknowledge(only(1));
    let entity = client.entities[&key(1)];
    assert_ne!(entity.handle, old);
    assert!(entity.tombstone.is_none() && entity.sends_whole());
    assert_eq!(client.handles.key_of(old), None, "released before the new one was assigned");
}

#[test]
fn a_client_is_named_no_more_entities_than_a_connection_may_hold() {
    let most = u64::try_from(MAX_ENTITIES_PER_CLIENT).expect("small");
    let mut client = client();
    for n in 1..=most {
        client.enter(key(n)).unwrap();
    }
    let over = key(most + 1);
    assert_eq!(client.enter(over).unwrap_err().kind(), ErrorKind::ResourceExhausted);
    assert!(!client.entities.contains_key(&over));
    assert_eq!(client.handles.len(), MAX_ENTITIES_PER_CLIENT, "nothing changed");
    assert!(client.enter(key(1)).is_ok(), "one already named keeps its handle");

    // A handle released makes room.
    client.leave(key(1), destroyed(1)).unwrap();
    client.sent(tombstones(&client, 0, 1, &[1]));
    client.acknowledge(only(0));
    client.enter(over).unwrap();
}
