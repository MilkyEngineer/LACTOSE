//! What a checkpoint holds of a session that a region left, and what a load brings back
//! (README, "The session"; D201): region resources, a join held for a region that has not
//! loaded, and the bind of an owner whose region is unloaded.
//!
//! The session: player 1 joins [`HOME`] and its row wants [`WANTED`]; player 2 joins
//! [`AWAY`], where a row with a predicted origin comes to be, and leaves, which unloads
//! `AWAY` and what is about it. Then player 2 joins [`OTHER`], where its row takes that
//! unloaded one for its owner, and leaves, and joins `AWAY` again. One journal starts while
//! the join in `OTHER` is held, and another with the session. The scene is the walkers'
//! terrain, with nobody on it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use game_sim::Counter;
use lactose_app::{
    CrateRegistration, Game, JournalState, ReplayReport, Server, Start, WorldConfig, build_server,
    replay,
};
use lactose_core::{EntityRef, PlayerId, PredictionKey, Result, StableKey, Tick};
use lactose_ecs::{OwnedBy, RegionId, World};
use lactose_input::player_entity;
use lactose_reflect::resource;
use lactose_sim::journal::{Journal, JournalEnd, JournalLoad};
use lactose_sim::{
    RegionPolicy, SessionApplier, SessionEvent, StreamingTarget, TickInput, TypeTable,
};

use super::walk::at;
use super::{Disk, equal, read, started, stopped};
use crate::characters::{Content, content, pinned_world, step};

/// A corner of the terrain.
const HOME: [i32; 2] = [-2, -2];
/// The corner over from it.
const AWAY: [i32; 2] = [1, 1];
/// A corner beside both. Under the radius 1 no region is about two of the three.
const OTHER: [i32; 2] = [1, -2];
/// Two cells from `HOME` and three from `AWAY`: about it are regions that no player keeps.
const WANTED: [i32; 2] = [-2, 0];

type Edit = fn(&mut Journal);

const STAYS: PlayerId = PlayerId(1);
const RETURNS: PlayerId = PlayerId(2);

/// The tick after which the second journal starts: the one whose frame holds the join in `OTHER`.
const CHECKPOINT: u32 = 40;
const TICKS: u32 = 62;

/// The origin of the owner: the tick at which player 2 first joins.
const OWNER: PredictionKey = PredictionKey { player: RETURNS, input_tick: Tick(10), ordinal: 0 };

