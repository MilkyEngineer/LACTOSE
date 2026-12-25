//! What stands still stays so (D203): 23 arrangements of crates, stacks by height and lean, a
//! wall, a pyramid, crates alone and a heap, left until they sleep and then stepped for 6,000
//! ticks, in none of which the backend reports a body. A body is reported while it is awake, so
//! no step wakes one and none moves.

#![forbid(unsafe_code)]

use crate::support;

use lactose_core::Tick;
use lactose_math::{Quat, Scalar};
use lactose_physics_api::{
    Collider, PhysicsConfig, RigidBody, Shape, StepInput, StepOutput, Transform,
};
use support::*;

/// The ticks each arrangement is watched for, a hundred seconds.
const WATCHED: u32 = 6_000;

fn cube() -> Collider {
    Collider::new(Shape::cuboid(v(0.4, 0.4, 0.4)))
}

/// Puts the arrangement on a floor, steps it for `settling` ticks and then watches it.
fn stays_at_rest(name: &str, settling: u32, crates: &[(Transform, Collider)]) {
    let gravity = PhysicsConfig::default().gravity;
    let mut b = backend(1);
    let ground = Collider::new(Shape::cuboid(v(500.0, 1.0, 500.0)));
    create(&mut *b, key(1), None, Some(ground), at(0.0, -1.0, 0.0));
    for (n, &(place, collider)) in (10..).zip(crates) {
        create(&mut *b, key(n), Some(RigidBody::dynamic()), Some(collider), place);
    }
    for tick in 1..=settling + WATCHED {
        let input = StepInput { tick: Tick(tick), dt: s(1.0 / 60.0), gravity, commands: &[] };
        let mut output = StepOutput::default();
        b.step(&input, &mut output);
        assert!(
            tick <= settling || output.bodies.is_empty(),
            "{name}: awake {} ticks after it settled: {:?}",
            tick - settling,
            output.bodies
        );
    }
}

/// `count` cubes, each `lean` metres aside of the one under it.
fn stack(count: u32, lean: f64) -> Vec<(Transform, Collider)> {
    let place = |i: u32| at(lean * f64::from(i), 0.4 + 0.8 * f64::from(i), 0.0);
    (0..count).map(|i| (place(i), cube())).collect()
}

#[test]
fn stacks_stay_at_rest() {
    for lean in [0.0, 0.02, 0.05] {
        for count in [2, 3, 5, 8, 10, 15] {
            stays_at_rest(&format!("{count} at a lean of {lean}"), 899, &stack(count, lean));
        }
    }
    stays_at_rest("ten at a lean of 0.07", 600, &stack(10, 0.07));
}

#[test]
fn a_wall_and_a_pyramid_stay_at_rest() {
    let brick = Collider::new(Shape::cuboid(v(0.4, 0.2, 0.2)));
    let bricks: Vec<_> = (0..80_i32)
        .map(|i| {
            let (row, column) = (i / 8, f64::from(i.rem_euclid(8)));
            let shift = if row % 2 == 0 { 0.0 } else { 0.4 };
            (at(0.81 * column + shift, 0.2 + 0.4 * f64::from(row), 0.0), brick)
        })
        .collect();
    stays_at_rest("a wall", 1_499, &bricks);
    let courses: Vec<_> = (0..10_u32)
        .flat_map(|row| (0..10 - row).map(move |column| (f64::from(row), f64::from(column))))
        .map(|(row, column)| (at(0.82 * column + 0.41 * row, 0.4 + 0.8 * row, 0.0), cube()))
        .collect();
    stays_at_rest("a pyramid", 1_499, &courses);
}

#[test]
fn crates_alone_and_a_heap_stay_at_rest() {
    let alone: Vec<_> = (0..300_u32)
        .map(|i| (at(2.0 * f64::from(i % 20), 0.4, 2.0 * f64::from(i / 20)), cube()))
        .collect();
    stays_at_rest("crates alone", 1_499, &alone);
    let heap: Vec<_> = (0..100_u32)
        .map(|i| {
            let [column, layer, row] = [i % 3, i / 9, (i / 3) % 3].map(f64::from);
            let [aside, along] = [i % 7, i % 5].map(f64::from);
            let place = v(column + 0.05 * aside, 0.6 + layer, row + 0.04 * along);
            let turn = Quat::from_rotation_y(s(0.37) * Scalar::from_u32(i));
            (Transform::new(place, turn), cube())
        })
        .collect();
    stays_at_rest("a heap", 1_499, &heap);
}
