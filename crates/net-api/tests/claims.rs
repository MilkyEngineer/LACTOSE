//! What the gather states of claims and binds (README, "The gather"): a claim written over
//! another and one withdrawn, each at the gather after it, whoever wrote it; the same frames
//! under every layout and worker count; and the merge of frames `app` did not take.

use std::collections::BTreeMap;

use lactose_core::{NetId, PlayerId, PredictionKey, Result, StableKey, Tick};
use lactose_ecs::{
    ClaimedBy, Commands, LayoutConfig, LogEntry, StableKeyOf, StructuralChange, World, WorldKind,
    system,
};
use lactose_net_api::StagingFrame;
use lactose_reflect::{Reflect, component};
use lactose_sim::{
    RegionControl, Registration, SessionApplier, SessionEvent, Simulation, SimulationBuilder,
    Stage, TickInput,
};

use crate::common::*;

/// Whom an exclusive system gives the entity to; zero withdraws its claim.
#[component(key = "test::granted", persistent)]
pub struct Granted(#[field(id = 1)] pub u32);

/// Whom a command gives the entity to; zero withdraws its claim.
#[component(key = "test::taken_over", persistent)]
pub struct TakenOver(#[field(id = 1)] pub u32);

#[system(name = "test::grant", worlds = [server], exclusive)]
fn grant(world: &mut World) {
    let mut granted: Vec<(StableKey, u32)> = Vec::new();
    for column in world.columns_erased(Granted::KEY) {
        for &key in column.keys() {
            granted.push((key, world.get::<Granted>(key).expect("in its column").0));
        }
    }
    granted.sort_unstable();
    for (key, player) in granted {
        if player == 0 {
            world.remove::<ClaimedBy>(key).expect("live");
        } else {
            world.insert(key, ClaimedBy { player: PlayerId(player) }).expect("live");
        }
    }
}

#[system(name = "test::take_over", worlds = [server])]
fn take_over(key: StableKeyOf, taken: &TakenOver, cmd: Commands) {
    if taken.0 == 0 {
        cmd.remove::<ClaimedBy>(*key);
    } else {
        cmd.set(*key, ClaimedBy { player: PlayerId(taken.0) });
    }
}

/// A joining player takes entities 1 and 3, whoever has them; a leaving one's claims go.
struct Seats;

impl SessionApplier for Seats {
    fn apply(&mut self, world: &mut World, player: PlayerId, event: SessionEvent) -> Result<()> {
        match event {
            SessionEvent::Join { .. } => {
                for n in [1, 3] {
                    world.insert(key(n), ClaimedBy { player })?;
                }
            }
            SessionEvent::Leave => {
                let claimed: Vec<StableKey> = world.claimed(player).collect();
                for key in claimed {
                    world.remove::<ClaimedBy>(key)?;
                }
            }
        }
        Ok(())
    }
}

fn register_claims(registration: &mut Registration) {
    registration.stage(Stage::Simulation).add(&GRANT).add(&TAKE_OVER);
}

fn claims_server(layout: LayoutConfig) -> Simulation {
    let mut types = types();
    types.register::<Granted>().expect("registers");
    types.register::<TakenOver>().expect("registers");
    SimulationBuilder::new(WorldKind::Server, types)
        .layout(layout)
        .regions(RegionControl::Directed)
        .setup(lactose_net_api::setup)
        .systems(register_game)
        .systems(register_claims)
        .systems(lactose_net_api::register_systems)
        .sessions(Box::new(Seats))
        .build()
        .expect("the server builds")
}

const FRAMES: u32 = 12;

fn predicted(ordinal: u32) -> PredictionKey {
    PredictionKey { player: PlayerId(1), input_tick: Tick(1), ordinal }
}

fn spawn_predicted(world: &mut World, ordinal: u32, net_id: NetId) {
    let key = StableKey::Predicted(predicted(ordinal));
    world.spawn(key, REGION, (Position { x: 0, y: 0 },)).expect("spawn");
    world.bind(predicted(ordinal), net_id).expect("bind");
}

/// What `app` and the game do before the step of frame `index`.
fn script(world: &mut World, index: u32) -> TickInput {
    let claim = |player| ClaimedBy { player: PlayerId(player) };
    let mut input = TickInput::default();
    match index {
        0 => {
            create_regions(world, &[REGION, OTHER_REGION]);
            for n in 1..=40 {
                let region = if n % 2 == 0 { REGION } else { OTHER_REGION };
                world.spawn(key(n), region, (Position { x: 0, y: 0 },)).expect("spawn");
            }
            for (n, player) in [(1, 1), (2, 2), (4, 1), (5, 1), (6, 2)] {
                world.insert(key(n), claim(player)).expect("live");
            }
            spawn_predicted(world, 1, net(900));
        }
        1 => world.insert(key(1), Granted(3)).expect("live"),
        2 => world.insert(key(2), TakenOver(4)).expect("live"),
        3 => {
            world.remove::<Granted>(key(1)).expect("live");
            input.sessions.insert(PlayerId(5), SessionEvent::Join { region: REGION });
        }
        // 4: nothing.
        5 => world.insert(key(1), Granted(0)).expect("live"),
        6 => world.insert(key(2), TakenOver(0)).expect("live"),
        7 => {
            input.sessions.insert(PlayerId(5), SessionEvent::Leave);
        }
        8 => {
            // A claimed entity gone, one gone and spawned again with the claim it had, one
            // spawned claimed and one spawned claimed and gone.
            world.despawn(key(4)).expect("live");
            world.despawn(key(5)).expect("live");
            for n in [5, 41, 42] {
                let row = (Position { x: 0, y: 0 }, claim(1));
                world.spawn(key(n), REGION, row).expect("spawn");
            }
            world.despawn(key(42)).expect("live");
            spawn_predicted(world, 2, net(901));
            spawn_predicted(world, 3, net(902));
            world.despawn(StableKey::Predicted(predicted(3))).expect("live");
        }
        9 => {
            // Written over and back between two gathers.
            world.insert(key(6), claim(9)).expect("live");
            world.insert(key(6), claim(2)).expect("live");
        }
        10 => {
            world.despawn(StableKey::Predicted(predicted(1))).expect("live");
            world.insert(key(41), claim(7)).expect("live");
        }
        _ => {}
    }
    input
}

type Claims = BTreeMap<StableKey, Option<PlayerId>>;
type Binds = BTreeMap<PredictionKey, NetId>;

/// What each frame states when every frame is gathered and taken.
fn expected(index: u32) -> (Claims, Binds) {
    let claims = |entries: &[(u64, u32)]| -> Claims {
        entries.iter().map(|&(n, p)| (key(n), (p > 0).then_some(PlayerId(p)))).collect()
    };
    match index {
        0 => (
            claims(&[(1, 1), (2, 2), (4, 1), (5, 1), (6, 2)]),
            Binds::from([(predicted(1), net(900))]),
        ),
        // Written over by a system, by a command and by an applier.
        1 => (claims(&[(1, 3)]), Binds::new()),
        2 => (claims(&[(2, 4)]), Binds::new()),
        3 => (claims(&[(1, 5), (3, 5)]), Binds::new()),
        // Withdrawn by a system, by a command and by an applier.
        5 => (claims(&[(1, 0)]), Binds::new()),
        6 => (claims(&[(2, 0)]), Binds::new()),
        7 => (claims(&[(3, 0)]), Binds::new()),
        8 => (claims(&[(5, 1), (41, 1)]), Binds::from([(predicted(2), net(901))])),
        10 => (claims(&[(41, 7)]), Binds::new()),
        _ => (Claims::new(), Binds::new()),
    }
}

/// The claims `world` holds, read entity by entity.
fn claims_of(world: &World) -> BTreeMap<StableKey, PlayerId> {
    let mut claims = BTreeMap::new();
    for region in world.regions() {
        for key in world.entities_in(region) {
            if let Some(claim) = world.get::<ClaimedBy>(key) {
                claims.insert(key, claim.player);
            }
        }
    }
    claims
}

/// A frame as taken: the scene's frame index, the frame, and the claims the world held then.
type Taken = (u32, StagingFrame, BTreeMap<StableKey, PlayerId>);

/// The scene under `layout` with `workers`, gathered at every frame and taken at those
/// `takes` names.
fn scene(layout: LayoutConfig, workers: u32, takes: &[u32]) -> Vec<Taken> {
    let executor = executor(workers);
    let mut simulation = claims_server(layout);
    let mut frames = Vec::new();
    for index in 0..FRAMES {
        let input = script(simulation.world_mut(), index);
        simulation = step(&executor, simulation, input);
        assert!(simulation.lifecycle_mut().take_session_failures().is_empty(), "frame {index}");
        simulation = passes(&executor, simulation);
        if takes.contains(&index) {
            let claims = claims_of(simulation.world());
            frames.push((index, take(&mut simulation), claims));
        }
    }
    frames
}

#[test]
fn every_claim_is_stated_at_the_gather_after_it_whoever_wrote_it() {
    let every: Vec<u32> = (0..FRAMES).collect();
    let reference = scene(LayoutConfig::default(), 1, &every);
    for (index, frame, _) in &reference {
        assert_eq!(frame.full, *index == 0, "frame {index}");
        let (claims, binds) = expected(*index);
        assert_eq!(frame.claims, claims, "frame {index}");
        assert_eq!(frame.binds, binds, "frame {index}");
    }
    // A claim written over another is in no row and in no log entry: the statement is all a
    // sender has.
    for index in [1, 2] {
        let (_, frame, _) = &reference[index];
        assert_eq!(frame.row_count(), 0, "frame {index}");
        assert!(!frame.is_empty(), "frame {index}");
        let logged = frame.structural().iter().any(|entry| {
            matches!(entry.change, StructuralChange::Added { component, .. }
                | StructuralChange::Removed { component, .. } if component == ClaimedBy::KEY)
        });
        assert!(!logged, "frame {index}");
    }
    for layout in layouts() {
        for workers in [1, 4] {
            let frames = scene(layout, workers, &every);
            assert_eq!(frames, reference, "{layout:?} with {workers} workers");
        }
    }
}

/// What a sender keeps of the claims and the binds from the frames it was given: a full
/// frame replaces them, a spawn or a despawn in the log forgets an entity's, a statement
/// sets them.
fn fold(claims: &mut BTreeMap<StableKey, PlayerId>, binds: &mut Binds, frame: &StagingFrame) {
    if frame.full {
        claims.clear();
        binds.clear();
    }
    for entry in frame.structural() {
        if let StructuralChange::Spawned { key, .. } | StructuralChange::Despawned { key, .. } =
            entry.change
        {
            claims.remove(&key);
            if let StableKey::Predicted(predicted) = key {
                binds.remove(&predicted);
            }
        }
    }
    for (&key, &claim) in &frame.claims {
        match claim {
            Some(player) => {
                claims.insert(key, player);
            }
            None => {
                claims.remove(&key);
            }
        }
    }
    binds.extend(&frame.binds);
}

#[test]
fn a_reader_of_the_frames_knows_every_claim_whatever_frames_were_merged() {
    let every: Vec<u32> = (0..FRAMES).collect();
    for takes in [
        every,
        vec![0, 3, 8, 11],
        vec![0, 7, 10],
        vec![0, 2, 9, 11],
        vec![0, 4, 5, 6, 11],
        vec![4, 11],
        vec![11],
    ] {
        let (mut claims, mut binds) = (BTreeMap::new(), Binds::new());
        for (index, frame, held) in scene(LayoutConfig::default(), 2, &takes) {
            assert!(!frame.full || frame.claims.values().all(Option::is_some), "frame {index}");
            fold(&mut claims, &mut binds, &frame);
            assert_eq!(claims, held, "frame {index}, taken at {takes:?}");
        }
        // The predicted entity spawned at frame 8, and not the one despawned at frame 10.
        assert_eq!(binds, Binds::from([(predicted(2), net(901))]), "taken at {takes:?}");
    }
}

/// The merge, by hand: the newer statement is kept, a despawned entity's goes with it, a
/// full newer frame's stand alone, and no `None` is left in a full frame.
#[test]
fn a_merge_keeps_the_newer_statement_of_each_entity() {
    let (one, two) = (Some(PlayerId(1)), Some(PlayerId(2)));
    let mut older = StagingFrame::new(Tick(10));
    older.claims = Claims::from([(key(1), one), (key(2), one), (key(3), None), (key(4), one)]);
    older.binds = Binds::from([(predicted(1), net(901)), (predicted(2), net(902))]);
    let mut newer = StagingFrame::new(Tick(12));
    newer.claims = Claims::from([(key(1), two), (key(3), one), (key(4), None), (key(5), None)]);
    newer.binds = Binds::from([(predicted(3), net(903))]);
    for gone in [key(2), StableKey::Predicted(predicted(1))] {
        let change = StructuralChange::Despawned { key: gone, region: REGION };
        newer.push_structural(LogEntry { tick: Tick(12), change });
    }
    let binds = Binds::from([(predicted(2), net(902)), (predicted(3), net(903))]);

    let mut merged = older.clone();
    merged.merge(newer.clone());
    let claims = Claims::from([(key(1), two), (key(3), one), (key(4), None), (key(5), None)]);
    assert_eq!(merged.claims, claims);
    assert_eq!(merged.binds, binds);

    // Into a full frame: an entity nobody has claimed is not stated.
    let mut into_full = older.clone();
    into_full.full = true;
    into_full.claims.remove(&key(3));
    into_full.merge(newer);
    assert!(into_full.full);
    assert_eq!(into_full.claims, Claims::from([(key(1), two), (key(3), one)]));
    assert_eq!(into_full.binds, binds);

    // A full newer frame stands alone.
    let mut full = StagingFrame::new(Tick(13));
    full.full = true;
    full.claims = Claims::from([(key(9), one)]);
    full.binds = Binds::from([(predicted(9), net(909))]);
    let mut superseded = older;
    superseded.merge(full.clone());
    assert_eq!((superseded.claims, superseded.binds), (full.claims, full.binds));
}

/// An entity spawned under a predicted key whose region unloads before the gather: the world
/// keeps its bind, for the region's reload, and the log says it was spawned; it is not live,
/// so no bind is stated of it.
#[test]
fn no_bind_is_stated_of_an_entity_whose_region_has_unloaded() {
    let executor = executor(1);
    let mut server = claims_server(LayoutConfig::default());
    create_regions(server.world_mut(), &[REGION, OTHER_REGION]);
    server = passes(&executor, step(&executor, server, TickInput::default()));
    assert!(take(&mut server).full);
    spawn_predicted(server.world_mut(), 1, net(901));
    server = step(&executor, server, TickInput::default());
    let mut unload = TickInput::default();
    unload.unloaded.insert(REGION);
    server = passes(&executor, step(&executor, server, unload));
    let key = StableKey::Predicted(predicted(1));
    assert_eq!(server.world().alias(predicted(1)), Some(net(901)), "kept for the reload");
    let frame = take(&mut server);
    let spawned = |entry: &LogEntry| matches!(entry.change, StructuralChange::Spawned { key: spawned, .. } if spawned == key);
    assert!(!frame.full && frame.structural().iter().any(spawned));
    assert_eq!(frame.binds, Binds::new());
}

/// A frame that holds a claim alone, or a bind alone, is one a packer must read.
#[test]
fn a_claim_or_a_bind_alone_makes_a_frame_that_is_not_empty() {
    let mut frame = StagingFrame::new(Tick(1));
    assert!(frame.is_empty());
    frame.claims.insert(key(1), None);
    assert!(!frame.is_empty());
    let mut frame = StagingFrame::new(Tick(1));
    frame.binds.insert(predicted(1), net(901));
    assert!(!frame.is_empty());
}
