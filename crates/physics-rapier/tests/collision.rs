//! A region's collision on this backend (`crates/physics-api/README.md`, "A region's
//! collision"; D174).
//!
//! The facade's part. What runs today is the one test that holds the backend to binding no
//! mesh: `docs/verification.md` row 165's route to `acos` is closed by how a mesh is bound
//! (its mass stated, no flag set at the build), and the tests that hold that are lane
//! `collision-impl`'s, so until they exist the backend must refuse every bind. The lane
//! that overrides `bind_collision` fails this test, and replaces it with those. What is
//! written and does not run: `physics-api`'s three conformance cases with this backend and
//! its builder, each `#[ignore]`d, so that no test that runs reaches a `todo!()`.

#![forbid(unsafe_code)]

use std::sync::Arc;

use lactose_asset_api::AssetVersion;
use lactose_core::ErrorKind;
use lactose_ecs::{Executor, LayoutConfig, RegionId};
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::conformance::{
    COLLISION_SNAPSHOT_TICK, COLLISION_TICKS, holders, mesh_queries, mesh_validity,
    region_collision, terrain,
};
use lactose_physics_api::{
    BuiltMesh, MeshHit, MeshSurface, MeshVersion, PhysicsBackend, PhysicsConfig, Ray,
    collision_asset, collision_key,
};
use lactose_physics_rapier::mesh_builder;
use lactose_sim::harness::{ChunkCapacity, layout_mode};

#[expect(
    clippy::disallowed_methods,
    reason = "the test builds the solver pool that lactose-app builds in a shipped binary"
)]
fn backend(threads: usize) -> Box<dyn PhysicsBackend> {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
    lactose_physics_rapier::backend(pool)
}

/// A structure no builder of this crate made, which answers nothing.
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

#[test]
fn the_backend_binds_no_mesh_yet() {
    const REGION: RegionId = RegionId(1);
    let mut backend = backend(1);
    let mesh: Arc<dyn BuiltMesh> = Arc::new(Inert);
    let version = MeshVersion {
        asset: collision_asset(REGION).id(),
        version: AssetVersion::from_bits(1).expect("one is a version"),
    };
    let mut before = Vec::new();
    backend.snapshot(&mut before).unwrap();

    let refused = backend
        .bind_collision(collision_key(REGION), version, MeshSurface::default(), &mesh)
        .expect_err("row 165's route is closed by tests `collision-impl` owes; none is here");
    assert_eq!(refused.kind(), ErrorKind::Unsupported);
    backend.unbind_collision(collision_key(REGION));
    let mut after = Vec::new();
    backend.snapshot(&mut after).unwrap();
    assert_eq!(after, before);
    // Nothing was kept: the caller's was the only reference.
    let kept = Arc::downgrade(&mesh);
    drop(mesh);
    assert!(kept.upgrade().is_none());
}

#[test]
#[ignore = "facade: the builder and the loader are `todo!()` until `collision-impl` (D174)"]
fn the_builder_holds_the_mesh_rules() {
    mesh_validity(mesh_builder()).unwrap();
}

#[test]
#[ignore = "facade: the builder and the loader are `todo!()` until `collision-impl` (D174)"]
fn a_mesh_answers_the_listed_queries() {
    let mesh = terrain(mesh_builder()).unwrap();
    let first = mesh_queries(&mesh, 0).unwrap();
    // Asking changes nothing, in whatever order: the structure holds no cache and no
    // scratch space.
    assert_eq!(mesh_queries(&mesh, 0).unwrap(), first);
    assert_eq!(mesh_queries(&mesh, 7).unwrap(), first);
    assert_eq!(holders(&mesh), 1);
    // Built again from the same bytes, the structure is the same, node for node.
    let again = terrain(mesh_builder()).unwrap();
    assert_eq!(again.structure_hash(), mesh.structure_hash());
    assert_eq!(mesh_queries(&again, 0).unwrap(), first);
}

#[test]
#[ignore = "facade: the binding is `todo!()` until `collision-impl` (D174)"]
fn a_region_collision_is_equal_under_every_pool_size_and_layout() {
    let layouts = [LayoutConfig::default(), layout_mode(ChunkCapacity::Rows(7), 5).unwrap()];
    let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
    let mut reports = Vec::new();
    for layout in &layouts {
        for threads in [1, 2, 4] {
            let report = region_collision(
                &executor,
                &|| backend(threads),
                mesh_builder(),
                PhysicsConfig::default(),
                *layout,
            )
            .unwrap_or_else(|error| panic!("{threads} threads, {layout:?}: {error}"));
            assert_eq!(report.first.len(), COLLISION_TICKS as usize);
            assert_eq!(report.physics.len(), COLLISION_TICKS as usize);
            assert_eq!(report.resumed, report.first[COLLISION_SNAPSHOT_TICK as usize..]);
            reports.push(report);
        }
    }
    for report in &reports[1..] {
        assert_eq!(*report, reports[0]);
    }
}
