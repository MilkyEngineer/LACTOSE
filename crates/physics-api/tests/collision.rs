//! A region's collision (`README.md`, "A region's collision"; D174).
//!
//! The cooked form, the mesh rules and the asset's queries, through the conformance cases
//! over the test builder (`common::fake::Listed`); when the sync binds and unbinds, on the
//! call log; the budget, the refusals by kind and how they are counted; a row under a
//! bound collision's key; a backend that binds no mesh ([`Bare`]), which says so; the
//! default budget, which bounds nothing; and a region's three names.

#![forbid(unsafe_code)]

use std::sync::Arc;

use crate::common;

use common::fake::{Call, CallLog, Fake, Listed};
use common::*;
use lactose_asset_api::{Asset, AssetId, AssetKind, AssetVersion, Loader, UntypedHandle};
use lactose_core::{ErrorKind, Result, StableKey};
use lactose_ecs::{RegionConfig, RegionMode, WorldKind};
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::conformance::{holders, mesh_queries, mesh_validity, terrain};
use lactose_physics_api::{
    BodyDesc, BodyHandle, BuiltMesh, Collider, CollisionGroups, CollisionMesh, CollisionMeshLoader,
    CollisionRefusal, CollisionStats, Joint, JointHandle, MeshBuilder, MeshHit, MeshSource,
    MeshSurface, MeshVersion, PhysicsBackend, PhysicsConfig, QueryFilter, Ray, RayHit, RigidBody,
    Shape, ShapeHit, StepInput, StepOutput, Transform, Velocity, collision_asset, collision_key,
    collision_name,
};

/// A built structure that answers nothing: what a test hands a backend that must refuse it
/// before it looks.
struct Inert;

impl BuiltMesh for Inert {
    fn cast_ray(&self, _ray: &Ray) -> Option<MeshHit> {
        None
    }

    fn cast_sphere(
        &self,
        _center: Vec3,
        _radius: Scalar,
        _direction: Vec3,
        _max_distance: Scalar,
    ) -> Option<MeshHit> {
        None
    }

    fn structure_hash(&self) -> u64 {
        0
    }
}

/// A builder whose structures the test backend did not make, so it refuses to bind them.
struct Foreign;

impl MeshBuilder for Foreign {
    fn build(&self, _source: MeshSource) -> Result<Arc<dyn BuiltMesh>> {
        Ok(Arc::new(Inert))
    }
}

fn reference() -> MeshVersion {
    MeshVersion {
        asset: collision_asset(REGION).id(),
        version: AssetVersion::from_bits(1).expect("one is a version"),
    }
}

/// A backend that implements what the trait requires and nothing more, over the test
/// backend: neither `bind_collision` nor `unbind_collision`, so the provided bodies answer
/// for it. It is also the wrapper that forwards neither (`README.md`, "A region's
/// collision", the wrapper rule), and it stays bare when the fake inside comes to bind
/// meshes: no call of either method reaches the fake.
struct Bare(Fake);

impl PhysicsBackend for Bare {
    fn create_body(&mut self, key: StableKey, desc: &BodyDesc<'_>) -> Result<BodyHandle> {
        self.0.create_body(key, desc)
    }
    fn remove_body(&mut self, key: StableKey) {
        self.0.remove_body(key);
    }
    fn set_body(&mut self, key: StableKey, body: Option<&RigidBody>) {
        self.0.set_body(key, body);
    }
    fn set_collider(&mut self, key: StableKey, collider: Option<&Collider>) {
        self.0.set_collider(key, collider);
    }
    fn set_transform(&mut self, key: StableKey, transform: &Transform) {
        self.0.set_transform(key, transform);
    }
    fn set_velocity(&mut self, key: StableKey, velocity: &Velocity) {
        self.0.set_velocity(key, velocity);
    }
    fn set_frozen(&mut self, key: StableKey, frozen: bool) {
        self.0.set_frozen(key, frozen);
    }
    fn create_joint(
        &mut self,
        key: StableKey,
        joint: &Joint,
        body_a: StableKey,
        body_b: StableKey,
    ) -> Result<JointHandle> {
        self.0.create_joint(key, joint, body_a, body_b)
    }
    fn remove_joint(&mut self, key: StableKey) {
        self.0.remove_joint(key);
    }
    fn step(&mut self, input: &StepInput<'_>, output: &mut StepOutput) {
        self.0.step(input, output);
    }
    fn identity(&self) -> String {
        self.0.identity()
    }
    fn snapshot(&self, out: &mut Vec<u8>) -> Result<()> {
        self.0.snapshot(out)
    }
    fn restore(&mut self, bytes: &[u8]) -> Result<()> {
        self.0.restore(bytes)
    }
    fn cast_ray(&self, ray: &Ray, filter: &QueryFilter) -> Option<RayHit> {
        self.0.cast_ray(ray, filter)
    }
    fn cast_shape(
        &self,
        shape: &Shape,
        pose: &Transform,
        direction: Vec3,
        max_distance: Scalar,
        filter: &QueryFilter,
    ) -> Option<ShapeHit> {
        self.0.cast_shape(shape, pose, direction, max_distance, filter)
    }
    fn overlap(
        &self,
        shape: &Shape,
        pose: &Transform,
        filter: &QueryFilter,
        hits: &mut Vec<StableKey>,
    ) {
        self.0.overlap(shape, pose, filter, hits);
    }
}

