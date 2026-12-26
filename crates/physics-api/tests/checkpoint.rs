//! The physics world as a journal checkpoint's bytes (`README.md`, "The checkpoint's
//! bytes"), with the test backend: a fresh process that restores them tells its backend
//! exactly what the recorded one was told next, pending work, a frozen region, a bound
//! predicted body and a region's collision among it; the bytes are a function of the state;
//! and every mismatch, a joint and a table that moved on are refused, leaving a solver that
//! still takes the right bytes. The bytes before the bookkeeping's are pinned here, and the
//! bookkeeping's in `src/checkpoint.rs`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use crate::common;

use common::*;
use lactose_core::{ErrorKind, NetId, PredictionKey, Result, StableKey, Tick};
use lactose_ecs::{RegionConfig, RegionMode, WorldKind};
use lactose_math::Scalar;
use lactose_physics_api::{
    BodyHandle, Joint, JointKind, PhysicsBackend, PhysicsCommand, PhysicsConfig, RigidBody,
    SNAPSHOT_NAME, Velocity, checkpoint, collision_key, restore_checkpoint,
};
use lactose_sim::{SimulationBuilder, TypeTable};

const PREDICTED: PredictionKey = PredictionKey { player: PLAYER, input_tick: Tick(1), ordinal: 3 };

fn binds() -> BTreeMap<PredictionKey, NetId> {
    BTreeMap::from([(PREDICTED, NetId::from_bits(900).unwrap())])
}

fn options() -> Options {
    let mut options = Options::new(WorldKind::Server);
    options.binds = binds();
    options
}

/// What the game does: work the snapshot point leaves pending, at tick 2, and what follows.
fn script(h: &mut Harness) {
    let impulse = |body, x| PhysicsCommand::ApplyImpulse { body, impulse: v(x, 0, 0) };
    let (spawner, predicted) = (key(1), StableKey::Net(NetId::from_bits(900).unwrap()));
    h.script()
        .at(2, When::Post, spawner, Action::Spawn(at(0, 9, 0)))
        .at(2, When::Post, spawner, Action::Despawn(key(2)))
        .at(2, When::Post, spawner, Action::SetTransform(key(3), at(6, 9, 0)))
        .at(2, When::Post, spawner, Action::SetVelocity(key(3), Velocity::ZERO))
        .at(2, When::Post, spawner, Action::Move(key(4), OTHER_REGION))
        .at(2, When::Post, spawner, Action::RemoveBody(key(5)))
        .at(3, When::Simulation, spawner, Action::Command(impulse(key(3), 1)))
        // By the key the server bound, which the bookkeeping alone resolves.
        .at(4, When::Simulation, spawner, Action::Command(impulse(predicted, 2)));
}

/// The recorded world after tick 2: a collision under a body, a frozen region with a body,
/// a predicted body the server bound, and the script's pending work.
fn recorded() -> Harness {
    let mut h = options().build();
    let other = RegionConfig { id: OTHER_REGION, seed: 2, mode: RegionMode::Frozen };
    h.world_mut().create_region(other).unwrap();
    for n in 1..=5 {
        h.spawn_body(key(n), at(3 * i32::try_from(n).unwrap(), 1, 1));
    }
    h.world_mut()
        .spawn(key(6), OTHER_REGION, (at(0, 40, 0), Velocity::ZERO, RigidBody::dynamic(), sphere()))
        .unwrap();
    h.spawn(StableKey::Predicted(PREDICTED), (at(0, 60, 0), Velocity::ZERO, floating(), sphere()));
    script(&mut h);
    let ground = mesh(REGION, 1, &square(30, 0));
    h = h.run_with(tables([(REGION, table(&[ground]))])).run(1);
    assert!(h.physics().collision(REGION).is_some());
    h
}

/// The fresh process of `h`, with its own backend and call log.
fn fresh(h: &Harness, options: Options) -> Harness {
    let calls = CallLog::default();
    let mut fresh = reloaded(h, options, binds(), Box::new(Fake::new(calls.clone())), calls);
    script(&mut fresh);
    fresh
}

