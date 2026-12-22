//! What the client shows: the sketch, `game-sim`'s registration with the scene's session
//! applier over one region's content in memory; or, over cooked packs, the same registration
//! with the game's own sessions, or with the walk's beside it; and the frames that join one
//! player. As in the headless binary, the registration values are the binary's, since a game
//! crate may name neither `lactose-app` nor `lactose-persist`, and they pass no setup and no
//! migration function (architecture section 8.1).

use std::sync::Arc;

use lactose_app::{CookedWorld, CrateRegistration, Game, WorldConfig};
use lactose_asset_api::{
    Asset, AssetId, AssetKind, AssetSet, AssetVersion, LoadPriority, PinnedTable, PublishedAssets,
    Readiness, UntypedHandle, VersionTable,
};
use lactose_bundle::Baseline;
use lactose_core::{Error, ErrorKind, PlayerId, Result, Tick};
use lactose_ecs::{RegionId, RegionMode};
use lactose_sim::{RegionAtlas, RegionBundle, RegionControl, SessionEvent, TickInput};

static GAME_SIM: CrateRegistration = CrateRegistration {
    name: "game-sim",
    types: game_sim::register_types,
    setup: None,
    systems: game_sim::register_systems,
    migrations: None,
};

static GAME_SIM_WALK: CrateRegistration = CrateRegistration {
    name: "game-sim walk",
    types: game_sim::walk::register_types,
    setup: None,
    systems: game_sim::walk::register_systems,
    migrations: None,
};

/// `game-sim` with [`game_sim::scene`] as its session applier: the join of the first frame
/// spawns the seven rows that orbit.
pub static GAME: Game =
    Game { name: "scene", crates: &[GAME_SIM], order: None, sessions: Some(game_sim::scene) };

/// The game of a run over cooked packs: `game-sim` with [`game_sim::sessions`], whose join
/// spawns the player's claimed and anchored row, so that the regions about the player load.
pub static PACKS_GAME: Game =
    Game { name: "packs", crates: &[GAME_SIM], order: None, sessions: Some(game_sim::sessions) };

/// The game of a run over the walk's packs: `game-sim`'s sketch, whose row the join spawns, and
/// its walk, with [`game_sim::walk::sessions`], whose first join in a region spawns the crowd,
/// its lights and the camera's target there: what criterion 5(a)'s test records.
pub static WALK_GAME: Game = Game {
    name: "walk",
    crates: &[GAME_SIM, GAME_SIM_WALK],
    order: None,
    sessions: Some(game_sim::walk::sessions),
};

/// The region the scene runs in.
pub const REGION: RegionId = RegionId(1);

/// The ticks after which the crowd's schedule repeats: a walker goes round its circle in four
/// of the walk's cycles.
pub const WALK_SCHEDULE: u32 = 4 * game_sim::walk::CYCLE;

/// The ticks from one at which the player of [`Play::walk_fixed`] may join to the next. The
/// schedule starts at the world's first tick, so what a frame shows a number of ticks after the
/// join is one of twenty pictures, whatever the regions took to load, and that of a join at
/// this tick where they took less (`README.md`, "The walk's picture").
pub const WALK_JOIN: u32 = 60;

const _: () = assert!(WALK_SCHEDULE.is_multiple_of(WALK_JOIN));

/// A store that has published every asset at every version.
struct Store;

struct Blob;

impl Asset for Blob {
    const KIND: AssetKind = AssetKind::from_name("scene::blob");
    const FORMAT_VERSION: u32 = 1;
}

impl PublishedAssets for Store {
    fn request(&self, _: AssetId, _: AssetVersion, _: LoadPriority) {}

    fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
        Readiness::Ready(UntypedHandle::new(id, version, Blob))
    }
}

fn table_of(region: RegionId) -> VersionTable {
    [(AssetId::from_bits(region.0), AssetVersion::from_bits(1).expect("non-zero"))]
        .into_iter()
        .collect()
}

/// The content of [`REGION`]: an empty baseline and one asset, which the frames carry as
/// their own bundle for a `Directed` run over `CookedWorld::empty()` (D175).
pub struct InMemory {
    baseline: Arc<Baseline>,
}

impl InMemory {
    /// The content.
    ///
    /// # Errors
    ///
    /// The baseline's, which an empty one does not have.
    pub fn new() -> Result<Self> {
        Ok(Self { baseline: Arc::new(Baseline::from_rows(AssetSet::new(), [], [])?) })
    }

    fn fresh(&self) -> Result<RegionBundle> {
        Ok(RegionBundle {
            seed: REGION.0,
            mode: RegionMode::Simulated,
            baseline: Arc::clone(&self.baseline),
            overlay: None,
            resources: Vec::new(),
            transient_resources: Vec::new(),
            assets: Some(PinnedTable::pin(&Store, &table_of(REGION)).ready().ok_or_else(|| {
                Error::new(ErrorKind::NotFound, "the store has not published it")
            })?),
        })
    }
}

/// The input of each tick: player 1's join in the first, with the region's bundle where the
/// frames carry it, or in a later one where the join is held; and nothing after.
pub struct Frames {
    next: Option<Box<TickInput>>,
    /// The region of a join not yet given.
    held: Option<RegionId>,
    /// The tick whose input a held join was given in.
    joined: Option<Tick>,
}

