//! "Streaming", *Budgets* (D194): the regions one anchor has the driver hold under the policy
//! of `WorldConfig::headless`, across a walk and a jump, under the budget set for one anchor.

use std::collections::BTreeSet;
use std::time::Duration;

use lactose_app::{Server, Start, StreamBudget, StreamPace, WorldConfig, build_server};
use lactose_asset_api::AssetSet;
use lactose_bundle::Baseline;
use lactose_core::{PlayerId, StableKey};
use lactose_ecs::{Executor, RegionId};
use lactose_input::player_entity;
use lactose_sim::{RegionAtlas, RegionControl, SessionEvent, StreamingTarget, TickInput};

use crate::common::{GAME, executor, loaded, ready, session};
use crate::packed::packed;

/// The cells on a side of each of the two squares of regions: the walk's, and the one the
/// jump ends in the middle of, `APART` cells on, so that no region is near both.
const SIDE: i32 = 9;
const APART: i32 = 20;

/// The region at a cell.
fn at(x: i32, y: i32) -> RegionId {
    RegionId(u64::try_from(1 + y * 100 + x).expect("a cell of the squares"))
}

/// One step, in which nothing is refused and nothing fails.
fn stepped(executor: &Executor, server: Server, frame: TickInput) -> Server {
    let (server, out) = executor.block_on(server.step(executor, frame)).expect("the step");
    assert!(out.refusals.is_empty() && out.failures.is_empty(), "{out:?}");
    server
}

/// Steps until the world holds `count` regions and the driver holds nothing of any other: no
/// load is under way and no unload's diff runs.
fn until(executor: &Executor, mut server: Server, count: usize) -> Server {
    for _ in 0..5_000 {
        let resident = usize::try_from(server.stream().resident).expect("a count");
        if loaded(&server).len() == count && resident == count {
            return server;
        }
        std::thread::sleep(Duration::from_millis(1));
        server = stepped(executor, server, TickInput::default());
    }
    panic!("{} regions for {count}: {:?}", loaded(&server).len(), server.stream());
}

/// Moves the player's row into `region`, as a system's command would, and steps.
fn go(executor: &Executor, mut server: Server, player: StableKey, region: RegionId) -> Server {
    server.simulation_mut().world_mut().move_to_region(player, region).expect("the move");
    stepped(executor, server, TickInput::default())
}

/// An executor, a server under `StreamBudget::ONE_ANCHOR` whose one anchor joined and crossed
/// five borders, and the anchor's row. The world holds 25 regions where the anchor stands and
/// 36 at the walk's end, the most one anchor keeps, with nothing under way.
fn walked() -> (Executor, Server, StableKey) {
    let empty = Baseline::from_rows(AssetSet::new(), [], []).expect("empty");
    let square = (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y)));
    let cells = square.flat_map(|(x, y)| [(x, y), (x + APART, y)]);
    let packed = packed(cells.map(|(x, y)| (at(x, y).0, x, y, &empty)), ready);

    let mut config = WorldConfig::headless();
    config.stream.budget = StreamBudget::ONE_ANCHOR;
    config.stream.pace = StreamPace::Free;
    config.regions = RegionControl::Anchored {
        atlas: RegionAtlas::from_layout(&packed.cooked.layout).expect("an atlas"),
        pinned: BTreeSet::new(),
    };
    let executor = executor(2);
    let server = build_server(&executor, &GAME, config, Start::Fresh, packed.cooked.clone());
    let server = server.expect("the server builds");
    let join = session(1, SessionEvent::Join { region: at(3, 3) });
    let mut server = until(&executor, stepped(&executor, server, join), 25);
    let player = player_entity(server.simulation().world(), PlayerId(1)).expect("joined");

    // A turn leaves the corner of the six by six it was cut across, which the step back fills.
    let walk = [((4, 3), 30), ((4, 4), 35), ((5, 4), 35), ((5, 5), 35), ((4, 5), 36)];
    for ((x, y), held) in walk {
        server = until(&executor, go(&executor, server, player, at(x, y)), held);
    }
    assert!(server.stream().resident_peak < 61, "{:?}", server.stream());
    (executor, server, player)
}

/// One anchor walks, then jumps to where nothing is loaded as a game jumps (`crates/sim`,
/// "Streaming"): a target until the ring there is loaded, then the move. It is refused
/// nothing, and the driver's count comes to the 36 the anchor keeps with the 25 the target
/// wants: 61, and no more, the 36 leaving after.
#[test]
fn one_anchor_is_refused_nothing_across_a_walk_and_a_jump() {
    let (executor, mut server, player) = walked();
    let to = at(APART + 4, 4);
    let target = StreamingTarget::new(to, 0);
    server.simulation_mut().world_mut().insert(player, target).expect("the target");
    server = until(&executor, server, 61);

    server.simulation_mut().world_mut().remove::<StreamingTarget>(player).expect("the target");
    server = until(&executor, go(&executor, server, player, to), 25);
    let stats = server.stream();
    assert_eq!((stats.resident_peak, stats.refused_regions), (61, 0));
    server.shutdown();
    executor.shutdown();
}

/// The other way one anchor is somewhere else at once: it leaves as another joins far away.
/// The 36 are let go and the 25 asked for at one sync point, so the driver's count holds the
/// first's diffs with the second's loads, 61 again.
#[test]
fn an_anchor_that_joins_as_one_leaves_is_refused_nothing() {
    let (executor, server, _) = walked();
    let mut frame = session(1, SessionEvent::Leave);
    frame.sessions.insert(PlayerId(2), SessionEvent::Join { region: at(APART + 4, 4) });
    let server = until(&executor, stepped(&executor, server, frame), 25);
    let stats = server.stream();
    assert_eq!((stats.resident_peak, stats.refused_regions), (61, 0));
    server.shutdown();
    executor.shutdown();
}