fn restored(h: &Harness, bytes: &[u8]) -> Harness {
    let mut fresh = fresh(h, options());
    restore_checkpoint(fresh.world_mut(), bytes).unwrap();
    fresh
}

/// What the next three ticks tell the backend, and the rows and hashes they leave.
fn onwards(mut h: Harness) -> (Vec<Call>, Vec<(Vec<Row>, u64)>) {
    h.take();
    let mut after = Vec::new();
    for _ in 0..3 {
        h = h.run(1);
        after.push((rows(h.world()), h.simulation.hash().unwrap()));
    }
    (h.take(), after)
}

#[test]
fn a_fresh_process_tells_its_backend_what_the_recorded_one_was_told_next() {
    let h = recorded();
    let bytes = checkpoint(h.world()).unwrap();
    assert_eq!(checkpoint(h.world()).unwrap(), bytes, "taking it changes nothing");
    let again = restored(&h, &bytes);
    // Before a step: the bookkeeping, the handle rows and the bytes themselves are back.
    assert_eq!(checkpoint(again.world()).unwrap(), bytes, "one state, one encoding");
    assert_eq!(again.physics().body_count(), h.physics().body_count());
    assert_eq!(again.physics().collision(REGION), h.physics().collision(REGION));
    for n in [1, 3, 4, 5, 6] {
        let handle = again.world().get::<BodyHandle>(key(n));
        assert!(handle.is_some() && handle == h.world().get(key(n)), "the handle row of {n}");
    }
    // A process that loads the same rows and restores nothing: the control.
    let cold = onwards(fresh(&h, options()));

    let (calls, after) = onwards(h);
    let syncs = sync_calls(&calls);
    let of = |n: u64| syncs.iter().filter(move |call| call.key() == Some(key(n)));
    assert!(syncs.contains(&Call::RemoveBody(key(2))), "the pending despawn");
    assert!(syncs.contains(&Call::SetTransform(key(3), at(6, 9, 0))), "the pending write");
    assert!(syncs.contains(&Call::SetFrozen(key(4), true)), "the pending move");
    assert!(of(5).any(|call| matches!(call, Call::SetBody(_, None))), "the pending removal");
    assert!(
        steps(&calls)[1]
            .1
            .iter()
            .any(|command| { command.body() == StableKey::Predicted(PREDICTED) })
    );
    assert_eq!(onwards(again), (calls.clone(), after));
    assert_ne!(cold.0, calls, "without the bytes the sync builds the solver anew");
}

/// A refusal and the count of them come back with the bytes: the mesh is not tried again,
/// and is not counted again.
#[test]
fn a_refused_collision_is_restored_as_refused_and_counted() {
    let options = || {
        let mut options = options();
        options.config.region_collision_bytes = 1;
        options
    };
    let ground = mesh(REGION, 1, &square(30, 0));
    let h = options().build().run_with(tables([(REGION, table(&[ground]))])).run(1);
    let (refusal, stats) = (h.physics().collision_refusal(REGION), h.physics().collision_stats());
    assert!(refusal.is_some() && stats.refusals == 1);

    let bytes = checkpoint(h.world()).unwrap();
    let mut again = fresh(&h, options());
    restore_checkpoint(again.world_mut(), &bytes).unwrap();
    assert_eq!(checkpoint(again.world()).unwrap(), bytes);
    let again = again.run(1);
    assert_eq!(again.physics().collision_refusal(REGION), refusal);
    assert_eq!(again.physics().collision_stats(), stats);
}

/// A body whose origin was bound after the last sync is still to be looked up when the
/// checkpoint is taken, and is restored so.
#[test]
fn a_body_bound_after_the_last_sync_is_restored_as_unbound() {
    let options = || Options::new(WorldKind::Server);
    let mut h = options().build();
    h.spawn(StableKey::Predicted(PREDICTED), (at(0, 60, 0), Velocity::ZERO, floating(), sphere()));
    h = h.run(1);
    h.world_mut().bind(PREDICTED, binds()[&PREDICTED]).unwrap();
    let bytes = checkpoint(h.world()).unwrap();

    let calls = CallLog::default();
    let mut again = reloaded(&h, options(), binds(), Box::new(Fake::new(calls.clone())), calls);
    restore_checkpoint(again.world_mut(), &bytes).unwrap();
    assert_eq!(checkpoint(again.world()).unwrap(), bytes);
}

