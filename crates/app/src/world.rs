//! What the assembly decides for a world beyond what the game registers, and where a
//! server world starts.

use lactose_ecs::LayoutConfig;
use lactose_physics_api::{PhysicsConfig, REGION_COLLISION_BYTES};
use lactose_sim::{RegionControl, RegionPolicy};

use crate::runtime::LOG_RETENTION;
use crate::save::SavedWorld;
use crate::shown::RECORD_RESERVATION;
use crate::stream::{HostProbe, StreamBudget, StreamConfig};

/// What the assembly decides for one world: the storage layout, who decides which regions
/// are loaded, the region policy, the physics configuration, the log retention and the
/// streaming driver's budgets and pace. The
/// registration, the appliers, the hooks and the check are not here: the assembly supplies
/// them from the world's kind (`README.md`, "Registration").
#[derive(Clone, Debug)]
pub struct WorldConfig {
    /// The storage layout: the default in production, SOUR's layout mode under test
    /// (`lactose_sim::harness::layout_mode`). A no-op for results.
    pub layout: LayoutConfig,
    /// `Anchored` for a server with an atlas and pinned regions; `Directed` for a headless
    /// run, which loads what its frames carry, and for every client world.
    pub regions: RegionControl,
    /// The region policy, read under `Anchored` only; the overload ladder turns its
    /// activation radius (not in this crate yet).
    pub policy: RegionPolicy,
    /// Gravity and the reserved workers: the solver pool is sized from the reservation
    /// (`README.md`, "The executor and the solver pool").
    pub physics: PhysicsConfig,
    /// `SimulationBuilder::log_retention`, at least [`CATCH_UP_CAP`](crate::CATCH_UP_CAP);
    /// a smaller value is a build error of kind `InvalidData`.
    pub log_retention: u32,
    /// The streaming driver's budgets, its host probe and its pace (`README.md`,
    /// "Streaming"). A world that records under SOUR, or a test that names the tick a
    /// region loads or unloads at, sets `StreamPace::Lockstep`.
    pub stream: StreamConfig,
}

impl WorldConfig {
    /// The headless configuration: the default layout, `Directed` regions, a policy of
    /// radii one, two and three (unread under `Directed`, valid should the control change),
    /// `PhysicsConfig::default()` (Earth gravity, one reserved worker), [`LOG_RETENTION`]
    /// and `StreamConfig::UNBOUNDED`, whose pace is `StreamPace::Free`.
    #[must_use]
    pub fn headless() -> Self {
        Self {
            layout: LayoutConfig::default(),
            regions: RegionControl::Directed,
            policy: RegionPolicy { activation_radius: 1, streaming_radius: 2, release_radius: 3 },
            physics: PhysicsConfig::default(),
            log_retention: LOG_RETENTION,
            stream: StreamConfig::UNBOUNDED,
        }
    }

    /// The configuration of a shown world: [`headless`](Self::headless) with
    /// `physics.reserved_workers` set to [`RECORD_RESERVATION`](crate::RECORD_RESERVATION),
    /// the workers a frame's record keeps while the physics step blocks (`README.md`, "The
    /// shown frame").
    #[must_use]
    pub fn shown() -> Self {
        let mut config = Self::headless();
        config.physics.reserved_workers = RECORD_RESERVATION;
        config
    }

    /// This configuration under the budgets of a binary that streams about one anchor (D194):
    /// [`StreamBudget::ONE_ANCHOR`], with `probe` as the driver's reading of host memory, and
    /// [`REGION_COLLISION_BYTES`] of a region's collision. The store's are
    /// `Budgets::STREAMED`, set where the store is made. A recorded session takes none of
    /// this, and a `Lockstep` world is refused a probe where it is built (D175).
    #[must_use]
    pub fn budgeted(mut self, probe: Option<HostProbe>) -> Self {
        self.stream.budget = StreamBudget::ONE_ANCHOR;
        self.stream.probe = probe;
        self.physics.region_collision_bytes = REGION_COLLISION_BYTES;
        self
    }
}

/// Where a server world starts.
#[derive(Clone, Debug)]
pub enum Start {
    /// Tick zero and the counter's first value; every region enters through the frames.
    Fresh,
    /// From a save ([`load`](crate::load), or a [`SavedWorld`] a save point produced): the
    /// saved tick and counter into the builder, every saved region into the streaming
    /// driver's stored state (`Server::kept`), from which the first step loads every one
    /// under `Directed`, and under `Anchored` the pinned ones, waiting for them, the
    /// lifecycle's `Load` requests bringing the others back as players join, so no saved
    /// region is lost; every player joins again through `sessions` (`README.md`,
    /// "Streaming", *A start from a save*). The saved world's binds go into the builder
    /// too (D142), so the world holds them before any region loads. `build_server` lists
    /// how such a start fails, and `Server::step` how its first step does.
    Loaded(SavedWorld),
}
