//! A region's collision equal under every pool size where Rapier's parallel paths run: the
//! narrow phase's broadcast, taken when more than 64 pairs update in a step, and parry's
//! parallel manifolds of a composite shape, taken when one pair holds 256 or more. A fine
//! mesh under 96 balls and four 4 m cuboids reaches both, and a reload, a restored copy and
//! a byte restore into a world that has not stepped since its bind (whose stand-in steps on
//! the pool, `src/snapshot.rs`) are crossed on the way. The narrow phase is read here,
//! since no public reading counts its pairs.

use std::sync::Arc;

use lactose_asset_api::AssetVersion;
use lactose_core::{NetId, StableKey, Tick, xxh64};
use lactose_ecs::RegionId;
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{
    BodyDesc, BuiltMesh, Collider, MeshBuilder, MeshSource, MeshSurface, MeshVersion,
    PhysicsBackend, RigidBody, Shape, StepInput, StepOutput, Transform, Velocity, collision_asset,
    collision_key,
};
use rapier3d_f64::geometry::{ColliderHandle, PairContacts};

use crate::backend::Rapier;

/// Ticks stepped in each run.
const TICKS: u32 = 120;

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
fn backend(threads: usize) -> Rapier {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
    Rapier::new(Arc::new(pool))
}

/// A wavy grid of `cells` by `cells` square cells of `cell` metres from `origin` in x and
/// z, its heights exact 32nds of a metre, raised by `lift` 32nds.
fn grid(cells: u32, cell: f64, origin: (f64, f64), lift: u32) -> MeshSource {
    let at = |i: u32, j: u32| j * (cells + 1) + i;
    let vertices = (0..=cells)
        .flat_map(|j| (0..=cells).map(move |i| (i, j)))
        .map(|(i, j)| {
            let height = f64::from((3 * i + 5 * j + lift) % 7 + lift) / 32.0;
            Vec3::new(
                s(origin.0 + cell * f64::from(i)),
                s(height),
                s(origin.1 + cell * f64::from(j)),
            )
        })
        .collect();
    let triangles = (0..cells)
        .flat_map(|j| (0..cells).map(move |i| (i, j)))
        .flat_map(|(i, j)| {
            [[at(i, j), at(i, j + 1), at(i + 1, j)], [at(i + 1, j), at(i, j + 1), at(i + 1, j + 1)]]
        })
        .collect();
    MeshSource { vertices, triangles, surface: MeshSurface::default() }
}

fn version(region: u64, bits: u64) -> MeshVersion {
    MeshVersion {
        asset: collision_asset(RegionId(region)).id(),
        version: AssetVersion::from_bits(bits).unwrap(),
    }
}

/// 96 balls of radius 0.4 m dropped onto the fine mesh, rolling, and four flat cuboids of
/// 4 m by 4 m, whose boxes each meet 512 or more of its triangles.
fn bodies(backend: &mut Rapier) {
    for n in 0..96_u32 {
        let jitter = f64::from((n * 3) % 8) / 64.0;
        let x = -7.0 + 1.2 * f64::from(n % 12) + jitter;
        let z = -5.0 + 1.2 * f64::from(n / 12) - jitter;
        let at = Transform::at(Vec3::new(s(x), s(1.0 + 0.5 * f64::from(n % 3)), s(z)));
        let collider = Collider::new(Shape::sphere(s(0.4)));
        let velocity =
            Velocity { linear: Vec3::new(s(0.5), Scalar::ZERO, s(-0.25)), ..Velocity::ZERO };
        let desc = BodyDesc {
            body: Some(RigidBody::dynamic()),
            collider: Some(&collider),
            transform: &at,
            velocity: Some(&velocity),
            frozen: false,
        };
        backend.create_body(key(100 + u64::from(n)), &desc).unwrap();
    }
    for (n, (x, z)) in [(-4.0, -4.0), (4.0, -4.0), (-4.0, 4.0), (4.0, 4.0)].into_iter().enumerate()
    {
        let lift = f64::from(u32::try_from(n).unwrap());
        let at = Transform::at(Vec3::new(s(x + lift / 16.0), s(3.0 + lift * 0.25), s(z)));
        let collider = Collider::new(Shape::cuboid(Vec3::new(s(2.0), s(0.3), s(2.0))));
        let desc = BodyDesc {
            body: Some(RigidBody::dynamic()),
            collider: Some(&collider),
            transform: &at,
            velocity: None,
            frozen: false,
        };
        backend.create_body(key(500 + u64::try_from(n).unwrap()), &desc).unwrap();
    }
}