#[test]
fn a_checkpoint_before_the_first_step_restores_to_a_first_step() {
    let mut h = options().build();
    h.spawn_body(key(1), at(0, 5, 0));
    script(&mut h);
    let bytes = checkpoint(h.world()).unwrap();
    let again = restored(&h, &bytes);
    assert_eq!(onwards(again), onwards(h));
}

/// What stands before the bookkeeping, written out by hand from `README.md`, "The
/// checkpoint's bytes": hexadecimal, a field a line. Every number is unlike the others.
#[test]
fn a_checkpoint_begins_with_these_bytes_to_the_backends() {
    const BY_HAND: &str = "
        4c504331
        10000000 7468652074657374206261636b656e64
        000000000000f03f 00000000000000c0 0000000000000840
        0807060504030201
        4d000000";
    let options = || {
        let mut options = options();
        options.config.gravity = v(1, -2, 3);
        options.config.region_collision_bytes = 0x0102_0304_0506_0708;
        options.tick = Tick(77);
        options
    };
    let mut backend = Vec::new();
    Fake::new(CallLog::default()).snapshot(&mut backend).unwrap();

    let digits: String = BY_HAND.split_whitespace().collect();
    let mut expected: Vec<u8> = (0..digits.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&digits[at..at + 2], 16).unwrap())
        .collect();
    expected.extend_from_slice(&u32::try_from(backend.len()).unwrap().to_le_bytes());
    expected.extend_from_slice(&backend);

    let bytes = checkpoint(options().build().world()).unwrap();
    assert_eq!(bytes[..expected.len()], expected);
    // And they are read in that order: another is refused as another gravity, budget or tick.
    restore_checkpoint(options().build().world_mut(), &bytes).unwrap();
}

#[test]
fn a_checkpoint_restores_into_nothing_else() {
    let h = recorded();
    let bytes = checkpoint(h.world()).unwrap();
    let kind = |result: Result<()>| result.unwrap_err().kind();

    let mut heavier = options();
    heavier.config.gravity = v(0, -11, 0);
    let mut narrower = options();
    narrower.config.region_collision_bytes = 1 << 20;
    for other in [heavier, narrower] {
        let mut fresh = fresh(&h, other);
        assert_eq!(kind(restore_checkpoint(fresh.world_mut(), &bytes)), ErrorKind::InvalidData);
    }
    // The reservation is the host's, not the simulation's.
    let mut reserving = options();
    reserving.config = PhysicsConfig { reserved_workers: 3, ..reserving.config };
    restore_checkpoint(fresh(&h, reserving).world_mut(), &bytes).unwrap();

    // Another tick, a solver that has stepped, and no physics at all.
    let mut late = fresh(&h, options());
    late.world_mut().set_tick(Tick(3)).unwrap();
    assert_eq!(kind(restore_checkpoint(late.world_mut(), &bytes)), ErrorKind::InvalidData);
    let mut stepped = recorded();
    assert_eq!(kind(restore_checkpoint(stepped.world_mut(), &bytes)), ErrorKind::InvalidData);
    let mut bare = SimulationBuilder::new(WorldKind::Server, TypeTable::new()).build().unwrap();
    assert_eq!(kind(restore_checkpoint(bare.world_mut(), &bytes)), ErrorKind::NotFound);
    assert_eq!(checkpoint(bare.world()).unwrap_err().kind(), ErrorKind::NotFound);

    // Another backend: the text of its identity is in the bytes once.
    let identity = b"the test backend";
    let at = bytes.windows(identity.len()).position(|window| window == identity).unwrap();
    let mut other = bytes.clone();
    other[at] = b'T';
    let mut fresh = fresh(&h, options());
    assert_eq!(kind(restore_checkpoint(fresh.world_mut(), &other)), ErrorKind::InvalidData);

    // Cut short anywhere, or longer: refused, and nothing of it stays, so the right bytes
    // still restore.
    let mut longer = bytes.clone();
    longer.push(0);
    for refused in (0..bytes.len()).step_by(7).map(|len| &bytes[..len]).chain([&longer[..]]) {
        assert_eq!(kind(restore_checkpoint(fresh.world_mut(), refused)), ErrorKind::InvalidData);
    }
    restore_checkpoint(fresh.world_mut(), &bytes).unwrap();
    assert_eq!(onwards(fresh), onwards(h));
}

