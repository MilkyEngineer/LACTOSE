//! What reading every claim at every gather costs (README, "The gather"): the gather pass of
//! a world with 32 claimed entities against the same world with none. A figure, not a gate:
//! the times are measured by an ignored test, run by hand, and reported, never asserted.

#![forbid(unsafe_code)]

use crate::common::*;

use lactose_core::PlayerId;
use lactose_ecs::{ClaimedBy, LayoutConfig};
use lactose_sim::{Simulation, TickInput};

/// Entities one player claims in the figure: a player's own, for as many players as a
/// server seats.
const CLAIMED: u64 = 32;

/// A server gathered once in full, with `entities` in one region and the first `claimed` of
/// them claimed.
fn gathered(executor: &lactose_ecs::Executor, entities: u64, claimed: u64) -> Simulation {
    let mut simulation = server(LayoutConfig::default());
    let world = simulation.world_mut();
    create_regions(world, &[REGION]);
    for n in 0..entities {
        world.spawn(key(n), REGION, (Position { x: 1, y: 2 }, Health(3))).expect("spawn");
        if n < claimed {
            let player = PlayerId(u32::try_from(n + 1).expect("few"));
            world.insert(key(n), ClaimedBy { player }).expect("live");
        }
    }
    simulation = step(executor, simulation, TickInput::default());
    simulation = passes(executor, simulation);
    assert_eq!(take(&mut simulation).claims.len(), usize::try_from(claimed).expect("few"));
    simulation
}

/// The gather pass over a world in which nothing changed, with no claim and with 32, among
/// 500 entities and among 4,096, each pair measured turn about. Run with `cargo nextest run
/// -p lactose-net-api --run-ignored only --cargo-profile release --no-capture -E
/// 'test(cost_)'`.
#[test]
#[ignore = "a measurement, run by hand: timings are reported, not asserted"]
#[expect(clippy::disallowed_types, reason = "test code measuring the gather, outside a tick")]
fn cost_of_reading_every_claim() {
    use std::time::Instant;

    const ROUNDS: usize = 20_000;
    let executor = executor(1);
    for entities in [500, 4_096] {
        let mut worlds = [0, CLAIMED].map(|claimed| Some(gathered(&executor, entities, claimed)));
        let mut times = [Vec::with_capacity(ROUNDS), Vec::with_capacity(ROUNDS)];
        for _ in 0..ROUNDS {
            for (world, times) in worlds.iter_mut().zip(&mut times) {
                let simulation = world.take().expect("kept");
                let start = Instant::now();
                let mut simulation = passes(&executor, simulation);
                times.push(start.elapsed());
                assert!(take(&mut simulation).is_empty(), "nothing changed");
                *world = Some(simulation);
            }
        }
        for (claimed, times) in [0, CLAIMED].into_iter().zip(&mut times) {
            times.sort_unstable();
            println!(
                "{entities} entities, {claimed} claimed: median {:?}, 5th {:?}, 95th {:?}",
                times[ROUNDS / 2],
                times[ROUNDS / 20],
                times[ROUNDS - ROUNDS / 20],
            );
        }
    }
}
