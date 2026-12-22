//! Architecture section 15.5's first test with physics (D124): a world reloaded in place
//! has the physics state a fresh process loading the same rows has, bit for bit. Through
//! `physics-api`'s sync, step and write-back with this backend on one solver thread, and
//! through `lactose-sim`'s frame: every region exported at tick `t0`, then unloaded and
//! loaded from its bundle (`World::load_region`) in one frame, or unloaded in one and
//! loaded in the next, against a fresh process loading the same bundles at the same tick;
//! and a client's re-join, `set_tick` then the full frame, against a fresh client.
//! The world hash after every tick is equal; the twin that never reloaded is not, so the
//! equality is the reload rule's doing; and every body and joint row has its handle row.
//! Two scenes across two regions: a floor and a pusher beside a three-crate stack, and a
//! toppling pile of 75 bodies of three shapes with a fixed and a limited spherical joint
//! whose bodies are in different regions. And a kinematic character through a portal (D126):
//! a `Transform` written in `Stage::Post` sweeps it, a carried `Teleport` places it.
//! And a region's collision (D174): a reload in place over two bound meshes, with bodies and
//! with none, and few movers among many leaves spawned after a reload with no body. And a
//! kinematic body put into a solver that never swept it, or made kinematic with a velocity
//! no solver gave it, beside the one it was saved from.

#![forbid(unsafe_code)]

use crate::common;

use common::*;
use lactose_core::{StableKey, Tick};
use lactose_ecs::{
    ChannelWriter, Mut, RegionConfig, RegionId, RegionMode, Res, StableKeyOf, WorldKind, system,
};
use lactose_math::{Quat, Scalar, Vec3};
use lactose_physics_api::{
    BodyHandle, Collider, Joint, JointHandle, JointKind, PhysicsBackend, PhysicsCommands,
    PhysicsExt, RigidBody, Shape, Teleported, Transform, Velocity,
};
use lactose_reflect::component;
use lactose_sim::{CurrentTick, RegionBundle, Registration, Stage, TypeTable};

const REGIONS: [RegionId; 2] = [REGION, OTHER_REGION];
const FLOOR: u64 = 1;
const PUSHER: u64 = 10;
const FIRST_CRATE: u64 = 20;
const FIRST_PILE: u64 = 10;
const PILE: u64 = 75;
const JOINTS: [u64; 2] = [1000, 1001];
/// How far past `t0` a client re-joins, its tick set between runs.
const REJOIN: u32 = 400;

fn f(x: f64) -> Scalar {
    Scalar::from_f64(x)
}

#[expect(
    clippy::disallowed_methods,
    reason = "the test builds the solver pool that lactose-app builds in a shipped binary"
)]
fn rapier() -> Box<dyn PhysicsBackend> {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    lactose_physics_rapier::backend(pool)
}

/// A world at `tick` with `OTHER_REGION` beside the harness's region, both simulated.
fn harness(tick: u32) -> Harness {
    let mut options = Options::new(WorldKind::Server);
    options.tick = Tick(tick);
    let mut h = options.build_with(rapier(), CallLog::default());
    let other = RegionConfig { id: OTHER_REGION, seed: 2, mode: RegionMode::Simulated };
    h.world_mut().create_region(other).unwrap();
    h
}

/// A fresh process at `tick` with nothing loaded: the bundles bring both regions.
fn fresh(tick: u32) -> Harness {
    let mut h = harness(tick);
    for region in REGIONS {
        h.world_mut().unload_region(region).unwrap();
    }
    h
}

fn floor(h: &mut Harness) {
    let floor = Collider::new(Shape::cuboid(Vec3::new(f(50.0), f(1.0), f(50.0))))
        .with_offset(Vec3::new(f(0.0), f(-1.0), f(0.0)));
    h.world_mut().spawn(key(FLOOR), OTHER_REGION, (Transform::IDENTITY, floor)).unwrap();
}

