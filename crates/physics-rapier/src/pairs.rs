//! The order of a contact pair, and the colours a removed collider gives back (`README.md`, "The
//! order of a pair" and "A collider that leaves"; D203), read in the narrow phase, since no
//! public reading shows either.

use std::sync::Arc;

use lactose_asset_api::AssetVersion;
use lactose_core::{NetId, PlayerId, PredictionKey, StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{
    BodyDesc, BodyType, Collider, MeshBuilder, MeshSource, MeshSurface, MeshVersion,
    PhysicsBackend, RigidBody, Shape, StepInput, StepOutput, Transform, Velocity, collision_asset,
    collision_key,
};
use rapier3d_f64::geometry::{ColliderHandle, PairContacts};

use crate::backend::Rapier;
use crate::book::Key;
use crate::convert::{collider_code, collider_key};

/// The colour the narrow phase gives a contact with a collider that does not move, and the one
/// it gives a contact between two bodies, when the bodies have none taken.
const FIRST_COLOURS: [u8; 2] = [127, 0];

fn key(n: u64) -> StableKey {
    StableKey::Net(NetId::cooked(n))
}

fn s(value: f64) -> Scalar {
    Scalar::from_f64(value)
}

fn at(x: f64, y: f64) -> Transform {
    Transform::at(Vec3::new(s(x), s(y), Scalar::ZERO))
}

#[expect(
    clippy::disallowed_methods,
    reason = "the test builds the solver pool that lactose-app builds in a shipped binary"
)]
fn backend() -> Rapier {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    Rapier::new(Arc::new(pool))
}

/// A step without gravity, so that a body stays about where a test puts it.
fn step(backend: &mut Rapier, tick: &mut u32) {
    *tick += 1;
    let input =
        StepInput { tick: Tick(*tick), dt: s(1.0 / 60.0), gravity: Vec3::ZERO, commands: &[] };
    backend.step(&input, &mut StepOutput::default());
}

/// A box one metre high and twice `half` wide, its middle at height `y`.
fn create(backend: &mut Rapier, key: StableKey, body: Option<RigidBody>, half: f64, y: f64) {
    let collider = Collider::new(Shape::cuboid(Vec3::new(s(half), Scalar::HALF, s(half))));
    let desc = BodyDesc {
        body,
        collider: Some(&collider),
        transform: &at(0.0, y),
        velocity: None,
        frozen: false,
    };
    backend.create_body(key, &desc).unwrap();
}

/// A flat square around the origin at height zero, bound under region one's key.
fn bind(backend: &mut Rapier) -> StableKey {
    let corner = |x: i32, z: i32| Vec3::new(Scalar::from_i32(x), Scalar::ZERO, Scalar::from_i32(z));
    let source = MeshSource {
        vertices: vec![corner(-8, -8), corner(8, -8), corner(-8, 8), corner(8, 8)],
        triangles: vec![[0, 3, 1], [0, 2, 3]],
        surface: MeshSurface::default(),
    };
    let version = MeshVersion {
        asset: collision_asset(RegionId(1)).id(),
        version: AssetVersion::from_bits(1).unwrap(),
    };
    let key = collision_key(RegionId(1));
    let mesh = crate::mesh::Builder.build(source).unwrap();
    backend.bind_collision(key, version, MeshSurface::default(), &mesh).unwrap();
    key
}

/// The keys of each contact pair's colliders, in the narrow phase's order.
fn pairs(backend: &Rapier) -> Vec<[StableKey; 2]> {
    let world = &backend.world;
    let key = |handle: ColliderHandle| collider_key(world.colliders[handle].user_data).unwrap();
    world.narrow_phase.contact_pairs().map(|p| [key(p.collider1), key(p.collider2)]).collect()
}

/// The one contact pair's keys.
fn pair(backend: &Rapier) -> [StableKey; 2] {
    let pairs = pairs(backend);
    assert_eq!(pairs.len(), 1, "{pairs:?}");
    pairs[0]
}

/// What stands, in the test of the order.
#[derive(Clone, Copy, Debug)]
enum Standing {
    /// A collider without a `RigidBody` row.
    Collider,
    /// A body whose row is fixed.
    Fixed,
    /// A region's collision.
    Mesh,
}

#[test]
fn what_stands_is_first_in_a_pair_whatever_the_keys() {
    let predicted = StableKey::Predicted(PredictionKey {
        player: PlayerId(1),
        input_tick: Tick(7),
        ordinal: 0,
    });
    for standing in [Standing::Collider, Standing::Fixed, Standing::Mesh] {
        // The mover's key under and over what stands, and either met first, so that neither the
        // keys nor the arena's order could answer for the kind.
        for mover in [key(1), predicted] {
            for mover_first in [false, true] {
                let case = format!("{standing:?}, {mover:?}, mover first {mover_first}");
                let (mut b, mut tick) = (backend(), 0);
                let mut ground = key(1_000);
                if mover_first {
                    create(&mut b, mover, Some(RigidBody::dynamic()), 0.5, 0.49);
                    step(&mut b, &mut tick);
                }
                match standing {
                    Standing::Collider => create(&mut b, ground, None, 5.0, -0.5),
                    Standing::Fixed => {
                        create(&mut b, ground, Some(RigidBody::fixed()), 5.0, -0.5);
                    }
                    Standing::Mesh => ground = bind(&mut b),
                }
                step(&mut b, &mut tick);
                if !mover_first {
                    create(&mut b, mover, Some(RigidBody::dynamic()), 0.5, 0.49);
                    step(&mut b, &mut tick);
                }
                assert_eq!(pair(&b), [ground, mover], "{case}");
            }
        }
    }
}

