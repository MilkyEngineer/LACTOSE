//! "Streaming", *Budgets* (D194): the regions one anchor has the driver hold under the policy
//! of `WorldConfig::headless`, across a walk and a jump, under the budget set for one anchor.

use std::collections::BTreeSet;
use std::time::Duration;

use lactose_app::{
    Server, Start, StreamBudget, StreamPace, StreamRefusal, WorldConfig, build_server,
};
use lactose_asset_api::AssetSet;
use lactose_bundle::Baseline;
use lactose_core::{PlayerId, StableKey};
use lactose_ecs::{Executor, RegionId};
use lactose_input::player_entity;
use lactose_sim::{RegionAtlas, RegionControl, SessionEvent, StreamingTarget, TickInput};

use crate::common::{GAME, executor, loaded, ready, session};
use crate::packed::packed;

/// The cells on a side of each of the three squares of regions: the walk's, the one the jump
/// ends in the middle of, `APART` cells on, so that no region is near both, and the one a
/// second jump does, as far on again.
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
    let cells = square.flat_map(|(x, y)| [(x, y), (x + APART, y), (x + 2 * APART, y)]);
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
/// The 25 are asked for at the sync point that lets the first of the 36 go, so the driver's
/// count holds what the first anchor kept with the second's loads, 61 again.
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

/// What passes the number: a second jump begun as the first ends, with the 36 waiting to
/// leave, one a tick. What the budget has no room for is refused, once each and as a value,
/// and loads as they leave: a wait of as many ticks as there are regions refused and never
/// one that stands, since a tick lets a region go for as long as there is one to let go.
#[test]
fn a_second_jump_waits_for_the_first_ones_regions_and_no_longer() {
    let (executor, mut server, player) = walked();
    let (first, second) = (at(APART + 4, 4), at(2 * APART + 4, 4));
    let target = |server: &mut Server, to| {
        let target = StreamingTarget::new(to, 0);
        server.simulation_mut().world_mut().insert(player, target).expect("the target");
    };
    target(&mut server, first);
    server = until(&executor, server, 61);

    target(&mut server, second);
    server.simulation_mut().world_mut().move_to_region(player, first).expect("the move");
    let behind = |server: &Server| {
        let walk = |region: &&u64| **region % 100 <= SIDE as u64;
        loaded(server).iter().filter(walk).count()
    };
    let mut refused = BTreeSet::new();
    for tick in 1..=5_000 {
        let step = server.step(&executor, TickInput::default());
        let (stepped, out) = executor.block_on(step).expect("the step");
        server = stepped;
        assert!(out.failures.is_empty(), "{out:?}");
        for refusal in out.refusals {
            let StreamRefusal::Regions { region, .. } = refusal else { panic!("{refusal:?}") };
            assert!(refused.insert(region), "said once: {region:?}");
        }
        assert_eq!(behind(&server), 36_usize.saturating_sub(tick), "one a tick");
        if loaded(&server).len() == 50 && server.stream().resident == 50 {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let (stats, held) = (server.stream(), loaded(&server).len());
    assert_eq!((held, stats.resident, stats.resident_peak), (50, 50, 64), "{stats:?}");
    assert_eq!((refused.len(), stats.refused_regions), (22, 22));
    server.shutdown();
    executor.shutdown();
}
