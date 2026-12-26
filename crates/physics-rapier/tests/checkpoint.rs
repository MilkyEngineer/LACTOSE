//! A journal checkpoint's physics bytes through this backend (`physics-api`'s README, "The
//! checkpoint's bytes"): a world taken with contacts live, on a region's mesh and between
//! bodies, some asleep, and restored in a fresh process on another pool, steps bit for bit as
//! the one it was taken of; the same rows loaded with nothing restored do not.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use crate::common;
use crate::support::{backend, s, v};

use common::*;
use lactose_asset_api::UntypedHandle;
use lactose_ecs::WorldKind;
use lactose_physics_api::conformance::terrain;
use lactose_physics_api::{
    Collider, CollisionMesh, RigidBody, Shape, Transform, Velocity, checkpoint, collision_asset,
    restore_checkpoint, snapshot,
};
use lactose_physics_rapier::mesh_builder;

/// The world's hash, its physics snapshot's hash and its rows after each of `ticks` ticks.
fn onwards(mut h: Harness, ticks: u32) -> Vec<(u64, u64, Vec<Row>)> {
    let mut seen = Vec::new();
    for _ in 0..ticks {
        h = h.run(1);
        let physics = snapshot(h.world()).unwrap().hash();
        seen.push((h.simulation.hash().unwrap(), physics, rows(h.world())));
    }
    seen
}

/// Stacks of two crates and rolling balls on the terrain mesh, on `threads` threads.
fn recorded(threads: usize, ticks: u32) -> Harness {
    let mesh: CollisionMesh = terrain(mesh_builder()).unwrap();
    let handle = UntypedHandle::new(collision_asset(REGION).id(), common::version(1), mesh);
    let mut h =
        Options::new(WorldKind::Server).build_with(backend(threads), common::CallLog::default());
    let crate_ = Collider::new(Shape::cuboid(v(0.4, 0.4, 0.4)));
    for n in 0..12_u64 {
        let [x, z] = [n % 4, n / 4].map(|i| 1.5 + 2.0 * f64::from(u32::try_from(i).unwrap()));
        for (layer, y) in [2.0, 2.9].into_iter().enumerate() {
            let layer = u64::try_from(layer).unwrap();
            let ball = n % 3 == 0;
            let collider = if ball { Collider::new(Shape::sphere(s(0.4))) } else { crate_ };
            let speed = if ball { v(1.0, 0.0, 0.5) } else { v(0.0, 0.0, 0.0) };
            let velocity = Velocity { linear: speed, ..Velocity::ZERO };
            let row = (Transform::at(v(x, y, z)), velocity, RigidBody::dynamic(), collider);
            h.spawn(key(100 + 2 * n + layer), row);
        }
    }
    h.run_with(tables([(REGION, table(std::slice::from_ref(&handle)))])).run(ticks - 1)
}

#[test]
fn a_checkpoint_with_contacts_live_steps_on_in_a_fresh_process() {
    const TICKS: u32 = 90;
    // Mid-fall, piling up, and with the first bodies asleep.
    for taken_at in [10, 70, 240] {
        let h = recorded(2, taken_at);
        let bytes = checkpoint(h.world()).unwrap();
        let fresh = |threads| {
            let options = Options::new(WorldKind::Server);
            reloaded(&h, options, BTreeMap::new(), backend(threads), common::CallLog::default())
        };
        let restored = [1, 4].map(|threads| {
            let mut fresh = fresh(threads);
            restore_checkpoint(fresh.world_mut(), &bytes).unwrap();
            assert_eq!(checkpoint(fresh.world()).unwrap(), bytes, "one state, one encoding");
            fresh
        });
        let cold = fresh(2);
        assert_eq!(cold.simulation.hash().unwrap(), h.simulation.hash().unwrap());

        let expected = onwards(h, TICKS);
        for (again, threads) in restored.into_iter().zip([1, 4]) {
            for (tick, (seen, expected)) in onwards(again, TICKS).iter().zip(&expected).enumerate()
            {
                assert!(seen == expected, "at {taken_at}, {threads} threads, tick {tick} after");
            }
        }
        // Before anything has touched, the rows are all there is to the state.
        let cold = onwards(cold, TICKS);
        let apart = cold.iter().zip(&expected).any(|(cold, expected)| cold.0 != expected.0);
        assert_eq!(apart, taken_at != 10, "rows alone, at {taken_at}");
    }
}

/// The identity names the solver, its version and its patches, and nothing of the pool.
#[test]
fn the_identity_is_the_solvers_and_not_the_hosts() {
    let identity = backend(1).identity();
    assert_eq!(identity, backend(4).identity());
    let patches = identity.strip_prefix("rapier3d-f64 0.36.0, patch set ").unwrap();
    assert_eq!(patches.len(), 16);
    assert!(u64::from_str_radix(patches, 16).is_ok_and(|hash| hash != 0));
}