#[test]
fn a_backend_that_binds_no_mesh_refuses_the_bind_and_ignores_the_unbind() {
    let calls = CallLog::default();
    let mut bare = Bare(Fake::new(calls.clone()));
    let mesh: Arc<dyn BuiltMesh> = Arc::new(Inert);
    let mut before = Vec::new();
    bare.snapshot(&mut before).unwrap();
    let logged = calls.len();

    let refused = bare
        .bind_collision(collision_key(REGION), reference(), MeshSurface::default(), &mesh)
        .expect_err("the provided body binds no mesh");
    assert_eq!(refused.kind(), ErrorKind::Unsupported);
    bare.unbind_collision(collision_key(REGION));
    // Neither call reached the backend inside, and the world is as it was.
    assert_eq!(calls.len(), logged);
    let mut after = Vec::new();
    bare.snapshot(&mut after).unwrap();
    assert_eq!(after, before);
    assert!(bare.cast_ray(&down(), &QueryFilter::default()).is_none());
    // Nothing was kept: the caller's was the only reference.
    let kept = Arc::downgrade(&mesh);
    drop(mesh);
    assert!(kept.upgrade().is_none());
}

fn down() -> Ray {
    Ray {
        origin: Vec3::new(Scalar::ONE, Scalar::from_f64(10.0), Scalar::ONE),
        direction: Vec3::new(Scalar::ZERO, Scalar::from_f64(-1.0), Scalar::ZERO),
        max_distance: Scalar::from_f64(100.0),
    }
}

#[test]
fn the_default_budget_bounds_no_mesh() {
    assert_eq!(PhysicsConfig::default().region_collision_bytes, u64::MAX);
}

#[test]
fn a_region_names_its_collision_and_no_entity_shares_the_key() {
    assert_eq!(collision_name(REGION), "regions/0000000000000001.collision");
    assert_eq!(collision_asset(REGION).id(), AssetId::from_name(&collision_name(REGION)));
    assert_ne!(collision_asset(REGION).id(), collision_asset(OTHER_REGION).id());
    let StableKey::Net(net) = collision_key(REGION) else {
        panic!("a region's collision key is a network key");
    };
    assert!(net.is_cooked());
    assert_ne!(collision_key(REGION), collision_key(OTHER_REGION));
    // The keys the tests' entities take are not cooked, so none is a collision's.
    assert_ne!(collision_key(REGION), key(1));
}

#[test]
fn the_cooked_form_is_the_stated_bytes() {
    let s = |value: f64| Scalar::from_f64(value);
    let source = MeshSource {
        vertices: vec![v(0, 0, 0), v(1, 0, 0), v(0, 0, 1), Vec3::new(s(2.5), s(-1.0), s(3.0))],
        triangles: vec![[0, 2, 1], [1, 2, 3]],
        surface: MeshSurface {
            friction: s(0.25),
            restitution: s(0.75),
            groups: CollisionGroups::new(3, 5),
        },
    };
    // Written from `README.md`'s statement: little-endian, each field at its width, in
    // order, with no padding.
    let mut stated = Vec::new();
    stated.extend_from_slice(&1u32.to_le_bytes());
    stated.extend_from_slice(&(Scalar::BYTES as u32).to_le_bytes());
    stated.extend_from_slice(&s(0.25).to_canonical_bits().to_le_bytes());
    stated.extend_from_slice(&s(0.75).to_canonical_bits().to_le_bytes());
    stated.extend_from_slice(&3u32.to_le_bytes());
    stated.extend_from_slice(&5u32.to_le_bytes());
    stated.extend_from_slice(&4u32.to_le_bytes());
    for vertex in &source.vertices {
        for component in [vertex.x, vertex.y, vertex.z] {
            stated.extend_from_slice(&component.to_canonical_bits().to_le_bytes());
        }
    }
    stated.extend_from_slice(&2u32.to_le_bytes());
    for index in [0u32, 2, 1, 1, 2, 3] {
        stated.extend_from_slice(&index.to_le_bytes());
    }
    // Appended to what the buffer holds.
    let mut bytes = vec![9];
    source.encode(&mut bytes).unwrap();
    assert_eq!(bytes[1..], stated[..]);
    assert_eq!(stated.len(), 24 + 2 * Scalar::BYTES + 3 * Scalar::BYTES * 4 + 12 * 2);
    assert_eq!(MeshSource::decode(&stated).unwrap(), source);
}