/// A floor and a pusher in `OTHER_REGION`, a three-crate stack in `REGION` that the pusher
/// runs into.
fn stack(h: &mut Harness) -> Vec<StableKey> {
    floor(h);
    let at = |x: f64, y: f64| Transform::at(Vec3::new(f(x), f(y), f(0.0)));
    let pushing = Velocity { linear: Vec3::new(f(2.0), f(0.0), f(0.0)), angular: Vec3::ZERO };
    let ball = Collider::new(Shape::sphere(f(0.5)));
    let pusher = (at(-2.0, 0.5), pushing, RigidBody::dynamic(), ball);
    h.world_mut().spawn(key(PUSHER), OTHER_REGION, pusher).unwrap();
    for i in 0..3_u32 {
        let crate_ = Collider::new(Shape::cuboid(Vec3::new(f(0.4), f(0.4), f(0.4))));
        let pose = at(0.0, 0.4 + 0.8 * f64::from(i));
        h.spawn(
            key(FIRST_CRATE + u64::from(i)),
            (pose, Velocity::ZERO, RigidBody::dynamic(), crate_),
        );
    }
    let mut keys: Vec<StableKey> = (0..3).map(|i| key(FIRST_CRATE + i)).collect();
    keys.extend([key(FLOOR), key(PUSHER)]);
    keys
}

/// 75 bodies in three layers, alternating between the regions, leaning so they topple,
/// and two joints in `REGION` between bodies of both regions.
fn pile(h: &mut Harness) -> Vec<StableKey> {
    floor(h);
    for i in 0..PILE {
        let shape = match i % 3 {
            0 => Shape::sphere(f(0.45)),
            1 => Shape::cuboid(Vec3::new(f(0.4), f(0.4), f(0.4))),
            _ => Shape::capsule(f(0.2), f(0.3)),
        };
        let place = |n: u64| f64::from(u32::try_from(n).unwrap());
        let (column, layer) = (i % 25, place(i / 25));
        let lean = 0.01 * layer;
        let x = 1.1 * place(column % 5) - 2.2 + lean;
        let z = 1.1 * place(column / 5) - 2.2;
        let position = Vec3::new(f(x), f(0.6 + layer), f(z));
        let pose = Transform::new(position, Quat::from_rotation_y(f(lean)));
        let region = if i % 2 == 0 { REGION } else { OTHER_REGION };
        let body = (pose, Velocity::ZERO, RigidBody::dynamic(), Collider::new(shape));
        h.world_mut().spawn(key(FIRST_PILE + i), region, body).unwrap();
    }
    let (right, left) = (Vec3::new(f(0.55), f(0.0), f(0.0)), Vec3::new(f(-0.55), f(0.0), f(0.0)));
    let fixed = Joint::new(JointKind::Fixed, key(FIRST_PILE), key(FIRST_PILE + 1))
        .with_anchors(right, left);
    let spherical = Joint::new(JointKind::Spherical, key(FIRST_PILE + 2), key(FIRST_PILE + 3))
        .with_anchors(right, left)
        .with_limits(f(-0.4), f(0.4));
    h.spawn(key(JOINTS[0]), (fixed,));
    h.spawn(key(JOINTS[1]), (spherical,));
    let mut keys: Vec<StableKey> = (0..PILE).map(|i| key(FIRST_PILE + i)).collect();
    keys.push(key(FLOOR));
    keys
}

/// The world hash now and after each of `ticks` further ticks.
fn hashes(mut h: Harness, ticks: u32) -> Vec<(u32, u64)> {
    let mut hashes = vec![(h.tick(), h.simulation.hash().unwrap())];
    for _ in 0..ticks {
        h = h.run(1);
        hashes.push((h.tick(), h.simulation.hash().unwrap()));
    }
    hashes
}

