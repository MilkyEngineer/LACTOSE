//! The physics around a rollback, with the physics test backend recording its calls:
//! every restore is the world's then the physics', a correction tells the sync which rows
//! it wrote, the tolerance for a dynamic body's rows (D124), `Teleported` is never
//! compared or written, a proxy is swept along its history, a slot whose physics
//! snapshot failed restores the world alone, and a region's collision is restored by
//! reference, never built or bound again by a rollback (D174).

#![forbid(unsafe_code)]

use crate::common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::fake::{Call, CallLog, Fake, Listed};
use common::*;
use lactose_asset_api::{
    AssetHandle, AssetVersion, Loader, PinnedTable, UntypedHandle, VersionTable,
};
use lactose_core::{StableKey, Tick};
use lactose_ecs::LayoutConfig;
use lactose_input::PlayerInput;
use lactose_math::{Scalar, Vec3};
use lactose_net_api::StagedFrame;
use lactose_physics_api::conformance::holders;
use lactose_physics_api::{
    BuiltMesh, CollisionMesh, CollisionMeshLoader, MeshBuilder, MeshSource, MeshSurface, Physics,
    PhysicsBackend, QueryFilter, Ray, RigidBody, Teleported, Transform, Velocity, collision_asset,
    collision_key,
};
use lactose_predict::Absorbed;
use lactose_sim::TickInput;

fn body(n: u64) -> StableKey {
    key(n)
}

/// A transform at `(x, y, 0)`.
fn placed(x: f64, y: f64) -> Transform {
    Transform::at(Vec3::new(Scalar::from_f64(x), Scalar::from_f64(y), Scalar::ZERO))
}

/// A difference as `Absorbed` stores it.
fn bits(difference: f64) -> u64 {
    #[allow(clippy::useless_conversion, reason = "`ScalarBits` is `u32` under the 32-bit scalar")]
    let bits = u64::from(Scalar::from_f64(difference).to_canonical_bits());
    bits
}

/// Stages a claimed body's exact rows, whole as the server sends them: `transform`, at
/// rest, `body`, a sphere.
fn whole(frame: &mut StagedFrame, key: StableKey, transform: &Transform, body: &RigidBody) {
    exact(frame, key, transform);
    exact(frame, key, &Velocity::ZERO);
    exact(frame, key, body);
    exact(frame, key, &sphere());
}

/// The join frame with two claimed floating bodies at 0 and 10, the first teleported at
/// tick 2 on the server, and a proxy body at -10.
fn bodies_frame(tick: Tick) -> StagedFrame {
    let mut frame = join_frame(tick);
    let parts =
        |x: i32| vec![data(transform(x)), data(Velocity::ZERO), data(floating()), data(sphere())];
    let mut first = parts(0);
    first.push(data(Teleported(Tick(2))));
    frame.spawns.insert(net(5), claimed(REGION, first));
    frame.spawns.insert(net(6), claimed(REGION, parts(10)));
    frame.spawns.insert(net(7), remote(REGION, 4, parts(-10)));
    frame
}

fn rig_with(backend: Box<dyn PhysicsBackend>) -> Rig {
    let mut rig = Rig::new(simulation(LayoutConfig::default(), Some(backend)), 1);
    rig.push(bodies_frame(JOIN));
    rig.step(PlayerInput::IDLE);
    rig.reconcile();
    rig
}

fn physics_rig() -> (Rig, CallLog) {
    let calls = CallLog::default();
    let rig = rig_with(Box::new(Fake::new(calls.clone()).without_contacts()));
    (rig, calls)
}

fn transform_of(rig: &Rig, key: StableKey) -> Transform {
    *rig.world().get::<Transform>(key).expect("a body row")
}

/// The calls that are neither steps, snapshots nor restores: what the sync pushed.
fn pushed(calls: &[Call]) -> Vec<Call> {
    calls
        .iter()
        .filter(|call| !matches!(call, Call::Step { .. } | Call::Snapshot | Call::Restore))
        .cloned()
        .collect()
}

fn count(calls: &[Call], wanted: &Call) -> usize {
    calls.iter().filter(|call| *call == wanted).count()
}

