//! README, "Streaming", *The scene*, step 5, on the scene of this file with a pool for one
//! region (N1, R3): who a turn offers, in what order, and what a full pool costs.

use super::*;

const D: RegionId = RegionId(4);

/// A `Lockstep` driver over `content` and a scene whose pool has room for one region.
fn pool_for_one(content: &Content, executor: &Executor) -> (Streamer, Scene) {
    let driver = driver(executor, content, StreamBudget::UNBOUNDED, None, StreamPace::Lockstep);
    (driver, Scene { pool: Some(1), ..Scene::default() })
}

/// Requests each region at its distance, and has the world accept them all in one step.
fn load(driver: &mut Streamer, regions: &[(RegionId, u32)]) {
    for &(region, distance) in regions {
        driver.request(region, near(distance));
    }
    let mut input = TickInput::default();
    assert_eq!(settle(driver, &mut input).entered.len(), regions.len());
    accept(driver, &input);
}

/// One turn: its calls on the scene, and what it reported.
fn turn(driver: &mut Streamer, scene: &mut Scene) -> (Vec<(char, RegionId)>, Vec<StreamRefusal>) {
    scene.calls.clear();
    let refusals = driver.sync_scene(scene);
    (std::mem::take(&mut scene.calls), refusals)
}

fn full(region: RegionId) -> StreamRefusal {
    StreamRefusal::Scene { region, kind: ErrorKind::ResourceExhausted }
}

/// Of two regions refused in one turn the first in *Order* is offered first and the other
/// in the next turn; a full pool costs one `admit` a turn beyond the arrivals'; a region a
/// pool refused that is more urgent than a newly loaded one is offered before it in its
/// turn; and the pool's room goes to the region refused longest ago.
#[test]
fn a_pool_for_one_region_offers_one_refused_region_a_turn_by_age_and_order() {
    let content = content(&[A, B, C, D]);
    let executor = executor();
    let (mut driver, mut scene) = pool_for_one(&content, &executor);
    load(&mut driver, &[(C, 5)]);
    assert_eq!(turn(&mut driver, &mut scene), (vec![('a', C)], vec![]));

    load(&mut driver, &[(B, 2), (A, 1)]);
    assert_eq!(turn(&mut driver, &mut scene), (vec![('a', A), ('a', B)], vec![full(A), full(B)]));
    assert_eq!(turn(&mut driver, &mut scene), (vec![('a', A)], vec![]), "the first in Order");
    assert_eq!(turn(&mut driver, &mut scene), (vec![('a', B)], vec![]), "the other, next");
    assert_eq!(turn(&mut driver, &mut scene), (vec![('a', A)], vec![]), "the older refusal");

    // D arrives, less urgent than B, whose refusal is now the older.
    load(&mut driver, &[(D, 3)]);
    assert_eq!(turn(&mut driver, &mut scene), (vec![('a', B), ('a', D)], vec![full(D)]));

    // C leaves: A, refused longest ago, takes the room, and B and D, refused in one turn,
    // are offered one a turn in Order.
    driver.unloaded(export_of(C, &content.baselines[&C]));
    assert_eq!(turn(&mut driver, &mut scene), (vec![('r', C), ('a', A)], vec![]));
    assert!(scene.held.contains_key(&A));
    assert_eq!(turn(&mut driver, &mut scene), (vec![('a', B)], vec![]));
    assert_eq!(turn(&mut driver, &mut scene), (vec![('a', D)], vec![]));
    assert_eq!(driver.stats().refused_scene, 3, "each region's refusal reported once");
}

/// Of two regions a pool refused, the older one's table disagrees with a held region's
/// when a turn's step 5 begins: that turn makes no call for it, reports its
/// `VersionMismatch` once, and offers the other.
#[test]
fn a_refused_region_whose_table_disagrees_is_passed_over_for_the_next_oldest() {
    let content = content(&[A, B, C]);
    let executor = executor();
    let (mut driver, mut scene) = pool_for_one(&content, &executor);
    load(&mut driver, &[(C, 5)]);
    assert_eq!(turn(&mut driver, &mut scene), (vec![('a', C)], vec![]));
    load(&mut driver, &[(B, 2), (A, 1)]);
    assert_eq!(turn(&mut driver, &mut scene), (vec![('a', A), ('a', B)], vec![full(A), full(B)]));

    // A's hold comes to answer with the new version of the shared asset; C's and B's keep
    // the version the scene holds, the gate holding their looks back.
    content.gate.close(asset_of(B));
    content.gate.close(asset_of(C));
    content.publish_shared_again();
    let mut input = TickInput::default();
    for _ in 0..5_000 {
        driver.poll(&mut input).unwrap();
        if input.assets.contains_key(&A) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let moved = input.assets.get(&A).expect("A's later table").table().get(shared());
    assert!(moved.is_some() && !input.assets.contains_key(&B) && !input.assets.contains_key(&C));

    let mismatch = StreamRefusal::Scene { region: A, kind: ErrorKind::VersionMismatch };
    assert_eq!(turn(&mut driver, &mut scene), (vec![('a', B)], vec![mismatch]));
    assert_eq!(turn(&mut driver, &mut scene), (vec![('a', B)], vec![]), "reported once");
    content.gate.open(asset_of(B));
    content.gate.open(asset_of(C));
}