/// Every body's handle row and every joint's, in key order.
fn handles(
    h: &Harness,
    bodies: &[StableKey],
) -> (Vec<Option<BodyHandle>>, Vec<Option<JointHandle>>) {
    let world = h.world();
    let bodies = bodies.iter().map(|&body| world.get::<BodyHandle>(body).copied()).collect();
    let joints = JOINTS.iter().map(|&n| world.get::<JointHandle>(key(n)).copied()).collect();
    (bodies, joints)
}

/// The original at `t0`, the keys of its bodies, and its regions' bundles.
fn original(
    scene: fn(&mut Harness) -> Vec<StableKey>,
    t0: u32,
) -> (Harness, Vec<StableKey>, Vec<(RegionId, RegionBundle)>) {
    let mut h = harness(0);
    let bodies = scene(&mut h);
    h = h.run(t0);
    let bundles = REGIONS.iter().map(|&region| (region, bundle(h.world(), region))).collect();
    (h, bodies, bundles)
}

fn reloads_equal_a_fresh_process(
    scene: fn(&mut Harness) -> Vec<StableKey>,
    joints: usize,
    t0: u32,
    ticks: u32,
) {
    // A fresh process loading the save at t0 + 1, and the twin that never reloads.
    let (twin, bodies, bundles) = original(scene, t0);
    let fresh_load = fresh(t0).run_with(frame([], bundles.clone()));
    let fresh_handles = handles(&fresh_load, &bodies);
    assert!(fresh_handles.0.iter().all(Option::is_some));
    assert_eq!(fresh_handles.1.iter().filter(|handle| handle.is_some()).count(), joints);
    let fresh_hashes = hashes(fresh_load, ticks);
    let twin_hashes = hashes(twin.run(1), ticks);
    assert_ne!(twin_hashes, fresh_hashes, "the scene must depend on the solver's state");

    // sim's in-place reload: every region unloaded and loaded again in one frame.
    let (same, _, _) = original(scene, t0);
    let same = same.run_with(frame(REGIONS, bundles.clone()));
    assert_eq!(handles(&same, &bodies), fresh_handles, "t0 {t0}, one frame");
    assert_eq!(hashes(same, ticks), fresh_hashes, "t0 {t0}, one frame");

    // A client's re-join: `set_tick` between runs, then the full frame in the first step,
    // against a fresh client loading the same bundles at that tick.
    let (mut joined, _, _) = original(scene, t0);
    joined.world_mut().set_tick(Tick(t0 + REJOIN)).unwrap();
    let joined = joined.run_with(frame(REGIONS, bundles.clone()));
    let client = fresh(t0 + REJOIN).run_with(frame([], bundles.clone()));
    assert_eq!(handles(&joined, &bodies), handles(&client, &bodies), "t0 {t0}, re-join");
    assert_eq!(hashes(joined, ticks), hashes(client, ticks), "t0 {t0}, re-join");

    // Unloaded in one frame and loaded in the next, against a fresh process loading at
    // that tick.
    let (two, _, _) = original(scene, t0);
    let two = two.run_with(frame(REGIONS, [])).run_with(frame([], bundles.clone()));
    let fresh_later = fresh(t0 + 1).run_with(frame([], bundles));
    assert_eq!(handles(&two, &bodies), handles(&fresh_later, &bodies), "t0 {t0}, two frames");
    assert_eq!(hashes(two, ticks), hashes(fresh_later, ticks), "t0 {t0}, two frames");
}