#[test]
fn the_loader_holds_the_mesh_rules() {
    mesh_validity(Box::new(Listed)).unwrap();
}

#[test]
fn a_mesh_answers_the_listed_queries() {
    let mesh = terrain(Box::new(Listed)).unwrap();
    let first = mesh_queries(&mesh, 0).unwrap();
    // Asking changes nothing, in whatever order: the structure holds no cache and no
    // scratch space.
    assert_eq!(mesh_queries(&mesh, 0).unwrap(), first);
    assert_eq!(mesh_queries(&mesh, 7).unwrap(), first);
    assert_eq!(holders(&mesh), 1);
    // Built again, the same structure.
    assert_eq!(terrain(Box::new(Listed)).unwrap().structure_hash(), mesh.structure_hash());
}

/// A harness with `OTHER_REGION` created beside `REGION` and a body held, so no pass of
/// these tests empties the solver.
fn two_regions(options: Options) -> Harness {
    let mut h = options.build();
    let other = RegionConfig { id: OTHER_REGION, seed: 2, mode: RegionMode::Simulated };
    h.world_mut().create_region(other).unwrap();
    h.spawn_body(key(1), at(0, 5, 0));
    h
}

#[test]
fn a_collision_is_bound_while_its_region_is_loaded_and_its_table_reads_it() {
    let mut h = two_regions(Options::new(WorldKind::Server));
    let (ours, theirs) = (mesh(REGION, 1, &square(4, 0)), mesh(OTHER_REGION, 1, &square(4, 0)));
    let mut all = h.calls.take();

    // Both arrive at tick one: bound in ascending region order before any row is read.
    // The solver held no body when the pass bound them, so the setup bytes are restored
    // and both bound again, then the body is created.
    h = h.run_with(tables([
        (OTHER_REGION, table(std::slice::from_ref(&theirs))),
        (REGION, table(std::slice::from_ref(&ours))),
    ]));
    let calls = h.calls.take();
    let synced = sync_calls(&calls);
    let (one, two) = (bind(REGION, &ours), bind(OTHER_REGION, &theirs));
    assert_eq!(synced[..5], [one.clone(), two.clone(), Call::Restore, one.clone(), two.clone()]);
    assert!(matches!(synced[5], Call::CreateBody { key: body, .. } if body == key(1)));
    assert_eq!(h.physics().collision(REGION).map(|bound| bound.mesh), Some(mesh_version(&ours)));
    all.extend(calls);

    // A frozen region keeps its collision; nothing is called for it.
    h.world_mut().set_region_mode(REGION, RegionMode::Frozen).unwrap();
    h = h.run(2);
    let calls = h.calls.take();
    assert_eq!(collision_calls(&calls), []);
    assert!(h.physics().collision(REGION).is_some());
    all.extend(calls);

    // A table that does not name it: unbound, and no refusal.
    h = h.run_with(tables([(REGION, table(&[]))]));
    let calls = h.calls.take();
    assert_eq!(collision_calls(&calls), [Call::UnbindCollision(collision_key(REGION))]);
    assert_eq!(h.physics().collision(REGION), None);
    assert_eq!(h.physics().collision_refusal(REGION), None);
    all.extend(calls);

    // The region unloaded: unbound.
    h = h.run_with(frame([OTHER_REGION], []));
    let calls = h.calls.take();
    assert_eq!(collision_calls(&calls), [Call::UnbindCollision(collision_key(OTHER_REGION))]);
    assert_eq!(h.physics().collision_stats(), CollisionStats::default());
    all.extend(calls);

    // Named again: bound again, and the solver holds a body, so nothing is restored.
    h = h.run_with(tables([(REGION, table(std::slice::from_ref(&ours)))]));
    let calls = h.calls.take();
    assert_eq!(collision_calls(&calls), [one]);
    assert!(!calls.contains(&Call::Restore));
    all.extend(calls);

    // No body call was made for either key.
    for region in [REGION, OTHER_REGION] {
        let collision = collision_key(region);
        assert!(
            all.iter()
                .filter(|call| call.key() == Some(collision))
                .all(|call| matches!(call, Call::BindCollision { .. } | Call::UnbindCollision(_)))
        );
    }
}