#[test]
fn a_correction_restores_both_worlds_and_pushes_exactly_the_written_rows() {
    let (mut rig, calls) = physics_rig();
    rig.step_to(20, walking);
    let mut frame = StagedFrame::new(Tick(15));
    whole(&mut frame, body(5), &transform(3), &floating());
    whole(&mut frame, body(6), &transform(10), &floating());
    rig.push(frame);
    rig.step(walking(21));
    let _ = calls.take();
    let reconciled = rig.reconcile();
    assert_eq!(summaries(&reconciled).len(), 1);
    assert_eq!(reconciled.corrections[0].entities, vec![body(5)]);
    let during = calls.take();
    // One restore, of slot 15; a snapshot for the corrected slot and each re-simulated one.
    assert_eq!(count(&during, &Call::Restore), 1);
    assert_eq!(count(&during, &Call::Snapshot), 1 + 6);
    assert_eq!(during.iter().filter(|call| matches!(call, Call::Step { .. })).count(), 6);
    // What the sync pushed after the correction: the corrected body's rows (the five
    // columns `corrected` names, an equal value included, which the backend ignores),
    // nothing of the body the frame agreed with or of the rest.
    let pushed = pushed(&during);
    assert!(pushed.contains(&Call::SetTransform(body(5), transform(3))), "{pushed:?}");
    assert!(pushed.iter().all(|call| call.key() == Some(body(5))), "{pushed:?}");
    assert_eq!(transform_of(&rig, body(5)), transform(3));
    assert_eq!(transform_of(&rig, body(6)), transform(10));
}

#[test]
fn a_teleported_difference_is_not_a_mismatch_and_is_not_written() {
    let (mut rig, _calls) = physics_rig();
    rig.step_to(20, walking);
    // The server's `Teleported` alone differs from the client's, which has none: no fact.
    let mut frame = StagedFrame::new(Tick(13));
    whole(&mut frame, body(6), &transform(10), &floating());
    exact(&mut frame, body(6), &Teleported(Tick(12)));
    rig.push(frame);
    rig.step(walking(21));
    assert!(rig.reconcile().corrections.is_empty());
    assert_eq!(rig.world().get::<Teleported>(body(6)), None);

    let mut frame = StagedFrame::new(Tick(15));
    whole(&mut frame, body(5), &transform(3), &floating());
    exact(&mut frame, body(5), &Teleported(Tick(2)));
    rig.push(frame);
    rig.step(walking(22));
    let first = rig.reconcile();
    assert_eq!(first.corrections.len(), 1);
    assert_eq!(first.corrections[0].divergence.fields, 1, "the transform alone differed");
    // The placement the correction caused is a teleport on the client at 16, which the
    // server never made.
    assert_eq!(rig.world().get::<Teleported>(body(5)), Some(&Teleported(Tick(16))));
    let mut frame = StagedFrame::new(Tick(17));
    whole(&mut frame, body(5), &transform(3), &floating());
    exact(&mut frame, body(5), &Teleported(Tick(2)));
    rig.push(frame);
    rig.step(walking(23));
    let second = rig.reconcile();
    assert!(second.corrections.is_empty(), "{:?}", summaries(&second));
    // And a correction never writes it.
    assert_eq!(rig.world().get::<Teleported>(body(5)), Some(&Teleported(Tick(16))));
}

#[test]
fn a_dynamic_bodys_transform_within_the_tolerance_makes_no_correction_and_is_counted() {
    let (mut rig, calls) = physics_rig();
    rig.step_to(20, walking);
    let mut frame = StagedFrame::new(Tick(15));
    whole(&mut frame, body(5), &placed(0.0015, 0.0), &floating());
    whole(&mut frame, body(6), &transform(10), &floating());
    rig.push(frame);
    let mut frame = StagedFrame::new(Tick(16));
    whole(&mut frame, body(5), &placed(0.0, -0.001), &floating());
    rig.push(frame);
    rig.step(walking(21));
    let _ = calls.take();
    let reconciled = rig.reconcile();
    assert!(reconciled.corrections.is_empty(), "{:?}", summaries(&reconciled));
    assert_eq!(pushed(&calls.take()), vec![]);
    // Two facts absorbed, one translation field each; the larger difference kept.
    let absorbed = Absorbed { fields: 2, translation: bits(0.0015), ..Absorbed::default() };
    assert_eq!(rig.p().stats().absorbed, absorbed);
    assert_eq!(transform_of(&rig, body(5)), transform(0));
}