/// `physics-api`'s README, "Bodies": a kinematic body saved on the tick of its last sweep
/// has that sweep's `Velocity` in its row, which no solver it is put into has. The twin that
/// goes on reports its stop; a world reloaded in place and a fresh process report the body
/// they were given, so all three hash equal at every tick though it never moves again.
#[test]
fn a_kinematic_body_saved_at_its_stop_rests_as_the_one_that_went_on() {
    const BODY: u64 = 1;
    const STOP: u32 = 5;
    let original = || {
        let mut h = harness(0);
        let body = (at(0, 0, 0), Velocity::ZERO, RigidBody::kinematic(), sphere());
        h.spawn(key(BODY), body);
        let sweep = Action::WriteTransform(at(1, 0, 0));
        h.script().at(STOP, When::Simulation, key(BODY), sweep);
        h.run(STOP)
    };
    let velocity = |h: &Harness| *h.world().get::<Velocity>(key(BODY)).unwrap();
    let twin = original();
    assert_ne!(velocity(&twin), Velocity::ZERO, "saved with its sweep's");
    let bundles: Vec<_> = REGIONS.map(|region| (region, bundle(twin.world(), region))).into();
    let twin = twin.run(1);
    assert_eq!(velocity(&twin), Velocity::ZERO);
    let went_on = hashes(twin, 10);
    let reloaded = original().run_with(frame(REGIONS, bundles.clone()));
    assert_eq!(hashes(reloaded, 10), went_on, "reloaded in place");
    assert_eq!(hashes(fresh(STOP).run_with(frame([], bundles)), 10), went_on, "a fresh process");
}

/// `physics-api`'s README, "Bodies": a row keeps the `Velocity` it had while its body was
/// fixed or a collider alone. Made kinematic with it, in the tick's simulation or after its
/// step, the body is reported where it stands, so the world hashes as one loaded from a save
/// taken on that tick or later, whose solver is given a kinematic body with that velocity.
#[test]
fn a_body_made_kinematic_rests_as_one_loaded_from_a_save_made_since() {
    const FIXED: u32 = 3;
    const MADE: u32 = 5;
    let own = key(1);
    // Whole units each tick, so the body stands where the solver's rounding is nothing.
    let thrown = Velocity { linear: Vec3::new(f(60.0), f(0.0), f(0.0)), angular: Vec3::ZERO };
    let fixed_first = [(FIXED, RigidBody::fixed()), (MADE, RigidBody::kinematic())];
    let cases = [
        ("a thrown body, fixed first", Some(floating()), &fixed_first[..]),
        ("a thrown body", Some(floating()), &fixed_first[1..]),
        ("a collider alone", None, &fixed_first[1..]),
    ];
    let velocity = |h: &Harness| *h.world().get::<Velocity>(own).unwrap();
    for (what, body, changes) in cases {
        for when in [When::Simulation, When::Post] {
            for save in [MADE, MADE + 3] {
                let mut h = harness(0);
                match body {
                    Some(body) => h.spawn(own, (at(0, 0, 0), thrown, body, sphere())),
                    None => h.spawn(own, (at(0, 0, 0), thrown, sphere())),
                }
                for &(tick, body) in changes {
                    h.script().at(tick, when, own, Action::SetBody(own, body));
                }
                h = h.run(MADE - 1);
                assert_eq!(velocity(&h), thrown, "{what}: the row's before the change");
                h = h.run(save + 1 - MADE);
                let bundles: Vec<_> =
                    REGIONS.map(|region| (region, bundle(h.world(), region))).into();
                h = h.run(1);
                assert_eq!(velocity(&h), Velocity::ZERO, "{what}: it stands");
                let resumed = fresh(save).run_with(frame([], bundles));
                let (went_on, resumed) = (hashes(h, 5), hashes(resumed, 5));
                assert_eq!(resumed, went_on, "{what}, saved at {save}");
            }
        }
    }
}

#[test]
fn a_stack_reloaded_in_place_equals_a_fresh_process() {
    for t0 in [30, 60] {
        reloads_equal_a_fresh_process(stack, 0, t0, 180);
    }
}

#[test]
fn a_pile_with_joints_reloaded_in_place_equals_a_fresh_process() {
    reloads_equal_a_fresh_process(pile, 2, 60, 120);
}