#[test]
fn a_reload_unbinds_the_old_version_and_binds_the_new_in_one_sync() {
    let mut h = two_regions(Options::new(WorldKind::Server));
    let (first, second) = (mesh(REGION, 1, &square(4, 0)), mesh(REGION, 2, &square(4, 1)));
    h = h.run_with(tables([(REGION, table(std::slice::from_ref(&first)))])).run(1);
    h.calls.take();
    h = h.run_with(tables([(REGION, table(std::slice::from_ref(&second)))]));
    let synced = sync_calls(&h.calls.take());
    // The unbind straight before the bind, both in the one sync.
    let unbind = Call::UnbindCollision(collision_key(REGION));
    assert_eq!(collision_calls(&synced), [unbind.clone(), bind(REGION, &second)]);
    let at = synced.iter().position(|call| *call == unbind).unwrap();
    assert_eq!(synced[at + 1], bind(REGION, &second));
    assert_eq!(h.physics().collision(REGION).map(|bound| bound.mesh), Some(mesh_version(&second)));
    // The solver let the first version go.
    assert_eq!((holders(&typed(&first)), holders(&typed(&second))), (1, 2));
}

#[test]
fn a_mesh_over_the_budget_is_refused_and_counted_once() {
    let floor = mesh(REGION, 1, &square(4, 0));
    let length = typed(&floor).cooked_len();
    assert_eq!(length, (24 + 2 * Scalar::BYTES + 3 * Scalar::BYTES * 4 + 12 * 2) as u64);
    let run = |budget: u64| {
        let mut options = Options::new(WorldKind::Server);
        options.config.region_collision_bytes = budget;
        // The body is in the solver first, so the bind is not followed by a fresh solver.
        let mut h = two_regions(options).run(1);
        h.calls.take();
        h = h.run_with(tables([(REGION, table(std::slice::from_ref(&floor)))])).run(3);
        let calls = h.calls.take();
        (h, calls)
    };

    let (h, calls) = run(length - 1);
    let refusal = CollisionRefusal::OverBudget { cooked_len: length, budget: length - 1 };
    assert_eq!(h.physics().collision_refusal(REGION), Some(refusal));
    assert_eq!(h.physics().collision(REGION), None);
    assert_eq!(collision_calls(&calls), []);
    let refused = CollisionStats { refused: 1, refusals: 1, ..CollisionStats::default() };
    assert_eq!(h.physics().collision_stats(), refused);

    // One byte more: the same mesh is bound.
    let (h, calls) = run(length);
    assert_eq!(collision_calls(&calls), [bind(REGION, &floor)]);
    assert_eq!(h.physics().collision_refusal(REGION), None);
    let bound = CollisionStats { bound: 1, cooked_bytes: length, largest: length, ..refused };
    assert_eq!(h.physics().collision_stats(), CollisionStats { refused: 0, refusals: 0, ..bound });
}

/// An asset of another kind than a collision mesh.
struct Note;

impl Asset for Note {
    const KIND: AssetKind = AssetKind::from_name("test::note");
    const FORMAT_VERSION: u32 = 1;
}

/// `square(4, 0)` loaded over the [`Foreign`] builder, under region one's name at `bits`.
fn foreign(bits: u64) -> UntypedHandle {
    let mut bytes = Vec::new();
    square(4, 0).encode(&mut bytes).unwrap();
    let loaded = CollisionMeshLoader::new(Box::new(Foreign)).load(&bytes, &[]).unwrap();
    UntypedHandle::new(collision_asset(REGION).id(), version(bits), loaded)
}

