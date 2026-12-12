//! Row 147's reading (`README.md`, "A region's collision", the measurements): fifty balls of
//! radius 0.5 m at rest on a flat sheet of 0.5 m cells, which is at the limit of the cook's
//! density rule, beside the same balls on a cuboid floor, each into a full ring of sixty
//! copies. Printed, never asserted: the median of a copy taken while the ring is full, of
//! the step and of one write of the snapshot bytes, while the balls are awake and once they
//! sleep, the bytes a snapshot writes, and the narrow phase's pairs, manifolds and contact
//! points, read here since no public reading counts them, and the median of one clone of
//! the collider set, which a write over the sheet makes once for the stand-in of its bound
//! collision (`src/snapshot.rs`) and the floor's does not: the clone shares the mesh, so it
//! costs the same on both scenes, and the gap between their writes follows the bytes each
//! writes, which the manifolds make.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use lactose_asset_api::AssetVersion;
use lactose_core::{NetId, StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{
    BackendCopy, BodyDesc, Collider, MeshBuilder, MeshSource, MeshSurface, MeshVersion,
    PhysicsBackend, RigidBody, Shape, StepInput, StepOutput, Transform, collision_asset,
    collision_key,
};
use rapier3d_f64::geometry::PairContacts;

use crate::backend::Rapier;

/// A prediction ring's depth, `lactose-predict`'s default.
const RING: usize = 60;
/// Ticks stepped before the reading, for the balls' contacts to settle.
const SETTLE: u32 = 10;
/// Ticks stepped in all: the balls fall asleep within them.
const TICKS: u32 = 180;

fn key(n: u64) -> StableKey {
    StableKey::Net(NetId::cooked(n))
}

#[expect(
    clippy::disallowed_methods,
    reason = "the test builds the solver pool that lactose-app builds in a shipped binary"
)]
fn backend() -> Rapier {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    Rapier::new(Arc::new(pool))
}

#[expect(clippy::disallowed_types, reason = "a measurement: printed, never asserted")]
fn timed<T>(run: impl FnOnce() -> T) -> (T, Duration) {
    let start = std::time::Instant::now();
    let out = run();
    (out, start.elapsed())
}

/// The machine's load averages, as `uptime` prints them.
#[expect(clippy::disallowed_types, reason = "a measurement test that logs the machine's load")]
fn load() -> String {
    std::process::Command::new("uptime")
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_else(|error| format!("uptime failed: {error}"))
}

fn median(mut samples: Vec<Duration>) -> f64 {
    samples.sort_unstable();
    samples[samples.len() / 2].as_secs_f64() * 1e6
}

/// A flat sheet of 0.5 m cells, two triangles a cell, from -10 m to 10 m in x and z at
/// height zero: a cube of edge 1.25 m meets at most four cells a side, 32 triangles' boxes.
fn sheet() -> MeshSource {
    const SIDE: u32 = 40;
    let corner = |i: u32, j: u32| {
        let at = |c: u32| Scalar::from_f64(0.5) * Scalar::from_u32(c) - Scalar::from_i32(10);
        Vec3::new(at(i), Scalar::ZERO, at(j))
    };
    let at = |i: u32, j: u32| j * (SIDE + 1) + i;
    let vertices = (0..=SIDE).flat_map(|j| (0..=SIDE).map(move |i| corner(i, j))).collect();
    let triangles = (0..SIDE)
        .flat_map(|j| (0..SIDE).map(move |i| (i, j)))
        .flat_map(|(i, j)| {
            [[at(i, j), at(i, j + 1), at(i + 1, j)], [at(i + 1, j), at(i, j + 1), at(i + 1, j + 1)]]
        })
        .collect();
    MeshSource { vertices, triangles, surface: MeshSurface::default() }
}

/// Fifty balls of radius 0.5 m resting on the plane `y = 0`, ten by five, 1.5 m apart and
/// off the sheet's vertices, created in `backend`.
fn balls(backend: &mut Rapier) {
    for n in 0..50_u32 {
        let x = Scalar::from_f64(1.5) * Scalar::from_u32(n % 10) - Scalar::from_f64(6.6);
        let z = Scalar::from_f64(1.5) * Scalar::from_u32(n / 10) - Scalar::from_f64(2.9);
        let at = Transform::at(Vec3::new(x, Scalar::HALF, z));
        let collider = Collider::new(Shape::sphere(Scalar::HALF));
        let desc = BodyDesc {
            body: Some(RigidBody::dynamic()),
            collider: Some(&collider),
            transform: &at,
            velocity: None,
            frozen: false,
        };
        backend.create_body(key(100 + u64::from(n)), &desc).unwrap();
    }
}

