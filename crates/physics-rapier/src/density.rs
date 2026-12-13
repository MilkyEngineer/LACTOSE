//! The cook's density rule held against the solver (`README.md`, "A region's collision"): a
//! ball of radius 0.5 m, stepped by the backend alone on a mesh, holds no more manifolds in
//! its pair with the mesh than the facade's count, at the cook's call, gives the mesh. The
//! narrow phase is read here, since no public reading counts a pair's manifolds.

use std::sync::Arc;

use lactose_asset_api::AssetVersion;
use lactose_core::{NetId, StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{
    BodyDesc, Collider, DENSITY_EDGE, DENSITY_LIMIT, MeshBuilder, MeshSource, MeshSurface,
    MeshVersion, PhysicsBackend, RigidBody, Shape, StepInput, StepOutput, Transform,
    collision_asset, collision_key, density_count,
};
use rapier3d_f64::geometry::PairContacts;

use crate::backend::Rapier;

/// Ticks stepped on each mesh.
const TICKS: u32 = 30;

fn key(n: u64) -> StableKey {
    StableKey::Net(NetId::cooked(n))
}

fn s(value: f64) -> Scalar {
    Scalar::from_f64(value)
}

#[expect(
    clippy::disallowed_methods,
    reason = "the test builds the solver pool that lactose-app builds in a shipped binary"
)]
fn backend() -> Rapier {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    Rapier::new(Arc::new(pool))
}

/// A flat sheet of `cell` m cells, two triangles a cell, 16 cells a side, in the plane y = 0
/// with its first vertex at `origin` in x and z.
fn sheet(cell: Scalar, origin: [f64; 2]) -> MeshSource {
    const SIDE: u32 = 16;
    let at = |c: u32, o: f64| cell * Scalar::from_u32(c) + s(o);
    let corner = |i: u32, j: u32| Vec3::new(at(i, origin[0]), Scalar::ZERO, at(j, origin[1]));
    let index = |i: u32, j: u32| j * (SIDE + 1) + i;
    let vertices = (0..=SIDE).flat_map(|j| (0..=SIDE).map(move |i| corner(i, j))).collect();
    let triangles = (0..SIDE)
        .flat_map(|j| (0..SIDE).map(move |i| (i, j)))
        .flat_map(|(i, j)| {
            [
                [index(i, j), index(i, j + 1), index(i + 1, j)],
                [index(i + 1, j), index(i, j + 1), index(i + 1, j + 1)],
            ]
        })
        .collect();
    MeshSource { vertices, triangles, surface: MeshSurface::default() }
}

/// One triangle 8 m on its legs in the plane y = 0, facing +y, written `copies` times.
fn stacked(copies: usize) -> MeshSource {
    let vertices = vec![
        Vec3::new(s(-2.0), Scalar::ZERO, s(-2.0)),
        Vec3::new(s(-2.0), Scalar::ZERO, s(6.0)),
        Vec3::new(s(6.0), Scalar::ZERO, s(-2.0)),
    ];
    MeshSource { vertices, triangles: vec![[0, 1, 2]; copies], surface: MeshSurface::default() }
}

/// The largest count of manifolds any pair holds.
fn most(backend: &Rapier) -> usize {
    let pairs = backend.world.narrow_phase.contact_pairs();
    let manifolds = pairs.filter_map(|pair| match &pair.contacts {
        PairContacts::Rigid(contacts) => Some(contacts.manifolds.len()),
        _ => None,
    });
    manifolds.max().unwrap_or(0)
}