/// How often a player joined in the region, saved with it.
#[resource(key = "journal_test::joined", persistent)]
struct Joined(#[field(id = 1)] u32);

/// Beside it, and not saved: a load brings it back as zero.
#[resource(key = "journal_test::busy", transient)]
struct Busy(#[field(id = 1)] u32);

static GAME: Game = Game {
    name: "restored",
    crates: &[
        CrateRegistration {
            name: "the test's resources",
            types: resources,
            setup: None,
            systems: |_| {},
            migrations: None,
        },
        CrateRegistration {
            name: "game-sim sketch",
            types: game_sim::register_types,
            setup: None,
            systems: game_sim::register_systems,
            migrations: None,
        },
    ],
    order: None,
    sessions: Some(sessions),
};

fn resources(types: &mut TypeTable) -> Result<()> {
    types.register::<Joined>()?;
    types.register::<Busy>()
}

fn sessions() -> Box<dyn SessionApplier> {
    Box::new(Sessions(game_sim::sessions()))
}

/// `HOME`, `AWAY`, `OTHER` and `WANTED`. An applier holds no layout, so [`server`] sets them.
static PLACES: OnceLock<[RegionId; 4]> = OnceLock::new();

/// The sketch's applier, and what a join leaves in its region.
struct Sessions(Box<dyn SessionApplier>);

impl SessionApplier for Sessions {
    fn apply(&mut self, world: &mut World, player: PlayerId, event: SessionEvent) -> Result<()> {
        self.0.apply(world, player, event)?;
        let SessionEvent::Join { region } = event else { return Ok(()) };
        let [home, away, _, wanted] = *PLACES.get().expect("set with the server");
        let first = world.region_resource::<Joined>(region).is_none();
        if first {
            world.insert_region_resource(region, Joined(1))?;
            world.insert_region_resource(region, Busy(1))?;
        } else {
            world.update_region_resource::<Joined>(region, |joined| joined.0 += 1)?;
        }
        let row = player_entity(world, player).expect("the row the join spawned");
        if region == home {
            return world.insert(row, StreamingTarget::new(wanted, 1));
        }
        let owner = StableKey::Predicted(OWNER);
        if region == away && first {
            world.spawn(owner, region, (Counter(0),))?;
            let net = world.allocate_net_id()?;
            world.bind(OWNER, net)?;
        }
        // By its origin, which names nothing without its bind while `AWAY` is unloaded.
        world.insert(row, OwnedBy { owner: EntityRef::new(owner) })
    }
}

fn server(disk: &Disk, content: &Content) -> Server {
    PLACES.get_or_init(|| [HOME, AWAY, OTHER, WANTED].map(|cell| at(content, cell)));
    let mut world: WorldConfig = pinned_world(content, []);
    world.policy = RegionPolicy { activation_radius: 0, streaming_radius: 1, release_radius: 1 };
    build_server(&disk.executor, &GAME, world, Start::Fresh, content.cooked.clone()).unwrap()
}

/// The frame of `tick`. The second leave is the replay's own release to make, in either
/// journal.
fn input(tick: u32) -> TickInput {
    let [home, away, other, _] = *PLACES.get().unwrap();
    let mut frame = TickInput::default();
    let event = match tick {
        1 => Some((STAYS, SessionEvent::Join { region: home })),
        10 | 55 => Some((RETURNS, SessionEvent::Join { region: away })),
        CHECKPOINT => Some((RETURNS, SessionEvent::Join { region: other })),
        25 | 50 => Some((RETURNS, SessionEvent::Leave)),
        _ => None,
    };
    frame.sessions.extend(event);
    frame
}

/// The session journaled from `checkpoint` on, read back, and the hash of every tick.
fn recorded(disk: &Disk, content: &Content, checkpoint: u32) -> (Journal, Vec<u64>) {
    let directory = disk.directory(&checkpoint.to_string());
    let mut session = server(disk, content);
    let mut hashes = Vec::new();
    let mut state = session.simulation().session_state();
    for tick in 1..=TICKS {
        if tick == checkpoint + 1 {
            state = session.simulation().session_state();
            session = started(disk, session, &directory);
        }
        session = step(&disk.executor, session, input(tick));
        hashes.push(session.hash().unwrap());
    }
    let (session, ended) = stopped(disk, session);
    assert!(matches!(ended, JournalState::Stopped { .. }), "{ended:?}");
    session.shutdown();
    let (journal, end) = read(disk, &directory).unwrap();
    assert_eq!(end, JournalEnd::Stopped);
    assert_eq!(journal.checkpoint.session, state);
    (journal, hashes)
}

fn replayed(disk: &Disk, content: &Content, journal: Journal) -> ReplayReport {
    let replay = replay(&disk.executor, &GAME, content.cooked.clone(), journal);
    disk.executor.block_on(replay).unwrap()
}

#[test]
fn a_session_replays_with_its_region_resources_a_held_join_and_an_owner_unloaded() {
    let disk = Disk::new();
    let (ours, theirs) = (content(), content());
    let journals = [0, CHECKPOINT].map(|checkpoint| recorded(&disk, &ours, checkpoint));
    assert_eq!(journals[0].1, journals[1].1, "a journal changes nothing of its session");
    let journals = journals.map(|(journal, _)| journal);
    let [home, away, other, wanted] = *PLACES.get().unwrap();

    // What the checkpoint is of: `AWAY` gone with the owner, the join in `OTHER` held and
    // its load asked for.
    let checkpoint = &journals[1].checkpoint;
    assert_eq!(checkpoint.session.held_joins, BTreeMap::from([(RETURNS, other)]));
    assert!(checkpoint.session.requested.contains(&other));
    let targets: BTreeSet<_> = checkpoint.session.targets.values().copied().collect();
    assert_eq!(targets, BTreeSet::from([(wanted, 1)]));
    assert_eq!(checkpoint.session.claims.len(), 1);
    assert!(!checkpoint.regions.contains_key(&away));
    assert_eq!(Vec::from_iter(checkpoint.binds.keys()), [&OWNER]);
    let load = &checkpoint.regions[&home];
    assert_eq!([load.resources.len(), load.transient_resources.len()], [1; 2]);
    // And what a frame loads: `AWAY` with what it was unloaded with, in both journals.
    for journal in &journals {
        let loads = journal.frames.iter().filter_map(|frame| frame.loaded.get(&away));
        let brings = |load: &&JournalLoad| {
            !load.resources.is_empty() && !load.transient_resources.is_empty()
        };
        assert!(loads.filter(brings).count() > 0);
    }

    for (journal, from) in journals.iter().zip([0, CHECKPOINT]) {
        assert_eq!(replayed(&disk, &theirs, journal.clone()), equal(from, TICKS - from));
    }

    // Each of them changed or left out is another world.
    let frame_resources: Edit = |journal| {
        let loads = journal.frames.iter_mut().flat_map(|frame| frame.loaded.values_mut());
        loads.for_each(|load| load.resources.clear());
    };
    let frame_transients: Edit = |journal| {
        let loads = journal.frames.iter_mut().flat_map(|frame| frame.loaded.values_mut());
        loads.for_each(|load| load.transient_resources.clear());
    };
    let resources: Edit = |journal| {
        journal.checkpoint.regions.values_mut().for_each(|load| load.resources.clear());
    };
    let transients: Edit = |journal| {
        journal.checkpoint.regions.values_mut().for_each(|load| load.transient_resources.clear());
    };
    let binds: Edit = |journal| journal.checkpoint.binds.clear();
    let held: Edit = |journal| journal.checkpoint.session.held_joins.clear();
    let targets: Edit = |journal| journal.checkpoint.session.targets.clear();
    let release: Edit = |journal| journal.header.policy.release_radius += 1;
    let streaming: Edit = |journal| {
        journal.header.policy.streaming_radius += 1;
        journal.header.policy.release_radius += 1;
    };
    let cases = [
        ("a loaded region's resource", frame_resources, 0),
        ("a loaded region's transient resource", frame_transients, 0),
        ("a restored region's resource", resources, 1),
        ("a restored region's transient resource", transients, 1),
        ("the binds", binds, 1),
        ("the held join", held, 1),
        ("the targets", targets, 1),
        ("a wider release radius", release, 1),
        ("a wider streaming radius", streaming, 1),
    ];
    for (what, edit, of) in cases {
        let mut journal: Journal = journals[of].clone();
        edit(&mut journal);
        let mismatch = replayed(&disk, &theirs, journal).mismatch;
        let tick = mismatch.unwrap_or_else(|| panic!("{what} changes no hash")).tick;
        println!("{what}: apart at tick {}", tick.0);
    }
    disk.end();
    ours.executor.shutdown();
    theirs.executor.shutdown();
}