/// A character at a portal, a plain-value carrier the post stage arms (a stand-in for the
/// contact that decides it) and the next tick's simulation stage acts on (D126).
#[component(key = "test::portal", persistent, replicated)]
pub struct Portal(#[field(id = 1)] pub u32);

/// When the character reaches the portal, and where the portal leads: a fixed destination,
/// as a level's cooked data would give it.
const PORTAL_TICK: u32 = 10;
const CHARACTER: u64 = 5;
const CRATE: u64 = 6;

fn exit() -> Transform {
    Transform::at(Vec3::new(f(3.0), f(0.41), f(0.0)))
}

#[system(name = "test::enter_portal", worlds = [server, prediction])]
fn enter_portal(now: Res<CurrentTick>, portal: Mut<Portal>) {
    if now.get().0 == PORTAL_TICK {
        portal.0 = 1;
    }
}

/// The character's own kernel records the teleport on itself.
#[system(name = "test::go_through", worlds = [server, prediction])]
fn go_through(key: StableKeyOf, portal: Mut<Portal>, physics: ChannelWriter<PhysicsCommands>) {
    if portal.0 != 0 {
        physics.teleport(*key, exit());
        portal.0 = 0;
    }
}

fn portal_types(types: &mut TypeTable) -> lactose_core::Result<()> {
    types.register::<Portal>().map(|_| ())
}

fn portal_systems(registration: &mut Registration) {
    registration.stage(Stage::Simulation).add(&GO_THROUGH);
    registration.stage(Stage::Post).add(&ENTER_PORTAL);
}

/// The character and the crate after `PORTAL_TICK + 3` ticks, and the crate before the
/// character moved: through a `Transform` written in `Stage::Post`, or through the
/// carrier.
fn through_the_portal(carried: bool) -> (Transform, Option<Teleported>, Transform, Transform) {
    let mut options = Options::new(WorldKind::Server);
    options.game = Some(Game { types: portal_types, systems: portal_systems });
    let mut h = options.build_with(rapier(), CallLog::default());
    let other = RegionConfig { id: OTHER_REGION, seed: 2, mode: RegionMode::Simulated };
    h.world_mut().create_region(other).unwrap();
    floor(&mut h);
    let at = |x: f64, y: f64| Transform::at(Vec3::new(f(x), f(y), f(0.0)));
    let cube = || Collider::new(Shape::cuboid(Vec3::new(f(0.4), f(0.4), f(0.4))));
    // The kinematic character, and a crate touching its +x face.
    let (pose, kinematic) = (at(-3.0, 0.41), RigidBody::kinematic());
    if carried {
        h.spawn(key(CHARACTER), (pose, Velocity::ZERO, kinematic, cube(), Portal(0)));
    } else {
        h.spawn(key(CHARACTER), (pose, Velocity::ZERO, kinematic, cube()));
        h.script().at(
            PORTAL_TICK,
            When::Post,
            key(CHARACTER),
            Action::SetTransform(key(CHARACTER), exit()),
        );
    }
    h.spawn(key(CRATE), (at(-2.2, 0.4), Velocity::ZERO, RigidBody::dynamic(), cube()));
    h = h.run(PORTAL_TICK);
    let crate_before = *h.world().get::<Transform>(key(CRATE)).unwrap();
    h = h.run(3);
    let world = h.world();
    (
        *world.get::<Transform>(key(CHARACTER)).unwrap(),
        world.get::<Teleported>(key(CHARACTER)).copied(),
        crate_before,
        *world.get::<Transform>(key(CRATE)).unwrap(),
    )
}

/// Review probe s2 (D126): a kinematic body given a `Transform` through `Commands::set`
/// in `Stage::Post` is swept to it through a crate touching its face, which is thrown;
/// a `Teleport` recorded in the next tick's `Stage::Simulation` by the body's own kernel,
/// from a carrier the post stage armed, places it, and the crate stays at rest.
#[test]
fn a_post_stage_transform_write_sweeps_where_a_carried_teleport_places() {
    let (character, teleported, before, after) = through_the_portal(false);
    assert_eq!(character.translation.x, exit().translation.x);
    assert_eq!(teleported, None, "a sweep is not a teleport");
    assert!(after.translation.x - before.translation.x > f(5.0), "thrown: {after:?}");

    let (character, teleported, before, after) = through_the_portal(true);
    assert_eq!(character.translation.x, exit().translation.x);
    assert_eq!(teleported, Some(Teleported(Tick(PORTAL_TICK + 1))));
    assert!((after.translation.x - before.translation.x).abs() < f(0.05), "moved: {after:?}");
}

// ---- A region's collision (D174) ----

/// A flat sheet of two triangles at height zero, eight units square, from `x0` along x.
fn sheet(x0: i32) -> lactose_physics_api::MeshSource {
    let corner =
        |x: i32, z: i32| Vec3::new(Scalar::from_i32(x0 + x), Scalar::ZERO, Scalar::from_i32(z));
    lactose_physics_api::MeshSource {
        vertices: vec![corner(0, 0), corner(8, 0), corner(0, 8), corner(8, 8)],
        triangles: vec![[0, 3, 1], [0, 2, 3]],
        surface: lactose_physics_api::MeshSurface::default(),
    }
}

/// Region one's sheet from the origin and region two's beside it, each built by this
/// backend's builder as a store loads it, and the tables that pin them.
fn sheets() -> [(RegionId, lactose_asset_api::PinnedTable); 2] {
    use lactose_asset_api::{Loader, UntypedHandle};
    let loader =
        lactose_physics_api::CollisionMeshLoader::new(lactose_physics_rapier::mesh_builder());
    [(REGION, 0), (OTHER_REGION, 8)].map(|(region, x0)| {
        let mut bytes = Vec::new();
        sheet(x0).encode(&mut bytes).unwrap();
        let loaded = loader.load(&bytes, &[]).unwrap();
        let id = lactose_physics_api::collision_asset(region).id();
        (region, table(&[UntypedHandle::new(id, version(1), loaded)]))
    })
}

/// Balls rolling along z on both sheets, eight on each.
fn rolling(h: &mut Harness) {
    for (region, x0) in [(REGION, 0), (OTHER_REGION, 8)] {
        for n in 0..8_i32 {
            let place = Vec3::new(
                f(f64::from(x0 + 1 + n % 4 * 2)),
                f(0.5 + f64::from(n % 3)),
                f(f64::from(1 + n / 4 * 3)),
            );
            let rolling =
                Velocity { linear: Vec3::new(f(0.0), f(0.0), f(1.5)), angular: Vec3::ZERO };
            let ball = Collider::new(Shape::sphere(Scalar::HALF));
            let k = key(100 + 10 * region.0 + u64::try_from(n).unwrap());
            h.world_mut()
                .spawn(k, region, (Transform::at(place), rolling, RigidBody::dynamic(), ball))
                .unwrap();
        }
    }
}

/// The world hash and the physics bytes' hash now and after each of `ticks` further ticks.
fn bits(mut h: Harness, ticks: u32) -> Vec<(u32, u64, u64)> {
    let now = |h: &Harness| {
        let physics = lactose_physics_api::snapshot(h.world()).unwrap().hash();
        (h.tick(), h.simulation.hash().unwrap(), physics)
    };
    let mut bits = vec![now(&h)];
    for _ in 0..ticks {
        h = h.run(1);
        bits.push(now(&h));
    }
    bits
}

/// The world hashes of `bits`.
fn worlds(bits: &[(u32, u64, u64)]) -> Vec<(u32, u64)> {
    bits.iter().map(|&(tick, world, _)| (tick, world)).collect()
}

#[test]
fn a_reload_in_place_over_a_collision_is_a_fresh_process() {
    // Not a multiple of 8: with no body the reloaded solver keeps its broad phase's count of
    // the steps taken, and when few leaves move among many Rapier runs the broad phase's
    // optimiser only on steps whose count is a multiple of 8 (`broad_phase_bvh/update.rs`),
    // so a reload off that cycle is the one whose later steps could differ from a fresh
    // process's. `few_movers_among_many_...` below reaches that rule.
    const T0: u32 = 37;
    const TICKS: u32 = 120;
    for with_bodies in [true, false] {
        // Bodies from the start, or none until the frame after the reload, when the same
        // balls are spawned into both worlds compared.
        let original = || {
            let mut h = harness(0);
            if with_bodies {
                rolling(&mut h);
            }
            h = h.run_with(tables(sheets())).run(T0 - 1);
            assert_eq!(h.physics().collision_stats().bound, 2);
            let bundles: Vec<_> =
                REGIONS.iter().map(|&region| (region, bundle(h.world(), region))).collect();
            (h, bundles)
        };
        let then = |mut h: Harness| {
            if !with_bodies {
                rolling(&mut h);
            }
            bits(h, TICKS)
        };
        let (twin, bundles) = original();
        let fresh_load = fresh(T0).run_with(frame([], bundles.clone()));
        assert_eq!(fresh_load.physics().collision_stats().bound, 2);
        let fresh_bits = then(fresh_load);
        if with_bodies {
            let twin = then(twin.run(1));
            assert_ne!(worlds(&twin), worlds(&fresh_bits), "the scene must depend on the solver");
        }

        // In place: every region unloaded and loaded again in one frame. With no body the
        // sync sees no reload and nothing bound changes, so nothing restores the setup
        // bytes; Rapier's broad phase counts the steps it has taken, so the backend's bytes
        // then differ from a fresh process's while the world hashes do not, as for an
        // emptied solver with no collision (D124's tests compare world hashes).
        let (same, _) = original();
        let same = then(same.run_with(frame(REGIONS, bundles.clone())));
        if with_bodies {
            assert_eq!(same, fresh_bits, "bodies, one frame");
        } else {
            assert_eq!(worlds(&same), worlds(&fresh_bits), "no body, one frame");
        }

        // Regions arriving in descending order: every region unloaded and region two's
        // bundle loaded in one frame, region one's in the next, against a fresh process
        // loading them so.
        let (two, _) = original();
        let [ours, theirs] = [bundles[0].clone(), bundles[1].clone()];
        let two =
            two.run_with(frame(REGIONS, [theirs.clone()])).run_with(frame([], [ours.clone()]));
        let later = fresh(T0).run_with(frame([], [theirs])).run_with(frame([], [ours]));
        assert_eq!(then(two), then(later), "bodies {with_bodies}, descending");
    }

    // With no body, collisions bound in descending order are the solver of those bound in
    // ascending order, bit for bit, before and after a body arrives.
    let [ours, theirs] = sheets();
    let ascending = harness(0).run_with(tables([ours.clone()])).run_with(tables([theirs.clone()]));
    let descending = harness(0).run_with(tables([theirs])).run_with(tables([ours]));
    assert_eq!(ascending.physics().collision_stats().bound, 2);
    let [ascending, descending] = [ascending, descending].map(|mut h| {
        rolling(&mut h);
        bits(h, TICKS)
    });
    assert_eq!(ascending, descending, "no body, either order");
}

/// The tiles of the few-movers scene: 16 by 16 fixed tiles of half a unit over region one's
/// sheet, whose tops are the sheet's height.
const TILES: u64 = 1000;
/// The few-movers scene's fixed posts, far away, removed five at a time.
const POSTS: u64 = 5000;

/// Few movers among many leaves: 256 fixed tiles over the sheet, 40 fixed posts far from
/// it, and sixteen balls, each dropped onto a corner of four tiles from heights 0.1 m
/// apart and moving off across the seams. A falling ball meets its tiles in the step their
/// pairs are made, where a rolling one meets the next tile steps after the pair: so the
/// landings, on consecutive steps that cover every phase of the broad phase's eight-step
/// cycle, are where a pair made a step late or in another order would change the world.
/// Sixteen movers keep the broad phase in its moderate regime: 16 times 16 is under its
/// 314 leaves (the tiles, the posts, the balls and the two bound regions' meshes), and five
/// removals times 64 over them.
fn few_movers(h: &mut Harness) {
    let tile = Collider::new(Shape::cuboid(Vec3::new(f(0.25), f(0.1), f(0.25))));
    for i in 0..16_u32 {
        for j in 0..16_u32 {
            let place =
                Vec3::new(f(0.25 + 0.5 * f64::from(i)), f(-0.1), f(0.25 + 0.5 * f64::from(j)));
            h.spawn(key(TILES + u64::from(i * 16 + j)), (Transform::at(place), tile));
        }
    }
    let post = Collider::new(Shape::cuboid(Vec3::new(f(0.3), f(0.3), f(0.3))));
    for p in 0..40_u32 {
        let place = Vec3::new(f(100.0 + 2.0 * f64::from(p)), f(-50.0), f(100.0));
        h.spawn(key(POSTS + u64::from(p)), (Transform::at(place), post));
    }
    for n in 0..16_u32 {
        let place = Vec3::new(
            f(1.5 + 1.5 * f64::from(n % 4)),
            f(0.21 + 0.1 * f64::from(n)),
            f(1.5 + 1.5 * f64::from(n / 4)),
        );
        // Six directions about a seventh of a turn apart.
        let [x, z] = [[8, 0], [5, 6], [-1, 8], [-7, 3], [-6, -4], [2, -7]][n as usize % 6];
        let rolling = Velocity {
            linear: Vec3::new(f(f64::from(x) / 5.0), f(0.0), f(f64::from(z) / 5.0)),
            angular: Vec3::ZERO,
        };
        let ball = Collider::new(Shape::sphere(f(0.2)));
        h.spawn(
            key(10 + u64::from(n)),
            (Transform::at(place), rolling, RigidBody::dynamic(), ball),
        );
    }
}

/// The world hash now and after each of `ticks` further ticks, five posts despawned at once
/// every 40 ticks, so the optimiser's every-eighth-step rule decides when it runs.
fn few_movers_hashes(mut h: Harness, ticks: u32) -> Vec<(u32, u64)> {
    let mut hashes = vec![(h.tick(), h.simulation.hash().unwrap())];
    for t in 0..ticks {
        if t % 40 == 7 && t / 40 < 8 {
            for p in 0..5 {
                h.world_mut().despawn(key(POSTS + u64::from(t / 40 * 5 + p))).unwrap();
            }
        }
        h = h.run(1);
        hashes.push((h.tick(), h.simulation.hash().unwrap()));
    }
    hashes
}

/// The reviewer's case of a reload in place with no body over a collision: few leaves move
/// among many, where Rapier's broad phase runs its optimiser on every eighth step alone,
/// and the reloaded solver has kept its count of the steps taken. After the reload the
/// scene is spawned into it and into a fresh process loading the same bundles, at a tick
/// off the eight-step cycle and at one on it, and the world hashes are equal tick for tick.
#[test]
fn few_movers_among_many_after_a_reload_in_place_over_a_collision_are_a_fresh_process() {
    const TICKS: u32 = 320;
    for t0 in [37, 43, 48] {
        let original = || {
            let h = harness(0).run_with(tables(sheets())).run(t0 - 1);
            assert_eq!(h.physics().collision_stats().bound, 2);
            let bundles: Vec<_> =
                REGIONS.iter().map(|&region| (region, bundle(h.world(), region))).collect();
            (h, bundles)
        };
        let then = |mut h: Harness| {
            few_movers(&mut h);
            few_movers_hashes(h, TICKS)
        };
        let (same, bundles) = original();
        let fresh_load = then(fresh(t0).run_with(frame([], bundles.clone())));
        let same = then(same.run_with(frame(REGIONS, bundles)));
        assert_eq!(same, fresh_load, "t0 {t0}");
    }
}