/// Binds `mesh` as a region's collision in a backend, rests a ball of radius 0.5 m on it at
/// each of `at`, in x and z, 1.5 m or more apart, steps it [`TICKS`] times, and returns the
/// most manifolds a pair held after any step.
fn stepped(mesh: MeshSource, at: &[[f64; 2]]) -> usize {
    let built = crate::mesh::Builder.build(mesh).unwrap();
    let mut backend = backend();
    let version = MeshVersion {
        asset: collision_asset(RegionId(1)).id(),
        version: AssetVersion::from_bits(1).unwrap(),
    };
    backend
        .bind_collision(collision_key(RegionId(1)), version, MeshSurface::default(), &built)
        .unwrap();
    for (n, &[x, z]) in (0..).zip(at) {
        let place = Transform::at(Vec3::new(s(x), Scalar::HALF, s(z)));
        let collider = Collider::new(Shape::sphere(Scalar::HALF));
        let desc = BodyDesc {
            body: Some(RigidBody::dynamic()),
            collider: Some(&collider),
            transform: &place,
            velocity: None,
            frozen: false,
        };
        backend.create_body(key(100 + n), &desc).unwrap();
    }
    let mut highest = 0;
    for tick in 1..=TICKS {
        let input = StepInput {
            tick: Tick(tick),
            dt: s(1.0 / 60.0),
            gravity: Vec3::new(Scalar::ZERO, s(-9.81), Scalar::ZERO),
            commands: &[],
        };
        backend.step(&input, &mut StepOutput::default());
        highest = highest.max(most(&backend));
    }
    highest
}

/// The count the cook gives `mesh`.
fn count(mesh: &MeshSource) -> u32 {
    density_count(mesh, DENSITY_EDGE, DENSITY_LIMIT).boxes
}

/// The cube's edge over the reach is all that keeps the solver's count at or below the
/// cook's, so a sheet whose cells are half the edge and 1/1024 m, two of them 1/512 m over
/// the edge, is held first: balls centred on a vertex and in a cell's middle hold no more
/// than its count. A ball on a vertex meets a fourth cell a side once its reach is two
/// cells, so this fails for a reach more than 1/512 m over the cube's edge. Then on the 0.5 m sheet, on the lattice, off it by a dyadic offset and moved
/// by an offset its vertices round, with balls centred on a vertex, a cell's middle and
/// between, and on 32 equal triangles, each of which the count puts at exactly the limit,
/// no pair holds more manifolds than the limit, and the ball on the equal triangles holds
/// exactly the limit.
#[test]
fn a_body_holds_no_more_manifolds_than_the_density_rule_admits() {
    let cell = DENSITY_EDGE / Scalar::from_u32(2) + s(1.0 / 1024.0);
    let mesh = sheet(cell, [0.0, 0.0]);
    let own = count(&mesh);
    assert_eq!(own, 18, "a cube meets three cells a side");
    // Two on a vertex and two in a cell's middle, each 2 m or more from the others.
    let c = cell.to_f64();
    let at = [[3.0, 3.0], [6.5, 3.5], [3.0, 7.0], [7.5, 7.5]].map(|p| p.map(|k| k * c));
    let reach = stepped(mesh, &at);
    assert!(
        reach <= usize::try_from(own).unwrap(),
        "the sheet of {c} m cells, which counts {own}: {reach} manifolds in one pair"
    );

    let limit = usize::try_from(DENSITY_LIMIT).unwrap();
    let mut held = Vec::new();
    for origin in [[0.0, 0.0], [0.125, 0.375], [0.1, 0.3]] {
        let mesh = sheet(s(0.5), origin);
        assert_eq!(count(&mesh), DENSITY_LIMIT, "{origin:?}");
        // Each ball 2 m from the last, so no two meet; the first on a vertex, the second in
        // a cell's middle, the third off both.
        let [x, z] = origin.map(|o| o + 2.0);
        let at = [[x, z], [x + 2.25, z + 0.25], [x + 4.1, z + 2.3], [x, z + 4.0]];
        let most = stepped(mesh, &at);
        assert!(most <= limit, "the sheet at {origin:?}: {most} manifolds in one pair");
        held.push(most);
    }
    let mesh = stacked(limit);
    assert_eq!(count(&mesh), DENSITY_LIMIT);
    let most = stepped(mesh, &[[0.0, 0.0]]);
    assert_eq!(most, limit, "the equal triangles: one manifold each");
    held.push(most);
    println!(
        "the most manifolds in one pair: the sheet of {c} m cells {reach}, which counts \
         {own}; 0.5 m sheets {:?}; equal triangles {}",
        &held[..3],
        held[3]
    );
}
