//! A region's collision (`README.md`, "A region's collision"; D174).
//!
//! The facade's part. What runs today: a backend that implements neither `bind_collision`
//! nor `unbind_collision` binds nothing and says so, which is every backend there is until
//! lane `collision-impl`; the default budget bounds nothing; and a region's three names are
//! the README's. What is written and does not run: the conformance cases that need a
//! builder, each `#[ignore]`d with the lane that owes its body, so that no test that runs
//! reaches a `todo!()`. `collision-impl` writes the test builder ([`Listed`]), takes the
//! `#[ignore]`s off, and adds beside these the tests `README.md` names for each rule.

#![forbid(unsafe_code)]

use std::sync::Arc;

use crate::common;

use common::fake::{CallLog, Fake};
use common::{OTHER_REGION, REGION, key};
use lactose_asset_api::{AssetId, AssetVersion};
use lactose_core::{ErrorKind, Result, StableKey};
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::conformance::{mesh_queries, mesh_validity, terrain};
use lactose_physics_api::{
    BuiltMesh, MeshBuilder, MeshHit, MeshSource, MeshSurface, MeshVersion, PhysicsBackend,
    PhysicsConfig, Ray, collision_asset, collision_key, collision_name,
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

#[test]
fn a_backend_that_binds_no_mesh_refuses_the_bind_and_ignores_the_unbind() {
    let calls = CallLog::default();
    let mut fake = Fake::new(calls.clone());
    let mesh: Arc<dyn BuiltMesh> = Arc::new(Inert);
    let mut before = Vec::new();
    fake.snapshot(&mut before).unwrap();

    let refused = fake
        .bind_collision(collision_key(REGION), version(), MeshSurface::default(), &mesh)
        .expect_err("the fake binds no mesh until `collision-impl`");
    assert_eq!(refused.kind(), ErrorKind::Unsupported);
    // Nothing was kept: the caller's is the only reference, and the world is as it was.
    assert_eq!(Arc::strong_count(&mesh), 1);
    fake.unbind_collision(collision_key(REGION));
    let mut after = Vec::new();
    fake.snapshot(&mut after).unwrap();
    assert_eq!(after, before);
    assert!(fake.cast_ray(&down(), &Default::default()).is_none());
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
    let first = mesh_queries(&mesh).unwrap();
    // Asking changes nothing: the structure holds no cache and no scratch space.
    assert_eq!(mesh_queries(&mesh).unwrap(), first);
    assert_eq!(Arc::strong_count(mesh.built()), 1);
}