/// The narrow phase's pairs that hold a manifold, its manifolds and their contact points.
fn contacts(backend: &Rapier) -> (usize, usize, usize) {
    let (mut pairs, mut manifolds, mut points) = (0, 0, 0);
    for pair in backend.world.narrow_phase.contact_pairs() {
        if let PairContacts::Rigid(contacts) = &pair.contacts {
            pairs += usize::from(!contacts.manifolds.is_empty());
            manifolds += contacts.manifolds.len();
            points += contacts.manifolds.iter().map(|m| m.points.len()).sum::<usize>();
        }
    }
    (pairs, manifolds, points)
}

/// Steps `backend` from tick one, taking a copy after each step into a ring of [`RING`]
/// that drops its oldest, filled beforehand with copies of the world as created so it is
/// full from the first take, then writing the snapshot bytes once, and prints the reading:
/// the ticks from [`SETTLE`] on while every ball is awake, and those once every ball
/// sleeps.
fn read(name: &str, mut backend: Rapier) {
    let mut ring: VecDeque<Box<dyn BackendCopy>> =
        (0..RING).map(|_| backend.copy().unwrap()).collect();
    let (mut awake, mut asleep) =
        ((Vec::new(), Vec::new(), Vec::new()), (Vec::new(), Vec::new(), Vec::new()));
    let (mut awake_contacts, mut clones) = (None, Vec::new());
    for tick in 1..=TICKS {
        let input = StepInput {
            tick: Tick(tick),
            dt: Scalar::from_f64(1.0 / 60.0),
            gravity: Vec3::new(Scalar::ZERO, Scalar::from_f64(-9.81), Scalar::ZERO),
            commands: &[],
        };
        let mut output = StepOutput::default();
        let ((), step) = timed(|| backend.step(&input, &mut output));
        drop(ring.pop_front());
        let (copy, take) = timed(|| backend.copy().unwrap());
        ring.push_back(copy);
        let mut written = Vec::new();
        let ((), write) = timed(|| backend.snapshot(&mut written).unwrap());
        drop(written);
        let (cloned, clone) = timed(|| backend.world.colliders.clone());
        drop(cloned);
        let moving = output.bodies.len();
        if tick > SETTLE && moving == 50 {
            awake.0.push(take);
            awake.1.push(step);
            awake.2.push(write);
            clones.push(clone);
            awake_contacts = Some(contacts(&backend));
        } else if moving == 0 {
            asleep.0.push(take);
            asleep.1.push(step);
            asleep.2.push(write);
            clones.push(clone);
        }
    }
    let asleep_contacts = contacts(&backend);
    let mut bytes = Vec::new();
    backend.snapshot(&mut bytes).unwrap();
    let (n_awake, n_asleep) = (awake.0.len(), asleep.0.len());
    let reading = |(takes, steps, writes): (Vec<Duration>, Vec<Duration>, Vec<Duration>)| {
        if takes.is_empty() {
            (f64::NAN, f64::NAN, f64::NAN)
        } else {
            (median(takes), median(steps), median(writes))
        }
    };
    let ((awake_take, awake_step, awake_write), (asleep_take, asleep_step, asleep_write)) =
        (reading(awake), reading(asleep));
    println!(
        "row 147, {name}, into a full ring of {RING}: awake ({n_awake} ticks after {SETTLE}) take \
         median {awake_take:.1} µs, step median {awake_step:.1} µs, byte write median \
         {awake_write:.1} µs, (pairs with a manifold, manifolds, contact points) \
         {awake_contacts:?}; asleep ({n_asleep} ticks) take median {asleep_take:.1} µs, step \
         median {asleep_step:.1} µs, byte write median {asleep_write:.1} µs, \
         {asleep_contacts:?}; snapshot {} bytes; collider set clone median {:.2} µs",
        bytes.len(),
        median(clones),
    );
}

#[test]
#[ignore = "a measurement, run by hand in release"]
fn fifty_balls_at_rest_on_a_sheet_at_the_density_limit_and_on_a_primitive() {
    println!("{}", load());
    let mesh = crate::mesh::Builder.build(sheet()).unwrap();
    let mut on_mesh = backend();
    let version = MeshVersion {
        asset: collision_asset(RegionId(1)).id(),
        version: AssetVersion::from_bits(1).unwrap(),
    };
    let region = collision_key(RegionId(1));
    on_mesh.bind_collision(region, version, MeshSurface::default(), &mesh).unwrap();
    balls(&mut on_mesh);
    read("the sheet, 3,200 triangles of 0.5 m cells", on_mesh);

    let mut on_floor = backend();
    let floor = Collider::new(Shape::cuboid(Vec3::new(
        Scalar::from_i32(10),
        Scalar::HALF,
        Scalar::from_i32(10),
    )));
    let below = Transform::at(Vec3::new(Scalar::ZERO, -Scalar::HALF, Scalar::ZERO));
    let desc = BodyDesc {
        body: None,
        collider: Some(&floor),
        transform: &below,
        velocity: None,
        frozen: false,
    };
    on_floor.create_body(key(1), &desc).unwrap();
    balls(&mut on_floor);
    read("a cuboid floor", on_floor);
}