/// An equal substitution at the tick after an absorbed fact: slot 16 already ran the
/// substitute, so it is no reason to roll back, and the fact the tolerance absorbed at 15
/// stays absorbed, as without it; a rollback from 15 would have written it.
#[test]
fn an_equal_substitution_after_an_absorbed_fact_leaves_it_absorbed() {
    let (mut rig, calls) = physics_rig();
    rig.step_to(20, walking);
    let mut frame = StagedFrame::new(Tick(15));
    whole(&mut frame, body(5), &placed(0.0015, 0.0), &floating());
    rig.push(frame);
    let mut frame = StagedFrame::new(Tick(16));
    frame.substituted.insert(Tick(16));
    rig.push(frame);
    rig.step(walking(21));
    let hash = rig.hash();
    let _ = calls.take();
    let reconciled = rig.reconcile();
    assert!(reconciled.corrections.is_empty(), "{:?}", summaries(&reconciled));
    assert_eq!(reconciled.resimulated, 0);
    assert_eq!(pushed(&calls.take()), vec![]);
    assert_eq!(rig.hash(), hash);
    assert_eq!(transform_of(&rig, body(5)), transform(0));
    assert_eq!(rig.p().stats().substitutions, 1);
    let absorbed = Absorbed { fields: 1, translation: bits(0.0015), ..Absorbed::default() };
    assert_eq!(rig.p().stats().absorbed, absorbed);
}

#[test]
fn one_leaf_beyond_the_tolerance_rolls_back_and_writes_the_absorbed_facts_too() {
    let (mut rig, calls) = physics_rig();
    rig.step_to(20, walking);
    let mut frame = StagedFrame::new(Tick(15));
    whole(&mut frame, body(5), &placed(0.001, 0.0), &floating());
    whole(&mut frame, body(6), &placed(10.0, 0.003), &floating());
    rig.push(frame);
    rig.step(walking(21));
    let _ = calls.take();
    let reconciled = rig.reconcile();
    // The body beyond the tolerance alone differed, in one field; both were written.
    assert_eq!(summaries(&reconciled).len(), 1);
    let correction = &reconciled.corrections[0];
    assert_eq!((correction.tick, correction.divergence.entities), (Tick(15), 1));
    assert_eq!(correction.divergence.fields, 1);
    assert_eq!(correction.entities, vec![body(5), body(6)]);
    let pushed = pushed(&calls.take());
    assert!(pushed.contains(&Call::SetTransform(body(5), placed(0.001, 0.0))), "{pushed:?}");
    assert!(pushed.contains(&Call::SetTransform(body(6), placed(10.0, 0.003))), "{pushed:?}");
    assert_eq!(transform_of(&rig, body(5)), placed(0.001, 0.0));
    assert_eq!(transform_of(&rig, body(6)), placed(10.0, 0.003));
    // Counted once, at the comparison before the rollback.
    let absorbed = Absorbed { fields: 1, translation: bits(0.001), ..Absorbed::default() };
    assert_eq!(rig.p().stats().absorbed, absorbed);
}

#[test]
fn a_kinematic_or_fixed_bodys_rows_agree_by_bytes_only() {
    let (mut rig, _calls) = physics_rig();
    rig.world_mut().insert(body(5), RigidBody::kinematic()).unwrap();
    rig.world_mut().insert(body(6), RigidBody::fixed()).unwrap();
    rig.step_to(20, walking);
    let mut frame = StagedFrame::new(Tick(15));
    whole(&mut frame, body(5), &placed(0.001, 0.0), &RigidBody::kinematic());
    whole(&mut frame, body(6), &placed(10.0, 0.001), &RigidBody::fixed());
    rig.push(frame);
    rig.step(walking(21));
    let reconciled = rig.reconcile();
    assert_eq!(summaries(&reconciled).len(), 1);
    assert_eq!(reconciled.corrections[0].entities, vec![body(5), body(6)]);
    assert_eq!(reconciled.corrections[0].divergence.fields, 2);
    assert_eq!(rig.p().stats().absorbed, Absorbed::default());
}