/// After a step: the narrow phase's pairs that hold a manifold and an awake dynamic body,
/// each a pair the step updated, and the most manifolds one pair holds. More than half the
/// bodies here are awake while the count peaks, so the narrow phase takes every contact edge
/// as a candidate and the count bounds its candidates from below; in a scene of mostly
/// sleeping bodies it need not.
fn reach(backend: &Rapier) -> (usize, usize) {
    let world = &backend.world;
    let awake = |collider: ColliderHandle| {
        world.colliders[collider].parent().is_some_and(|body| {
            world.bodies[body].is_dynamic() && !world.bodies[body].is_sleeping()
        })
    };
    let (mut updated, mut most) = (0, 0);
    for pair in world.narrow_phase.contact_pairs() {
        if let PairContacts::Rigid(contacts) = &pair.contacts {
            let moving = awake(pair.collider1) || awake(pair.collider2);
            updated += usize::from(!contacts.manifolds.is_empty() && moving);
            most = most.max(contacts.manifolds.len());
        }
    }
    (updated, most)
}

fn bytes_of(backend: &Rapier) -> Vec<u8> {
    let mut bytes = Vec::new();
    backend.snapshot(&mut bytes).unwrap();
    bytes
}

/// The meshes: the fine one at two versions, 64 by 64 cells of 0.25 m, 8,192 triangles
/// from (-8, -8) to (8, 8), and a coarse neighbour east of it.
struct Meshes {
    fine: Arc<dyn BuiltMesh>,
    reloaded: Arc<dyn BuiltMesh>,
    coarse: Arc<dyn BuiltMesh>,
}

/// One run on a pool of `threads`: after every tick the hash of the snapshot bytes and of
/// the step's output, and the fullest reach any step had. At tick 30 a copy is taken; at
/// 40 the fine mesh is reloaded in one sync, its unbind then the bind of its next version;
/// at 50 the copy is restored; at 70 the bytes are restored into a fresh backend that bound
/// both meshes and never stepped; at 90 the coarse mesh is unbound.
fn run(threads: usize, meshes: &Meshes) -> (Vec<(u64, u64)>, (usize, usize)) {
    let (fine, coarse) = (collision_key(RegionId(1)), collision_key(RegionId(2)));
    let bind = |backend: &mut Rapier| {
        let surface = MeshSurface::default();
        backend.bind_collision(fine, version(1, 1), surface, &meshes.fine).unwrap();
        backend.bind_collision(coarse, version(2, 1), surface, &meshes.coarse).unwrap();
    };
    let mut live = backend(threads);
    bind(&mut live);
    bodies(&mut live);
    let (mut trace, mut fullest, mut held) = (Vec::new(), (0, 0), None);
    for tick in 1..=TICKS {
        let input = StepInput {
            tick: Tick(tick),
            dt: s(1.0 / 60.0),
            gravity: Vec3::new(Scalar::ZERO, s(-10.0), Scalar::ZERO),
            commands: &[],
        };
        let mut output = StepOutput::default();
        live.step(&input, &mut output);
        let (updated, most) = reach(&live);
        fullest = (fullest.0.max(updated), fullest.1.max(most));
        trace.push((xxh64(&bytes_of(&live), 0), xxh64(format!("{output:?}").as_bytes(), 0)));
        match tick {
            30 => held = Some(live.copy().unwrap()),
            40 => {
                live.unbind_collision(fine);
                let surface = MeshSurface::default();
                live.bind_collision(fine, version(1, 2), surface, &meshes.reloaded).unwrap();
            }
            50 => live.restore_copy(&*held.take().unwrap()).unwrap(),
            70 => {
                let bytes = bytes_of(&live);
                let mut restored = backend(threads);
                bind(&mut restored);
                restored.restore(&bytes).unwrap();
                assert_eq!(bytes_of(&restored), bytes, "{threads} threads: the restored bytes");
                live = restored;
            }
            90 => live.unbind_collision(coarse),
            _ => {}
        }
    }
    (trace, fullest)
}

#[test]
fn a_region_collision_is_equal_under_every_pool_size_where_the_parallel_paths_run() {
    let build = |source| crate::mesh::Builder.build(source).unwrap();
    let meshes = Meshes {
        fine: build(grid(64, 0.25, (-8.0, -8.0), 0)),
        reloaded: build(grid(64, 0.25, (-8.0, -8.0), 1)),
        coarse: build(grid(8, 1.0, (8.0, -8.0), 0)),
    };
    let (reference, fullest) = run(1, &meshes);
    assert!(fullest.0 > 64, "the narrow phase's broadcast is not reached: {fullest:?}");
    assert!(fullest.1 >= 256, "parry's parallel manifolds are not reached: {fullest:?}");
    for threads in [2, 3, 4, 8] {
        let (trace, reached) = run(threads, &meshes);
        assert_eq!(reached, fullest, "{threads} threads");
        for (tick, (one, many)) in reference.iter().zip(&trace).enumerate() {
            assert_eq!(one, many, "{threads} threads, tick {}", tick + 1);
        }
    }
}