impl Frames {
    /// The frames of a run over `cooked`, which the first carries.
    ///
    /// # Errors
    ///
    /// The pin of the region's table.
    pub fn new(cooked: &InMemory) -> Result<Self> {
        let mut frames = Self::joined(REGION);
        frames.next.get_or_insert_default().loaded.insert(REGION, cooked.fresh()?);
        Ok(frames)
    }

    /// The frames of a run that streams: the join into `region`, which the world loads.
    #[must_use]
    pub fn joined(region: RegionId) -> Self {
        let mut first = TickInput::default();
        first.sessions.insert(PlayerId(1), SessionEvent::Join { region });
        Self { next: Some(Box::new(first)), held: None, joined: None }
    }

    /// The frames of a run whose player joins `region` once its regions are there: the join is
    /// in the input [`settled`](Self::settled) says.
    #[must_use]
    pub fn held(region: RegionId) -> Self {
        Self { next: None, held: Some(region), joined: None }
    }

    /// Tells the frames that every region the run waits for is loaded and on the scene, before
    /// the input of `tick` is taken, and returns whether the join is in that input or was in an
    /// earlier one. A held join is in the first such input of a tick [`WALK_JOIN`] divides.
    pub fn settled(&mut self, tick: Tick) -> bool {
        if tick.0.is_multiple_of(WALK_JOIN)
            && let Some(region) = self.held
        {
            *self = Self { joined: Some(tick), ..Self::joined(region) };
        }
        self.held.is_none()
    }

    /// The tick whose input a join that was [`held`](Self::held) is in, once it is given.
    #[must_use]
    pub fn joined_at(&self) -> Option<Tick> {
        self.joined
    }

    /// The next tick's input.
    pub fn next(&mut self, _tick: Tick) -> TickInput {
        self.next.take().map_or_else(TickInput::default, |first| *first)
    }
}

/// The world a run shows and what it is fed: what [`wire`](crate::wire) builds.
pub struct Play {
    /// The game.
    pub game: &'static Game,
    /// How the world is built: which regions it loads, among it.
    pub world: WorldConfig,
    /// The cooked world its regions load from.
    pub cooked: CookedWorld,
    /// Its input, tick by tick.
    pub frames: Frames,
}

impl Play {
    /// The run without packs: [`GAME`] in a `Directed` world whose first frame carries
    /// [`InMemory`]'s one region.
    ///
    /// # Errors
    ///
    /// [`InMemory`]'s and [`Frames::new`]'s.
    pub fn sketch() -> Result<Self> {
        let frames = Frames::new(&InMemory::new()?)?;
        let (world, cooked) = (WorldConfig::shown(), CookedWorld::empty());
        Ok(Self { game: &GAME, world, cooked, frames })
    }

    /// The run over cooked packs: [`PACKS_GAME`] in a world `Anchored` over the atlas of
    /// `cooked`'s layout with nothing pinned, which player 1 joins in `region`.
    ///
    /// # Errors
    ///
    /// `NotFound` for a `region` the layout does not name.
    pub fn over_packs(cooked: CookedWorld, region: RegionId) -> Result<Self> {
        Self::streamed(&PACKS_GAME, cooked, region)
    }

    /// [`over_packs`](Self::over_packs) with [`WALK_GAME`], over packs that hold the walk's
    /// scene and its simulation assets. The regions loaded are those about the player, who
    /// joins the walkers' own.
    ///
    /// # Errors
    ///
    /// `NotFound` for a `region` the layout does not name.
    pub fn walk(cooked: CookedWorld, region: RegionId) -> Result<Self> {
        Self::streamed(&WALK_GAME, cooked, region)
    }

    /// [`walk`](Self::walk) for the fixed-frame mode, whose last frame is compared and so must
    /// not hang on how long the store took: every region of the layout is pinned, so that they
    /// load with no player, and the player's join, which spawns the crowd, is held until they
    /// have ([`Frames::held`]).
    ///
    /// # Errors
    ///
    /// `NotFound` for a `region` the layout does not name.
    pub fn walk_fixed(cooked: CookedWorld, region: RegionId) -> Result<Self> {
        let mut play = Self::walk(cooked, region)?;
        if let RegionControl::Anchored { pinned, .. } = &mut play.world.regions {
            pinned.extend(play.cooked.layout.entries().iter().map(|entry| RegionId(entry.region)));
        }
        play.frames = Frames::held(region);
        Ok(play)
    }

    fn streamed(game: &'static Game, cooked: CookedWorld, region: RegionId) -> Result<Self> {
        if !cooked.layout.entries().iter().any(|entry| entry.region == region.0) {
            return Err(Error::new(
                ErrorKind::NotFound,
                format!("the packs' layout names no region {}", region.0),
            ));
        }
        let mut world = WorldConfig::shown();
        let atlas = RegionAtlas::from_layout(&cooked.layout)?;
        world.regions = RegionControl::Anchored { atlas, pinned: Default::default() };
        Ok(Self { game, world, cooked, frames: Frames::joined(region) })
    }
}