#[test]
fn a_body_dynamic_at_the_tick_before_and_kinematic_at_its_tick_takes_the_tolerance() {
    let (mut rig, _calls) = physics_rig();
    rig.step_to(14, walking);
    // Slot 14 holds it dynamic; 15 and later kinematic.
    rig.world_mut().insert(body(5), RigidBody::kinematic()).unwrap();
    rig.step_to(20, walking);
    let mut frame = StagedFrame::new(Tick(15));
    whole(&mut frame, body(5), &placed(0.001, 0.0), &RigidBody::kinematic());
    rig.push(frame);
    // Kinematic at 15 and 16: by bytes.
    let mut frame = StagedFrame::new(Tick(16));
    whole(&mut frame, body(5), &placed(0.001, 0.0), &RigidBody::kinematic());
    rig.push(frame);
    rig.step(walking(21));
    let reconciled = rig.reconcile();
    assert_eq!(summaries(&reconciled).len(), 1);
    assert_eq!(reconciled.corrections[0].tick, Tick(16));
    let absorbed = Absorbed { fields: 1, translation: bits(0.001), ..Absorbed::default() };
    assert_eq!(rig.p().stats().absorbed, absorbed);
}

#[test]
fn a_body_with_no_slot_before_its_tick_is_judged_at_its_tick_alone() {
    let (mut rig, _calls) = physics_rig();
    rig.step_to(14, walking);
    // Slot 11 is the ring's restart: there is no slot 10.
    assert_eq!(rig.p().ring().oldest(), Some(Tick(11)));
    let mut frame = StagedFrame::new(Tick(11));
    whole(&mut frame, body(5), &placed(0.001, 0.0), &floating());
    // A kinematic body the record holds dynamic: the frame's type at 11 alone decides, so
    // by bytes.
    whole(&mut frame, body(6), &placed(10.0, 0.001), &RigidBody::kinematic());
    rig.push(frame);
    rig.step(walking(15));
    let reconciled = rig.reconcile();
    assert_eq!(summaries(&reconciled).len(), 1);
    assert_eq!(reconciled.corrections[0].tick, Tick(11));
    assert_eq!(reconciled.corrections[0].entities, vec![body(5), body(6)]);
    // The second body's transform and two fields of its `RigidBody` (the type, and the
    // gravity scale `floating` zeroed) differ.
    assert_eq!(
        reconciled.corrections[0].divergence,
        lactose_predict::Divergence { entities: 1, fields: 3 }
    );
    let absorbed = Absorbed { fields: 1, translation: bits(0.001), ..Absorbed::default() };
    assert_eq!(rig.p().stats().absorbed, absorbed);
}

#[test]
fn a_nan_leaf_is_never_within_the_tolerance() {
    let (mut rig, _calls) = physics_rig();
    rig.step_to(20, walking);
    let nan = Transform::at(Vec3::new(Scalar::NAN, Scalar::ZERO, Scalar::ZERO));
    let mut frame = StagedFrame::new(Tick(15));
    whole(&mut frame, body(5), &nan, &floating());
    rig.push(frame);
    rig.step(walking(21));
    let reconciled = rig.reconcile();
    assert_eq!(summaries(&reconciled).len(), 1);
    assert_eq!(rig.p().stats().absorbed, Absorbed::default());
}

#[test]
fn a_proxy_is_swept_along_the_rows_the_hook_writes() {
    let (mut rig, calls) = physics_rig();
    rig.step_to(12, walking);
    let _ = calls.take();
    let mut frame = StagedFrame::new(Tick(12));
    dequantised(&mut frame, body(7), &transform(-8));
    rig.push(frame);
    rig.step(walking(13));
    let during = calls.take();
    assert_eq!(pushed(&during), vec![Call::SetTransform(body(7), transform(-8))]);
    assert_eq!(transform_of(&rig, body(7)), transform(-8));
    assert!(rig.reconcile().corrections.is_empty());
}

