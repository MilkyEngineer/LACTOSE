//! A region's collision on this backend (`crates/physics-api/README.md`, "A region's
//! collision"; D174): another builder's structure and a held key refused, the builder held
//! to the mesh rules, the listed queries, `physics-api`'s conformance run under every pool
//! size and layout, the world's three queries against a bound mesh, an unbind that ends each
//! pair and wakes the body that slept on the mesh, and one mesh queried from four threads
//! while a world steps on it, some ray asked wholly inside a tick. The bind's mass, flags and
//! shared shape are the unit tests of `src/snapshot.rs`, which see the solver's collider set,
//! and the pool sizes where Rapier's parallel paths run are `src/parallel.rs`'s, which reads
//! the narrow phase.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use crate::common::{self, Harness, OTHER_REGION, Options, REGION, table, tables, typed};
use crate::support::{at, ball, create, s, snapshot, step};
use lactose_asset_api::{AssetVersion, UntypedHandle};
use lactose_core::{ErrorKind, Tick};
use lactose_ecs::{Executor, LayoutConfig, RegionId, WorldKind};
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::conformance::{
    COLLISION_SNAPSHOT_TICK, COLLISION_TICKS, holders, mesh_queries, mesh_validity,
    region_collision, terrain,
};
use lactose_physics_api::{
    BuiltMesh, Collider, CollisionMesh, ContactPhase, MeshHit, MeshSource, MeshSurface,
    MeshVersion, PhysicsBackend, PhysicsConfig, QueryFilter, Ray, RigidBody, Shape, Transform,
    Velocity, collision_asset, collision_key,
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

fn version(region: RegionId, bits: u64) -> MeshVersion {
    MeshVersion {
        asset: collision_asset(region).id(),
        version: AssetVersion::from_bits(bits).expect("not zero"),
    }
}

/// A flat square of two triangles at height zero, from the origin to `size` along x and z.
fn square(size: i32) -> MeshSource {
    let corner = |x: i32, z: i32| Vec3::new(Scalar::from_i32(x), Scalar::ZERO, Scalar::from_i32(z));
    MeshSource {
        vertices: vec![corner(0, 0), corner(size, 0), corner(0, size), corner(size, size)],
        triangles: vec![[0, 3, 1], [0, 2, 3]],
        surface: MeshSurface::default(),
    }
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
fn another_builders_structure_is_refused() {
    let mut backend = backend(1);
    let before = snapshot(&*backend);

    // A structure this crate's builder did not make: refused, nothing kept, bytes unchanged.
    let inert: Arc<dyn BuiltMesh> = Arc::new(Inert);
    let refused = backend
        .bind_collision(collision_key(REGION), version(REGION, 1), MeshSurface::default(), &inert)
        .expect_err("the backend binds its own builder's structure alone");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert_eq!(snapshot(&*backend), before);
    let kept = Arc::downgrade(&inert);
    drop(inert);
    assert!(kept.upgrade().is_none(), "a refused bind keeps nothing");

    // A key already held, as a body or as a collision: refused, and what holds it stays.
    let built = mesh_builder().build(square(4)).unwrap();
    let body = collision_key(OTHER_REGION);
    create(&mut *backend, body, Some(RigidBody::dynamic()), Some(ball()), at(1.0, 2.0, 1.0));
    let with_body = snapshot(&*backend);
    let refused = backend
        .bind_collision(body, version(OTHER_REGION, 1), MeshSurface::default(), &built)
        .expect_err("a body holds the key");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert_eq!(snapshot(&*backend), with_body);

    let key = collision_key(REGION);
    backend.bind_collision(key, version(REGION, 1), MeshSurface::default(), &built).unwrap();
    let bound = snapshot(&*backend);
    let refused = backend
        .bind_collision(key, version(REGION, 2), MeshSurface::default(), &built)
        .expect_err("a collision holds the key");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    let desc = lactose_physics_api::BodyDesc {
        body: Some(RigidBody::dynamic()),
        collider: Some(&ball()),
        transform: &at(2.0, 2.0, 2.0),
        velocity: None,
        frozen: false,
    };
    let refused = backend.create_body(key, &desc).expect_err("a collision holds the key");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert_eq!(snapshot(&*backend), bound);
}

/// The backend's three world queries meet a bound mesh, once a step has admitted it, and
/// name it by its key: a ray, and a sphere, a capsule and a cuboid each swept down onto it
/// and overlapping it where they rest.
#[test]
fn the_world_queries_meet_a_bound_mesh() {
    let mut backend = backend(1);
    let key = collision_key(REGION);
    let built = mesh_builder().build(square(8)).unwrap();
    backend.bind_collision(key, version(REGION, 1), MeshSurface::default(), &built).unwrap();
    step(&mut *backend, 1, &[]);
    let all = QueryFilter::ALL;

    let down = Ray::new(Vec3::new(s(2.0), s(5.0), s(3.0)), -Vec3::Y, s(10.0));
    let hit = backend.cast_ray(&down, &all).expect("the mesh");
    assert_eq!((hit.body, hit.distance), (key, s(5.0)));
    let shapes = [
        (Shape::sphere(s(0.5)), 0.5),
        (Shape::capsule(s(0.3), s(0.25)), 0.55),
        (Shape::cuboid(Vec3::new(s(0.4), s(0.25), s(0.3))), 0.25),
    ];
    for (shape, reach) in shapes {
        let swept = backend
            .cast_shape(&shape, &at(2.0, 5.0, 3.0), -Vec3::Y, s(10.0), &all)
            .unwrap_or_else(|| panic!("{shape:?} meets the mesh"));
        assert_eq!(swept.body, key, "{shape:?}");
        let travelled = swept.distance.to_f64();
        assert!((travelled - (5.0 - reach)).abs() < 1e-6, "{shape:?}: {travelled}");
        let mut hits = Vec::new();
        backend.overlap(&shape, &at(2.0, reach - 0.1, 3.0), &all, &mut hits);
        assert_eq!(hits, [key], "{shape:?}");
    }
}

#[test]
fn the_builder_holds_the_mesh_rules() {
    mesh_validity(mesh_builder()).unwrap();
}

#[test]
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

/// An unbind ends each pair the collision was in as a removed fixed collider's would: a ball
/// that asks for events and fell asleep on the mesh is told `Stopped` with `other` the
/// collision's key at the next step, once, and that step finds it awake and falling.
#[test]
fn an_unbind_ends_each_pair_and_wakes_the_body_that_rested_on_it() {
    let key = collision_key(REGION);
    let ball_key = crate::support::key(1);
    let mut backend = backend(1);
    let built = mesh_builder().build(square(8)).unwrap();
    backend.bind_collision(key, version(REGION, 1), MeshSurface::default(), &built).unwrap();
    let mut events = ball();
    events.events = true;
    create(&mut *backend, ball_key, Some(RigidBody::dynamic()), Some(events), at(2.0, 0.6, 2.0));
    let (mut tick, mut started) = (1, 0);
    // Stepped until a step reports no body: the ball sleeps on the mesh.
    loop {
        assert!(tick < 600, "the ball never slept");
        let output = step(&mut *backend, tick, &[]);
        tick += 1;
        started += output
            .contacts
            .iter()
            .filter(|event| event.phase == ContactPhase::Started && event.other == key)
            .count();
        assert!(output.contacts.iter().all(|event| event.phase != ContactPhase::Stopped));
        if output.bodies.is_empty() {
            break;
        }
    }
    assert_eq!(started, 1);

    backend.unbind_collision(key);
    let output = step(&mut *backend, tick, &[]);
    let stopped: Vec<_> =
        output.contacts.iter().filter(|event| event.phase == ContactPhase::Stopped).collect();
    assert_eq!(stopped.len(), 1, "{:?}", output.contacts);
    assert_eq!((stopped[0].target, stopped[0].other), (ball_key, key));
    let state = crate::support::state(&output, ball_key).expect("awake at the next step");
    assert!(state.velocity.linear.y < Scalar::ZERO, "{state:?}");
}

/// Balls with `events`, twenty to a row, at rest on a mesh of 40 m, after the last step's tick.
fn on_a_mesh(threads: usize, count: u64) -> (Box<dyn PhysicsBackend>, u32) {
    const SETTLED: u32 = 30;
    let mut backend = backend(threads);
    let built = mesh_builder().build(square(40)).unwrap();
    let surface = MeshSurface::default();
    backend.bind_collision(collision_key(REGION), version(REGION, 1), surface, &built).unwrap();
    for n in 0..count {
        let [x, z] = [n % 20, n / 20].map(|i| 1.0 + 1.9 * f64::from(u32::try_from(i).unwrap()));
        let collider = Some(ball().with_events(s(1e9)));
        let key = crate::support::key(1 + n);
        create(&mut *backend, key, Some(RigidBody::dynamic()), collider, at(x, 0.5, z));
    }
    for tick in 1..=SETTLED {
        step(&mut *backend, tick, &[]);
    }
    (backend, SETTLED)
}

/// A region that leaves with hundreds of bodies on it: each one's contact stops once, told to
/// the body alone, each body falls from the next step, and no overlap is reported.
#[test]
fn a_mesh_unbound_under_hundreds_of_bodies_ends_each_contact_once() {
    const BODIES: u64 = 380;
    let mesh = collision_key(REGION);
    let ended = |threads| {
        let (mut backend, tick) = on_a_mesh(threads, BODIES);
        backend.unbind_collision(mesh);
        let output = step(&mut *backend, tick + 1, &[]);
        assert!(output.triggers.is_empty());
        assert_eq!(output.bodies.len() as u64, BODIES);
        let falls = |state: &lactose_physics_api::BodyState| state.velocity.linear.y < s(-0.1);
        assert!(output.bodies.iter().all(falls), "{threads} threads");
        let next = step(&mut *backend, tick + 2, &[]);
        assert!(next.contacts.is_empty() && next.triggers.is_empty(), "{threads} threads");
        output.contacts.iter().map(|e| (e.target, e.other, e.phase)).collect::<Vec<_>>()
    };
    let expected: Vec<_> =
        (1..=BODIES).map(|n| (crate::support::key(n), mesh, ContactPhase::Stopped)).collect();
    for threads in [1, 4] {
        assert_eq!(ended(threads), expected, "{threads} threads");
    }
}

/// Between an unbind and the step that reports it, no query meets the mesh, and a world restored
/// from the bytes or from a copy reports what the world it was taken of does. A restore of an
/// earlier state forgets the unbind. A body that leaves with the mesh is told of too, and one
/// that comes with its key is not taken for it.
#[test]
fn an_unbind_is_reported_from_the_bytes_and_from_a_copy() {
    let mesh = collision_key(REGION);
    let ball_key = crate::support::key;
    let seen = |backend: &mut dyn PhysicsBackend, tick| {
        crate::support::Seen::from(&step(backend, tick, &[]))
    };
    let (mut original, tick) = on_a_mesh(1, 3);
    let bound = original.copy().unwrap();
    original.unbind_collision(mesh);
    let down = Ray::new(crate::support::v(20.0, 5.0, 20.0), -Vec3::Y, s(50.0));
    assert_eq!(original.cast_ray(&down, &QueryFilter::ALL), None, "gone at the call");
    original.remove_body(ball_key(1));
    original.remove_body(ball_key(2));
    create(
        &mut *original,
        ball_key(2),
        Some(RigidBody::dynamic()),
        Some(ball()),
        at(9.0, 9.0, 9.0),
    );

    let bytes = snapshot(&*original);
    let copy = original.copy().unwrap();
    let mut encoded = Vec::new();
    copy.encode(&mut encoded);
    assert_eq!(encoded, bytes, "a copy's bytes");
    let mut from_bytes = backend(1);
    from_bytes.restore(&bytes).unwrap();
    assert_eq!(snapshot(&*from_bytes), bytes, "the bytes restored");
    let mut from_copy = backend(1);
    from_copy.restore_copy(&*copy).unwrap();

    let expected = seen(&mut *original, tick + 1);
    let stopped: Vec<_> = expected.contacts.iter().map(|e| (e.target, e.other, e.phase)).collect();
    let told = [1, 2, 3].map(|n| (ball_key(n), mesh, ContactPhase::Stopped));
    assert_eq!(stopped, told);
    assert_eq!(seen(&mut *from_bytes, tick + 1), expected, "from the bytes");
    assert_eq!(seen(&mut *from_copy, tick + 1), expected, "from a copy");
    for later in tick + 2..tick + 20 {
        let expected = seen(&mut *original, later);
        assert!(expected.contacts.is_empty());
        assert_eq!(seen(&mut *from_bytes, later), expected, "from the bytes, tick {later}");
        assert_eq!(seen(&mut *from_copy, later), expected, "from a copy, tick {later}");
        assert_eq!(snapshot(&*from_bytes), snapshot(&*original), "tick {later}");
        assert_eq!(snapshot(&*from_copy), snapshot(&*original), "tick {later}");
    }

    // Unbound, then put back to where it was bound: nothing stopped.
    from_copy.restore_copy(&*bound).unwrap();
    from_copy.unbind_collision(mesh);
    from_copy.restore_copy(&*bound).unwrap();
    assert!(seen(&mut *from_copy, tick + 1).contacts.is_empty());
}

#[test]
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

/// How many ticks the thread test's world steps.
const STEPPED: u32 = 90;
/// How many threads ask the mesh at once.
const READERS: usize = 4;

/// A server world on a two-thread solver with `mesh` bound as `REGION`'s collision and
/// twelve balls dropped onto it, rolling along x: they land and roll on the mesh.
fn stepping_world(mesh: &UntypedHandle) -> Harness {
    let mut options = Options::new(WorldKind::Server);
    options.config.region_collision_bytes = typed(mesh).cooked_len();
    let mut h = options.build_with(backend(2), common::CallLog::default());
    for index in 0..12_u32 {
        let (x, z) = (1 + 2 * (index % 4), 2 + 4 * (index / 4));
        let place = Transform::at(Vec3::new(
            Scalar::from_u32(x),
            Scalar::from_u32(2 + index % 3),
            Scalar::from_u32(z),
        ));
        let velocity = Velocity {
            linear: Vec3::new(Scalar::ONE, Scalar::ZERO, Scalar::ZERO),
            ..Velocity::ZERO
        };
        let collider = Collider::new(Shape::sphere(Scalar::HALF));
        h.spawn(
            common::key(100 + u64::from(index)),
            (place, velocity, RigidBody::dynamic(), collider),
        );
    }
    h.run_with(tables([(REGION, table(std::slice::from_ref(mesh)))]))
}

/// Tells the readers to stop when dropped.
struct Stop<'a>(&'a AtomicBool);

impl Drop for Stop<'_> {
    fn drop(&mut self) {
        // Relaxed: the flag carries no other memory, and the scope joins every reader.
        self.0.store(true, Ordering::Relaxed);
    }
}