#[test]
fn of_two_that_move_the_lower_key_is_first() {
    for first in [1, 2] {
        // A body its region freezes is fixed in the solver, and its pair does not say so.
        for frozen in [false, true] {
            let (mut b, mut tick) = (backend(), 0);
            for n in [first, 3 - first] {
                let y = if n == 1 { 0.0 } else { 0.99 };
                create(&mut b, key(n), Some(RigidBody::dynamic()), 0.5, y);
                b.set_frozen(key(n), frozen && n == 2);
                step(&mut b, &mut tick);
            }
            assert_eq!(pair(&b), [key(1), key(2)], "{first} first, frozen {frozen}");
        }
    }
}

/// The first gap (`README.md`, "Known gaps"): a kinematic body does not stand, so what rests on
/// a platform is first or second in its pair by key.
#[test]
fn a_kinematic_platform_is_ordered_by_key() {
    for (platform, rider) in [(1, 2), (2, 1)] {
        let (mut b, mut tick) = (backend(), 0);
        create(&mut b, key(platform), Some(RigidBody::kinematic()), 5.0, -0.5);
        create(&mut b, key(rider), Some(RigidBody::dynamic()), 0.5, 0.49);
        step(&mut b, &mut tick);
        assert_eq!(pair(&b), [key(1), key(2)], "platform {platform}");
    }
}

/// The second gap: a body changed between standing and moving keeps the order its pairs have
/// until they part, where a world that met it as it is now has the other.
#[test]
fn a_body_that_changes_kind_keeps_its_pairs_order_until_they_part() {
    let (changed, other) = (key(9), key(1));
    let kinds = [None, Some(RigidBody::fixed()), Some(RigidBody::dynamic())];
    let stands = |kind: Option<RigidBody>| kind.is_none_or(|row| row.body_type == BodyType::Fixed);
    let ordered = |stands: bool| if stands { [changed, other] } else { [other, changed] };
    for (i, from) in kinds.into_iter().enumerate() {
        for (j, to) in kinds.into_iter().enumerate() {
            let case = format!("kind {i} made kind {j}");
            let (mut b, mut tick) = (backend(), 0);
            create(&mut b, changed, from, 0.5, 0.0);
            create(&mut b, other, Some(RigidBody::dynamic()), 0.5, 0.99);
            step(&mut b, &mut tick);
            assert_eq!(pair(&b), ordered(stands(from)), "{case}: met");

            b.set_body(changed, to.as_ref());
            step(&mut b, &mut tick);
            assert_eq!(pair(&b), ordered(stands(from)), "{case}: the order it had");
            // The collider says what it is now, and the bytes read back.
            let handle = b.book.bodies[&Key(changed)].live.unwrap().collider.unwrap();
            assert_eq!(
                b.world.colliders[handle].user_data,
                collider_code(changed, stands(to)),
                "{case}"
            );
            let mut bytes = Vec::new();
            b.snapshot(&mut bytes).unwrap();
            b.restore(&bytes).unwrap();

            b.set_transform(other, &at(0.0, 40.0));
            step(&mut b, &mut tick);
            assert!(pairs(&b).is_empty(), "{case}: apart");
            b.set_transform(changed, &at(0.0, 0.0));
            b.set_transform(other, &at(0.0, 0.99));
            b.set_velocity(other, &Velocity::ZERO);
            step(&mut b, &mut tick);
            assert_eq!(pair(&b), ordered(stands(to)), "{case}: met again");
        }
    }
}

/// Many pairs new in one step, between bodies the world met in one order and in the other: the
/// pairs stand in one order, the ground's first, then by the lower key and the higher.
#[test]
fn a_steps_new_pairs_are_in_the_order_of_their_keys() {
    const BODIES: u64 = 40;
    let ground = key(500);
    let together = |order: &[u64]| {
        let (mut b, mut tick) = (backend(), 0);
        for (i, &n) in (0_u32..).zip(order) {
            create(&mut b, key(n), Some(RigidBody::dynamic()), 0.5, 100.0 + 50.0 * f64::from(i));
            step(&mut b, &mut tick);
        }
        create(&mut b, ground, None, 5.0, -0.5);
        step(&mut b, &mut tick);
        assert!(pairs(&b).is_empty(), "apart");
        for &n in order {
            b.set_transform(key(n), &at(0.0, 0.45));
        }
        step(&mut b, &mut tick);
        pairs(&b)
    };
    let up: Vec<u64> = (1..=BODIES).collect();
    let down: Vec<u64> = up.iter().rev().copied().collect();
    let expected: Vec<[StableKey; 2]> = up
        .iter()
        .map(|&n| [ground, key(n)])
        .chain(up.iter().flat_map(|&n| (n + 1..=BODIES).map(move |m| [key(n), key(m)])))
        .collect();
    assert_eq!(together(&up), expected);
    assert_eq!(together(&down), expected);
}