/// A take whose backend refuses its copy (as the Rapier backend refuses a shape it did not
/// build) is taken without its physics and counted (D122, D143).
#[test]
fn a_slot_without_physics_restores_the_world_alone_and_is_counted() {
    let calls = CallLog::default();
    let fail = Arc::new(Mutex::new(false));
    let flaky = Flaky { inner: Fake::new(calls.clone()).without_contacts(), fail: fail.clone() };
    let mut rig = rig_with(Box::new(flaky));
    rig.step_to(13, walking);
    *fail.lock().unwrap() = true;
    rig.step(walking(14));
    *fail.lock().unwrap() = false;
    rig.step_to(20, walking);
    assert_eq!(rig.p().stats().slots_without_physics, 1);
    let ring = rig.p().ring();
    assert_eq!(ring.slot_bytes(Tick(14)).unwrap().physics, 0);
    assert!(ring.slot_bytes(Tick(15)).unwrap().physics > 0);

    let mut frame = StagedFrame::new(Tick(14));
    whole(&mut frame, body(5), &transform(4), &floating());
    rig.push(frame);
    rig.step(walking(21));
    let _ = calls.take();
    let reconciled = rig.reconcile();
    assert_eq!(reconciled.corrections[0].tick, Tick(14));
    let during = calls.take();
    assert_eq!(count(&during, &Call::Restore), 0);
    // The re-take of 14 keeps no physics part; the re-simulated slots have theirs.
    let ring = rig.p().ring();
    assert_eq!(ring.slot_bytes(Tick(14)).unwrap().physics, 0);
    assert!(ring.slot_bytes(Tick(15)).unwrap().physics > 0);
    assert_eq!(rig.p().stats().slots_without_physics, 1);
    assert_eq!(transform_of(&rig, body(5)), transform(4));
}

// ---- A region's collision in a rollback (D174) ----

/// The test builder, counting the structures it builds.
struct Counting(Arc<AtomicUsize>);

impl MeshBuilder for Counting {
    fn build(&self, source: MeshSource) -> lactose_core::Result<Arc<dyn BuiltMesh>> {
        // Relaxed, as every read of the count: it publishes no other memory, and the tests
        // load on the thread that reads it.
        self.0.fetch_add(1, Ordering::Relaxed);
        Listed.build(source)
    }
}

/// A flat square of side eight at height `y` from the origin, encoded and loaded through a
/// loader over `builder` as a store loads it, under `collision_asset(OTHER_REGION)` at
/// version `bits`.
fn collision(builder: &Arc<AtomicUsize>, bits: u64, y: i32) -> UntypedHandle {
    let corner =
        |x: i32, z: i32| Vec3::new(Scalar::from_i32(x), Scalar::from_i32(y), Scalar::from_i32(z));
    let source = MeshSource {
        vertices: vec![corner(0, 0), corner(8, 0), corner(0, 8), corner(8, 8)],
        triangles: vec![[0, 3, 1], [0, 2, 3]],
        surface: MeshSurface::default(),
    };
    let mut bytes = Vec::new();
    source.encode(&mut bytes).unwrap();
    let loader = CollisionMeshLoader::new(Box::new(Counting(Arc::clone(builder))));
    let loaded = loader.load(&bytes, &[]).unwrap();
    let id = collision_asset(OTHER_REGION).id();
    UntypedHandle::new(id, AssetVersion::from_bits(bits).unwrap(), loaded)
}

/// `OTHER_REGION`'s table reading `handle`.
fn reading(handle: &UntypedHandle) -> PinnedTable {
    let mut versions = VersionTable::new();
    versions.set(handle.id(), handle.version());
    PinnedTable::from_handles(versions, vec![handle.clone()]).unwrap()
}

/// One predicted tick with [`looking`]'s sample, installing `table` for `OTHER_REGION` if
/// `Some` and unloading it if `unload`.
fn step_collision(rig: &mut Rig, table: Option<PinnedTable>, unload: bool) {
    let next = Tick(rig.tick().0 + 1);
    let mut input = TickInput::default();
    input.inputs.insert(PLAYER, looking(next.0).to_player_sample(next));
    if let Some(table) = table {
        input.assets.insert(OTHER_REGION, table);
    }
    if unload {
        input.unloaded.insert(OTHER_REGION);
    }
    rig.try_step_with(input).expect("the step");
}