/// The world's hash and its physics snapshot's hash after a tick.
fn hashes(h: &Harness) -> (Tick, u64, u64) {
    let physics = lactose_physics_api::snapshot(h.world()).unwrap().hash();
    (h.simulation.tick(), h.simulation.hash().unwrap(), physics)
}

/// Four threads ask the mesh's queries while a world bound to it steps, and their answers,
/// the world's hashes and the mesh's own hash are those of each alone. The stepping thread
/// makes an epoch odd for the whole of each tick, and a reader counts a single ray it asked
/// between two equal odd readings of it: a ray asked wholly inside a tick. The test asserts
/// one was, which shows the queries ran while ticks did. It does not show they ran beside the
/// tick's own work: a lock the tick takes, over the whole tick or any part of it, passes,
/// since a ray that wins the lock while the tick waits for it counts. Review holds that the
/// query path takes none (`src/mesh.rs` holds no lock, cell or atomic).
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test's readers are threads outside any executor, as a boom's or a tool's are"
)]
fn a_mesh_is_queried_from_four_threads_while_a_world_steps_on_it() {
    let loaded: CollisionMesh = terrain(mesh_builder()).unwrap();
    let handle = UntypedHandle::new(collision_asset(REGION).id(), common::version(1), loaded);
    let mesh = typed(&handle);
    // What one thread answers before any other starts.
    let alone = mesh_queries(&mesh, 0).unwrap();
    let structure = mesh.structure_hash();
    // The ray each reader brackets: down onto the terrain.
    let down = Ray::new(Vec3::new(s(5.5), s(4.0), s(7.5)), -Vec3::Y, s(8.0));
    let hit = mesh.cast_ray(&down);
    assert!(hit.is_some());

    // The run with no reader.
    let mut h = stepping_world(&handle);
    let mut quiet = vec![hashes(&h)];
    for _ in 1..STEPPED {
        h = h.run(1);
        quiet.push(hashes(&h));
    }
    drop(h);

    // The same run while four threads ask, each from its own first row. The world steps once
    // every reader has begun, with the epoch odd for the whole of each tick.
    let h = stepping_world(&handle);
    let bound = holders(&mesh);
    assert_eq!(bound, 2, "the asset and the solver it is bound into");
    let (stop, began) = (AtomicBool::new(false), AtomicUsize::new(0));
    let (epoch, inside) = (AtomicU64::new(0), AtomicUsize::new(0));
    let mut asked = vec![hashes(&h)];
    let (h, answered) = std::thread::scope(|scope| {
        // Stops the readers however this closure ends, so that a panic on the stepping
        // thread fails the test instead of leaving the scope joining readers that never end.
        let stopping = Stop(&stop);
        let mut stepped = h;
        let readers: Vec<_> = (0..READERS)
            .map(|reader| {
                let (mesh, down, stop, began) = (&mesh, &down, &stop, &began);
                let (epoch, inside) = (&epoch, &inside);
                scope.spawn(move || {
                    // Relaxed, as every access to `began` and `inside`: each is read for its
                    // own value alone and publishes no other memory, and the readers' results
                    // reach the stepping thread through `join`.
                    began.fetch_add(1, Ordering::Relaxed);
                    let mut rounds = 0_u64;
                    // Relaxed: the flag carries no other memory.
                    while !stop.load(Ordering::Relaxed) || rounds == 0 {
                        let first = reader * 11 + usize::try_from(rounds % 5).unwrap();
                        let answer = mesh_queries(mesh, first);
                        assert_eq!(answer.unwrap(), alone, "reader {reader}");
                        // SeqCst gives one total order of the bumps and the reads. The count
                        // is evidence of timing and publishes nothing.
                        let before = epoch.load(Ordering::SeqCst);
                        let ray = mesh.cast_ray(down);
                        let after = epoch.load(Ordering::SeqCst);
                        if before == after && before % 2 == 1 {
                            inside.fetch_add(1, Ordering::Relaxed);
                        }
                        assert_eq!(ray, hit, "reader {reader}");
                        rounds += 1;
                    }
                    rounds
                })
            })
            .collect();
        while began.load(Ordering::Relaxed) < READERS {
            std::thread::yield_now();
        }
        for _ in 1..STEPPED {
            // SeqCst, as the readers' loads: odd from just before the tick to just after it.
            epoch.fetch_add(1, Ordering::SeqCst);
            stepped = stepped.run(1);
            epoch.fetch_add(1, Ordering::SeqCst);
            asked.push(hashes(&stepped));
        }
        drop(stopping);
        let answered: Vec<u64> = readers.into_iter().map(|reader| reader.join().unwrap()).collect();
        (stepped, answered)
    });
    assert_eq!(asked, quiet, "the stepping world's hashes, tick for tick");
    assert!(answered.iter().all(|&rounds| rounds > 0), "{answered:?}");
    assert!(inside.load(Ordering::Relaxed) > 0, "no ray was asked wholly inside a tick");
    assert_eq!(mesh.structure_hash(), structure);
    assert_eq!(holders(&mesh), bound);
    assert_eq!(mesh_queries(&mesh, 0).unwrap(), alone);
    // The balls landed on the mesh: none fell through it.
    let rows = common::rows(h.world());
    assert_eq!(rows.len(), 12);
    for (key, transform, ..) in rows {
        assert!(transform.translation.y > Scalar::ZERO, "{key:?} is below the terrain");
    }
}