/// A gap of the order (`README.md`, "Known gaps"): a sensor's overlaps that become contacts when
/// it is made solid stand with the last met first, past the sort of a step's new pairs. A slab
/// that was solid when the same bodies met it, one after another, has the first met first.
#[test]
fn a_sensor_made_solid_has_its_pairs_from_the_last_met_to_the_first() {
    const BODIES: u64 = 5;
    let slab = key(500);
    let solid = Collider::new(Shape::cuboid(Vec3::new(s(8.0), Scalar::HALF, s(8.0))));
    let place = |n: u64, y: f64| at(2.0 * f64::from(u32::try_from(n).unwrap()) - 6.0, y);
    let met = |order: &[u64], collider: &Collider| {
        let (mut b, mut tick) = (backend(), 0);
        for &n in order {
            create(&mut b, key(n), Some(RigidBody::dynamic()), 0.3, 50.0);
            b.set_transform(key(n), &place(n, 50.0));
        }
        let ground = at(0.0, -0.5);
        let desc = BodyDesc {
            body: None,
            collider: Some(collider),
            transform: &ground,
            velocity: None,
            frozen: false,
        };
        b.create_body(slab, &desc).unwrap();
        step(&mut b, &mut tick);
        for &n in order {
            b.set_transform(key(n), &place(n, 0.45));
            step(&mut b, &mut tick);
        }
        b.set_collider(slab, Some(&solid));
        step(&mut b, &mut tick);
        pairs(&b)
    };
    let up: Vec<u64> = (1..=BODIES).collect();
    let down: Vec<u64> = up.iter().rev().copied().collect();
    let by_key: Vec<[StableKey; 2]> = up.iter().map(|&n| [slab, key(n)]).collect();
    let against: Vec<[StableKey; 2]> = by_key.iter().rev().copied().collect();
    let sensor = solid.sensor();
    assert_eq!(met(&up, &sensor), against);
    assert_eq!(met(&down, &sensor), by_key);
    assert_eq!(met(&up, &solid), by_key);
    assert_eq!(met(&down, &solid), against);
}

/// The solver colour of the touching pair of `one` and `two`, read off what its first manifold
/// prints: Rapier gives it to no caller.
fn colour(backend: &Rapier, one: StableKey, two: StableKey) -> u8 {
    let world = &backend.world;
    let key = |handle: ColliderHandle| collider_key(world.colliders[handle].user_data).unwrap();
    let pair = world
        .narrow_phase
        .contact_pairs()
        .find(|pair| {
            let keys = [key(pair.collider1), key(pair.collider2)];
            keys == [one, two] || keys == [two, one]
        })
        .expect("a pair");
    let PairContacts::Rigid(contacts) = &pair.contacts else { panic!("a rigid pair") };
    let manifold = contacts.manifolds.first().expect("the pair touches");
    let printed = format!("{:?}", manifold.data);
    let (_, colour) = printed.split_once("solver_color: ").expect("the manifold's colour");
    colour.split(',').next().unwrap().parse().unwrap()
}

/// Two hundred colliders removed one after another from under one body, by each call that removes
/// one, leave the body no colour taken: its next contacts get the first of each kind.
#[test]
fn a_body_under_which_two_hundred_colliders_are_removed_has_no_colour_taken() {
    let (body, beside, floor) = (key(1), key(2), key(3));
    let (mut b, mut tick) = (backend(), 0);
    create(&mut b, body, Some(RigidBody::dynamic()), 0.5, 0.49);
    let hold = |b: &mut Rapier| {
        b.set_transform(body, &at(0.0, 0.49));
        b.set_velocity(body, &Velocity::ZERO);
    };
    let next = |b: &mut Rapier, tick: &mut u32| {
        create(b, floor, None, 5.0, -0.5);
        create(b, beside, Some(RigidBody::dynamic()), 0.5, 1.48);
        hold(b);
        step(b, tick);
        let colours = [colour(b, body, floor), colour(b, body, beside)];
        b.remove_body(floor);
        b.remove_body(beside);
        step(b, tick);
        colours
    };
    assert_eq!(next(&mut b, &mut tick), FIRST_COLOURS, "before");
    for n in 0..200_u64 {
        let mut under = key(1_000 + n);
        match n % 4 {
            0 => create(&mut b, under, None, 5.0, -0.5),
            1 => under = bind(&mut b),
            _ => create(&mut b, under, Some(RigidBody::dynamic()), 5.0, -0.5),
        }
        hold(&mut b);
        step(&mut b, &mut tick);
        // Touching when it goes, so it had a colour to give back.
        colour(&b, body, under);
        match n % 4 {
            1 => b.unbind_collision(under),
            3 => b.set_collider(under, None),
            _ => b.remove_body(under),
        }
    }
    step(&mut b, &mut tick);
    assert_eq!(next(&mut b, &mut tick), FIRST_COLOURS, "after");
}