fn physics(rig: &Rig) -> &Physics {
    rig.world().service::<Physics>().expect("the physics service")
}

fn mesh_of(handle: &UntypedHandle) -> AssetHandle<CollisionMesh> {
    handle.clone().downcast().unwrap()
}

/// The bind and unbind calls in `calls`.
fn collision_calls(calls: &[Call]) -> Vec<Call> {
    calls
        .iter()
        .filter(|call| matches!(call, Call::BindCollision { .. } | Call::UnbindCollision(_)))
        .cloned()
        .collect()
}

/// How many of the ring's slots were taken at a tick in `ticks`: each holds, in its
/// backend copy, the structure the solver had bound then.
fn slots_in(rig: &Rig, ticks: std::ops::RangeInclusive<u32>) -> usize {
    let ring = rig.p().ring();
    ticks.filter(|&tick| ring.slot_bytes(Tick(tick)).is_some()).count()
}

/// A rollback restores what the slot held, across a region's unload and its collision's
/// reload, with no bind, no table read and no build: the restore is the world's then the
/// physics', the re-simulated ticks bind and unbind exactly as the first run's did, the
/// builder is called no more, each mesh is held by the asset and the slots taken while it
/// was bound and by nothing else, and the re-simulated world is the first run's.
#[test]
fn a_rollback_over_a_region_collision_restores_no_mesh() {
    let builds = Arc::new(AtomicUsize::new(0));
    let first = collision(&builds, 1, 0);
    let second = collision(&builds, 2, 1);
    let built = builds.load(Ordering::Relaxed);
    assert_eq!(built, 2);
    let (mut rig, calls) = physics_rig();
    assert_eq!(rig.tick(), Tick(11));

    // Bound at 12, reloaded at 14, its region unloaded at 17.
    step_collision(&mut rig, Some(reading(&first)), false);
    assert_eq!(physics(&rig).collision(OTHER_REGION).unwrap().mesh.version, first.version());
    step_collision(&mut rig, None, false);
    let _ = calls.take();
    step_collision(&mut rig, Some(reading(&second)), false);
    assert_eq!(physics(&rig).collision(OTHER_REGION).unwrap().mesh.version, second.version());
    step_collision(&mut rig, None, false);
    step_collision(&mut rig, None, false);
    step_collision(&mut rig, None, true);
    assert_eq!(physics(&rig).collision(OTHER_REGION), None);
    step_collision(&mut rig, None, false);
    step_collision(&mut rig, None, false);
    step_collision(&mut rig, None, false);
    assert_eq!(rig.tick(), Tick(20));
    let straight = collision_calls(&calls.take());
    let key = collision_key(OTHER_REGION);
    assert_eq!(straight.len(), 3, "{straight:?}");
    assert!(matches!(straight[2], Call::UnbindCollision(k) if k == key));
    let holders_of = |rig: &Rig| {
        let [first, second] = [&first, &second].map(|handle| holders(&mesh_of(handle)));
        let expected = [1 + slots_in(rig, 12..=13), 1 + slots_in(rig, 14..=16)];
        ([first, second], expected)
    };
    let (held, expected) = holders_of(&rig);
    assert_eq!(held, expected, "before the rollback");
    assert!(expected.iter().all(|&slots| slots > 1), "the ring holds the slots: {expected:?}");

    // A substitution of 14, in a frame the next step pops, rolls back to the slot of 13,
    // which held the first version bound and the region loaded.
    let mut frame = StagedFrame::new(Tick(15));
    frame.substituted.insert(Tick(14));
    rig.push(frame);
    step_collision(&mut rig, None, false);
    let _ = calls.take();
    let hash = rig.hash();
    let reconciled = rig.reconcile();
    assert_eq!(summaries(&reconciled)[0].0, Tick(13), "{:?}", summaries(&reconciled));
    let during = calls.take();
    assert_eq!(during.first(), Some(&Call::Restore));
    assert_eq!(count(&during, &Call::Restore), 1);
    assert_eq!(collision_calls(&during), straight, "the re-simulation's binds are the run's");
    assert_eq!(rig.tick(), Tick(21));
    assert_eq!(rig.hash(), hash, "the re-simulated world equals the straight run");
    assert_eq!(physics(&rig).collision(OTHER_REGION), None);
    assert_eq!(builds.load(Ordering::Relaxed), built, "a rollback builds nothing");
    let (held, expected) = holders_of(&rig);
    assert_eq!(held, expected, "after the rollback");
}