#[test]
fn a_collision_that_cannot_be_read_or_bound_is_refused_by_kind() {
    let id = collision_asset(REGION).id();
    // The typed read fails: an entry published from the index, with no loader registered,
    // and an asset of another kind under the name.
    let unreadable = [
        (UntypedHandle::from_index(id, version(1), CollisionMesh::KIND), ErrorKind::Unsupported),
        (UntypedHandle::new(id, version(1), Note), ErrorKind::InvalidData),
    ];
    for (handle, kind) in unreadable {
        let mut h = two_regions(Options::new(WorldKind::Server));
        h = h.run_with(tables([(REGION, table(&[handle]))])).run(2);
        let refusal = CollisionRefusal::Unreadable(kind);
        assert_eq!(h.physics().collision_refusal(REGION), Some(refusal));
        assert_eq!(collision_calls(&h.calls.take()), []);
        let stats = CollisionStats { refused: 1, refusals: 1, ..CollisionStats::default() };
        assert_eq!(h.physics().collision_stats(), stats);
    }

    // A backend that binds no mesh.
    let calls = CallLog::default();
    let bare = Box::new(Bare(Fake::new(calls.clone())));
    let mut h = Options::new(WorldKind::Server).build_with(bare, calls);
    h.spawn_body(key(1), at(0, 5, 0));
    h = h.run_with(tables([(REGION, table(&[mesh(REGION, 1, &square(4, 0))]))])).run(2);
    let refusal = CollisionRefusal::Backend(ErrorKind::Unsupported);
    assert_eq!(h.physics().collision_refusal(REGION), Some(refusal));
    assert_eq!(h.physics().collision_stats().refusals, 1);

    // A structure the backend did not build: asked once while the table reads the version,
    // again when the version changes, and the same refusal is not counted again.
    let mut h = two_regions(Options::new(WorldKind::Server));
    let first = foreign(1);
    h = h.run_with(tables([(REGION, table(std::slice::from_ref(&first)))])).run(3);
    assert_eq!(collision_calls(&h.calls.take()), [bind(REGION, &first)]);
    let refusal = CollisionRefusal::Backend(ErrorKind::InvalidData);
    assert_eq!(h.physics().collision_refusal(REGION), Some(refusal));
    let second = foreign(2);
    h = h.run_with(tables([(REGION, table(std::slice::from_ref(&second)))])).run(3);
    assert_eq!(collision_calls(&h.calls.take()), [bind(REGION, &second)]);
    assert_eq!(h.physics().collision_refusal(REGION), Some(refusal));
    assert_eq!(h.physics().collision_stats().refusals, 1);

    // Another refusal is a new value, counted; an unloaded region holds none, and the
    // count stays.
    let index_only = UntypedHandle::from_index(id, version(3), CollisionMesh::KIND);
    h = h.run_with(tables([(REGION, table(&[index_only]))]));
    let refusal = CollisionRefusal::Unreadable(ErrorKind::Unsupported);
    assert_eq!(h.physics().collision_refusal(REGION), Some(refusal));
    assert_eq!(h.physics().collision_stats().refusals, 2);
    h = h.run_with(frame([REGION], []));
    assert_eq!(h.physics().collision_refusal(REGION), None);
    let stats = CollisionStats { refusals: 2, ..CollisionStats::default() };
    assert_eq!(h.physics().collision_stats(), stats);
}

#[test]
fn a_row_with_a_bound_collision_key_is_no_body() {
    let mut h = two_regions(Options::new(WorldKind::Server));
    let collided = collision_key(REGION);
    h.spawn_body(collided, at(0, 5, 0));
    h = h.run(1);
    assert!(h.physics().is_body(collided));
    h.calls.take();

    // The body the row was is removed, its handle row with it, before the bind.
    let floor = mesh(REGION, 1, &square(4, 0));
    h = h.run_with(tables([(REGION, table(std::slice::from_ref(&floor)))]));
    let synced = sync_calls(&h.calls.take());
    assert_eq!(synced[..2], [Call::RemoveBody(collided), bind(REGION, &floor)]);
    assert!(!h.physics().is_body(collided));
    assert_eq!(h.physics().collision_region(collided), Some(REGION));
    assert!(h.world().get::<BodyHandle>(collided).is_none());

    // While it is bound, a change of the row is skipped.
    let next = h.tick() + 1;
    h.script().at(next, When::Simulation, collided, Action::WriteTransform(at(1, 5, 0)));
    h = h.run(1);
    assert!(h.calls.take().iter().all(|call| call.key() != Some(collided)));
    assert!(!h.physics().is_body(collided));

    // Unbound, it is retried when it changes.
    h = h.run_with(tables([(REGION, table(&[]))]));
    assert_eq!(collision_calls(&h.calls.take()), [Call::UnbindCollision(collided)]);
    let next = h.tick() + 1;
    h.script().at(next, When::Simulation, collided, Action::WriteTransform(at(2, 5, 0)));
    h = h.run(1);
    let created = h.calls.take();
    assert!(
        created.iter().any(|call| matches!(call, Call::CreateBody { key, .. } if *key == collided))
    );
    assert!(h.physics().is_body(collided));
}