/// The backend refuses its part after the collisions were bound for it: the solver is empty
/// again, and takes the right bytes.
#[test]
fn a_backends_refusal_leaves_the_solver_empty() {
    let h = recorded();
    let bytes = checkpoint(h.world()).unwrap();
    // The backend's bytes stand after the tag, the identity, the gravity, the budget and the
    // tick, behind their length: a byte more than the backend reads.
    let start = 4 + 4 + "the test backend".len() + 3 * Scalar::BYTES + 8 + 4;
    let len = u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap());
    let end = start + 4 + len as usize;
    let mut spoiled = bytes[..start].to_vec();
    spoiled.extend_from_slice(&(len + 1).to_le_bytes());
    spoiled.extend_from_slice(&bytes[start + 4..end]);
    spoiled.push(7);
    spoiled.extend_from_slice(&bytes[end..]);
    let mut fresh = fresh(&h, options());
    let error = restore_checkpoint(fresh.world_mut(), &spoiled).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData);
    assert_eq!((fresh.physics().body_count(), fresh.physics().collision(REGION)), (0, None));
    assert_eq!(fresh.world().get::<BodyHandle>(key(1)), None);
    restore_checkpoint(fresh.world_mut(), &bytes).unwrap();
    assert_eq!(onwards(fresh), onwards(h));
}

#[test]
fn a_collision_the_table_does_not_read_is_not_found_and_not_taken() {
    let mut h = recorded();
    let bytes = checkpoint(h.world()).unwrap();
    let recooked = table(&[mesh(REGION, 2, &square(30, 0))]);
    for stale in [table(&[]), recooked.clone()] {
        let mut fresh = fresh(&h, options());
        fresh.world_mut().set_region_assets(REGION, stale).unwrap();
        fresh.take();
        let error = restore_checkpoint(fresh.world_mut(), &bytes).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::NotFound);
        assert_eq!(fresh.take(), [], "found before the backend is told anything");
    }
    // The recorder's side: a table changed after the sync that bound the collision.
    h.world_mut().set_region_assets(REGION, recooked).unwrap();
    assert_eq!(checkpoint(h.world()).unwrap_err().kind(), ErrorKind::Unsupported);
    h = h.run(1);
    assert!(h.physics().collision(REGION).is_some_and(|bound| bound.key == collision_key(REGION)));
    checkpoint(h.world()).unwrap();
}

#[test]
fn a_world_that_holds_a_joint_has_no_checkpoint() {
    let mut h = Harness::new(WorldKind::Server);
    h.spawn_body(key(1), at(0, 0, 0));
    h.spawn_body(key(2), at(3, 0, 0));
    checkpoint(h.world()).unwrap();
    // The row alone, before any sync sees it; the joint in the solver; and the joint in the
    // solver once its row is gone.
    h.spawn(key(9), (Joint::new(JointKind::Fixed, key(1), key(2)),));
    assert_eq!(checkpoint(h.world()).unwrap_err().kind(), ErrorKind::Unsupported);
    h = h.run(1);
    assert_eq!(checkpoint(h.world()).unwrap_err().kind(), ErrorKind::Unsupported);
    h.world_mut().despawn(key(9)).unwrap();
    assert_eq!(checkpoint(h.world()).unwrap_err().kind(), ErrorKind::Unsupported);
    h = h.run(1);
    checkpoint(h.world()).unwrap();
}

#[test]
fn the_snapshots_declared_name_is_the_contracts() {
    assert_eq!(SNAPSHOT_NAME, "physics::snapshot");
}