/// `Flaky` wraps the test backend and forwards `bind_collision`, `unbind_collision`, `copy`
/// and `restore_copy`: through it a region's collision is bound, not refused, a slot's copy
/// carries it, and a rollback across its region's unload restores it bound from the slot,
/// found by a query under its key, and the re-simulation unbinds it again and binds nothing.
#[test]
fn a_wrapped_backend_binds_a_region_collision_and_rolls_it_back() {
    let builds = Arc::new(AtomicUsize::new(0));
    let floor = collision(&builds, 1, 0);
    let calls = CallLog::default();
    let fail = Arc::new(Mutex::new(false));
    let flaky = Flaky { inner: Fake::new(calls.clone()).without_contacts(), fail };
    let mut rig = rig_with(Box::new(flaky));
    step_collision(&mut rig, Some(reading(&floor)), false);
    let key = collision_key(OTHER_REGION);
    let bound = physics(&rig).collision(OTHER_REGION).expect("bound through the wrapper");
    assert_eq!((bound.key, bound.mesh.version), (key, floor.version()));
    assert_eq!(physics(&rig).collision_stats().refusals, 0);
    assert_eq!(collision_calls(&calls.take()).len(), 1);
    rig.step_to(15, looking);
    // The asset, the solver and the slots of 12 to 15.
    assert_eq!(holders(&mesh_of(&floor)), 2 + slots_in(&rig, 12..=15));
    let down = Ray::new(
        Vec3::new(Scalar::ONE, Scalar::from_i32(5), Scalar::ONE),
        -Vec3::Y,
        Scalar::from_i32(10),
    );
    let hit = physics(&rig).cast_ray(&down, &QueryFilter::ALL).expect("the floor");
    assert_eq!((hit.body, hit.distance), (key, Scalar::from_i32(5)));

    // Its region unloaded at 16: the solver lets go of it.
    step_collision(&mut rig, None, true);
    step_collision(&mut rig, None, false);
    assert_eq!(physics(&rig).collision(OTHER_REGION), None);
    assert_eq!(physics(&rig).cast_ray(&down, &QueryFilter::ALL), None);
    let unbound = collision_calls(&calls.take());
    assert_eq!(unbound, [Call::UnbindCollision(key)]);
    assert_eq!(holders(&mesh_of(&floor)), 1 + slots_in(&rig, 12..=15));

    // A substitution of 13 rolls back to the slot of 12, before the unload, which held it
    // bound: the wrapper's copy carries it across the unload, where the fake's bytes alone
    // would be refused.
    let mut frame = StagedFrame::new(Tick(14));
    frame.substituted.insert(Tick(13));
    rig.push(frame);
    step_collision(&mut rig, None, false);
    let _ = calls.take();
    let hash = rig.hash();
    let reconciled = rig.reconcile();
    assert_eq!(summaries(&reconciled)[0].0, Tick(12), "{:?}", summaries(&reconciled));
    let during = calls.take();
    assert_eq!(during.first(), Some(&Call::Restore));
    assert_eq!(count(&during, &Call::Restore), 1);
    assert_eq!(collision_calls(&during), unbound, "restored bound: unbound again, never bound");
    assert_eq!(rig.tick(), Tick(18));
    assert_eq!(rig.hash(), hash);
    assert_eq!(physics(&rig).collision(OTHER_REGION), None);
    assert_eq!(holders(&mesh_of(&floor)), 1 + slots_in(&rig, 12..=15));
    assert_eq!(builds.load(Ordering::Relaxed), 1);
}
