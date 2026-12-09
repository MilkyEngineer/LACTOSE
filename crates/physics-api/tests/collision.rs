//! A region's collision (`README.md`, "A region's collision"; D174).
//!
//! The facade's part. What runs today: a backend that implements neither `bind_collision`
//! nor `unbind_collision` binds nothing and says so, on [`Bare`], which stays such a
//! backend when the fake comes to bind meshes; the default budget bounds nothing; and a
//! region's three names are the README's. What is written and does not run: the
//! conformance cases that need a builder, each `#[ignore]`d with the lane that owes its
//! body, so that no test that runs reaches a `todo!()`. `collision-impl` writes the test
//! builder ([`Listed`]), takes the `#[ignore]`s off, and adds beside these the tests
//! `README.md` names for each rule.

#![forbid(unsafe_code)]

use std::sync::Arc;

use crate::common;

use common::fake::{CallLog, Fake};
use common::{OTHER_REGION, REGION, key};
use lactose_asset_api::{AssetId, AssetVersion};
use lactose_core::{ErrorKind, Result, StableKey};
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::conformance::{holders, mesh_queries, mesh_validity, terrain};
use lactose_physics_api::{
    BodyDesc, BodyHandle, BuiltMesh, Collider, Joint, JointHandle, MeshBuilder, MeshHit,
    MeshSource, MeshSurface, MeshVersion, PhysicsBackend, PhysicsConfig, QueryFilter, Ray, RayHit,
    RigidBody, Shape, ShapeHit, StepInput, StepOutput, Transform, Velocity, collision_asset,
    collision_key, collision_name,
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

/// The test builder, beside the test backend: the triangles kept as a list, every cast a
/// walk of it in order, the hash over the list. `collision-impl` writes it; the fake binds
/// its structure and no other.
struct Listed;

impl MeshBuilder for Listed {
    fn build(&self, _source: MeshSource) -> Result<Arc<dyn BuiltMesh>> {
        todo!("collision-impl")
    }
}

fn version() -> MeshVersion {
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
        .bind_collision(collision_key(REGION), version(), MeshSurface::default(), &mesh)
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
#[ignore = "facade: the loader and the test builder are `todo!()` until `collision-impl` (D174)"]
fn the_loader_holds_the_mesh_rules() {
    mesh_validity(Box::new(Listed)).unwrap();
}

#[test]
#[ignore = "facade: the loader and the test builder are `todo!()` until `collision-impl` (D174)"]
fn a_mesh_answers_the_listed_queries() {
    let mesh = terrain(Box::new(Listed)).unwrap();
    let first = mesh_queries(&mesh, 0).unwrap();
    // Asking changes nothing, in whatever order: the structure holds no cache and no
    // scratch space.
    assert_eq!(mesh_queries(&mesh, 0).unwrap(), first);
    assert_eq!(mesh_queries(&mesh, 7).unwrap(), first);
    assert_eq!(holders(&mesh), 1);
}
