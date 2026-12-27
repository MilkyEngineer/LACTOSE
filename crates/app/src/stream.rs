//! Region streaming over the asset store (architecture sections 9.7, 14 and 15.2; D175):
//! the cooked world a binary runs, the driver that answers a world's region requests from
//! the store's residency surface (D173), its budgets and refusals, the records of the
//! regions that are not loaded, and the entry through which a shown world's regions reach
//! and leave a GPU scene (D172). `README.md`, "Streaming", states the rules.

mod driver;
mod scene;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Waker;
use std::time::Duration;

use lactose_anim::{ClipLoader, SkeletonLoader, StateMachineLoader};
use lactose_asset_api::{
    AssetCatalog, AssetFailure, AssetHandle, AssetId, AssetKind, AssetResidency, AssetSet,
    AssetVersion, Budgets, ErasedLoader, HoldId, LoadPriority, MemoryBudget, PinnedTable,
    PublishedAssets, Readiness, ResidencyStats, UntypedHandle, VersionTable,
};
use lactose_bundle::{Baseline, RegionLayout, RegionLayoutLoader};
use lactose_core::{AllocTag, Error, ErrorKind, Result};
use lactose_ecs::RegionId;
use lactose_persist::{EncodedSection, Migrations, RegionRecords, SchemaTable};
use lactose_physics_api::CollisionMeshLoader;
use lactose_sim::{RegionExport, RegionUrgency, ResidentAssets, TickInput};
use lactose_task::{Executor, WorkerClass};

/// The cooked world a binary runs: the store its content is published in and the layout
/// of its regions. What replaces `Cooked` in every signature of this crate (`README.md`,
/// "What `stream-impl` changes").
///
/// The binary builds the store, registers its loaders ([`simulation_loaders`] and its
/// own), mounts its packs and looks the layout up (`RegionLayout::ID`, one asset a cooked
/// world) before it builds a world. A session keeps the layout it started with: a layout
/// published later is not read, so a region's current baseline is fixed for a session.
#[derive(Clone)]
pub struct CookedWorld {
    /// The store, by its residency surface: the driver holds and releases through it and
    /// looks up through it, and a client's fold reads it as a catalogue.
    pub store: Arc<dyn AssetResidency>,
    /// The layout: each region's atlas cell, seed and current baseline. The handle keeps
    /// it whatever the store unloads.
    pub layout: AssetHandle<RegionLayout>,
}

impl CookedWorld {
    /// A cooked world with no region, over a store that publishes nothing: what a world
    /// that streams nothing is built over, a `Directed` world whose frames carry bundles
    /// the caller made, as every test before D175 is.
    #[must_use]
    pub fn empty() -> Self {
        let layout = RegionLayout::from_entries([]).expect("a layout of no region is valid");
        let version = AssetVersion::from_bits(1).expect("one is a version");
        let layout = UntypedHandle::new(RegionLayout::ID, version, layout)
            .downcast::<RegionLayout>()
            .expect("the handle holds a layout");
        Self { store: Arc::new(Nothing::default()), layout }
    }
}

/// The store of [`CookedWorld::empty`]: it publishes nothing, so every hold on an asset or
/// on a version of one fails as `NotFound`, and a hold on none is `Ready` with an empty
/// table.
#[derive(Default)]
struct Nothing {
    /// What each live hold answers: the failure of the lowest asset it names, if it names
    /// one.
    holds: Mutex<BTreeMap<u64, Option<AssetFailure>>>,
    next: AtomicU64,
}

impl Nothing {
    fn holds(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, Option<AssetFailure>>> {
        self.holds.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take(&self, lacks: Option<AssetFailure>) -> HoldId {
        // Relaxed: a counter that makes names unique; nothing is published through it.
        let bits = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        self.holds().insert(bits, lacks);
        HoldId::from_bits(bits).expect("numbered from one")
    }
}

/// `version` is the one asked for, or `None` where the newest was.
fn not_found(id: AssetId, version: Option<AssetVersion>) -> AssetFailure {
    AssetFailure { id, version, kind: ErrorKind::NotFound }
}

impl PublishedAssets for Nothing {
    fn request(&self, _: AssetId, _: AssetVersion, _: LoadPriority) {}

    fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
        Readiness::Failed(not_found(id, Some(version)))
    }
}

impl AssetCatalog for Nothing {
    fn request_newest(&self, _: AssetId, _: LoadPriority) {}

    fn newest(&self, id: AssetId) -> Readiness<UntypedHandle> {
        Readiness::Failed(not_found(id, None))
    }

    fn resolve(&self, set: &AssetSet) -> Readiness<VersionTable> {
        match set.iter().next() {
            Some(id) => Readiness::Failed(not_found(id, None)),
            None => Readiness::Ready(VersionTable::new()),
        }
    }

    fn generation(&self) -> u64 {
        0
    }
}

impl AssetResidency for Nothing {
    fn hold(&self, set: &AssetSet, _: LoadPriority) -> HoldId {
        self.take(set.iter().next().map(|id| not_found(id, None)))
    }

    fn hold_table(&self, table: &VersionTable, _: LoadPriority) -> HoldId {
        self.take(table.iter().next().map(|(id, version)| not_found(id, Some(version))))
    }

    fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
        let lacks = *self.holds().get(&hold.to_bits())?;
        Some(match lacks {
            Some(failure) => Readiness::Failed(failure),
            None => Readiness::Ready(
                PinnedTable::from_handles(VersionTable::new(), Vec::new())
                    .expect("an empty table and no handle agree"),
            ),
        })
    }

    fn release(&self, hold: HoldId) -> Result<()> {
        match self.holds().remove(&hold.to_bits()) {
            Some(_) => Ok(()),
            None => Err(Error::new(ErrorKind::NotFound, "no such hold")),
        }
    }

    fn unload(&self, _: AssetId, _: AssetVersion) {}

    fn set_budgets(&self, _: Budgets) {}

    fn stats(&self) -> ResidencyStats {
        ResidencyStats { holds: self.holds().len() as u64, ..ResidencyStats::default() }
    }
}

impl core::fmt::Debug for CookedWorld {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("CookedWorld").field("layout", &self.layout).finish_non_exhaustive()
    }
}

/// The loaders of the engine's kinds that a world or its driver reads: every
/// `SimulationAsset` kind an engine crate declares (`lactose-anim`'s clip, state machine
/// and skeleton; `lactose-physics-api`'s collision mesh, over
/// `lactose_physics_rapier::mesh_builder()`) and the region layout's. One list, so that
/// every binary whose worlds step registers the same loaders and two peers never differ
/// in what a typed read answers (verification, the row on which loaders a binary
/// registers; D173). A binary registers these with its store beside its own: a client
/// adds the renderer's four, a headless binary nothing.
///
/// The driver holds a world to it: a region whose pinned table holds an index-only handle
/// of a kind this list names is refused ([`StreamRefusal::Loader`]) and does not enter.
/// A game crate's own simulation kinds are not in the list and not checked: no game crate
/// declares one yet (`README.md`, "Not in this crate yet").
///
/// The collision mesh's loader is the one `collision-impl` wrote (D174), over the backend's
/// mesh builder.
#[must_use]
pub fn simulation_loaders() -> Vec<ErasedLoader> {
    vec![
        ErasedLoader::new(ClipLoader),
        ErasedLoader::new(StateMachineLoader),
        ErasedLoader::new(SkeletonLoader),
        ErasedLoader::new(CollisionMeshLoader::new(lactose_physics_rapier::mesh_builder())),
        ErasedLoader::new(RegionLayoutLoader),
    ]
}

/// The driver's own budgets (the milestone 3 plan, decision 5.14). The store's two, bytes
/// resident and bytes of loads in flight, are the store's (`lactose_asset_api::Budgets`),
/// set by the binary where it builds the store; their refusals reach the driver as a
/// hold's failure ([`StreamRefusal::Store`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct StreamBudget {
    /// The streaming budget's regions resident at once: the regions the driver holds
    /// anything of the store for, loading, loaded, or unloaded with their diff still
    /// running. A request past it waits, refused ([`StreamRefusal::Regions`]). The driver
    /// unloads nothing to make room, so a number below the regions one anchor keeps
    /// loaded leaves that anchor's ring part loaded for as long as the anchor stays.
    pub regions: u32,
    /// A region's budget: the bytes of host memory one resident region may take under
    /// each tag, indexed by `AllocTag as usize`, its resident baseline counted
    /// (`AllocTag::Asset`). `u64::MAX` is no limit under that tag, however many regions
    /// are resident: the product of [`StreamRefusal::HostBytes`] saturates. Read only
    /// where [`StreamConfig::probe`] is `Some`.
    pub region_bytes: [u64; AllocTag::COUNT],
    /// The regions a step takes in: how many of the bundles that are ready a poll puts into
    /// its frame, the most urgent first, where the poll is not a wait's. The others keep
    /// their holds and enter in later steps. A pace and no limit: it refuses nothing, and
    /// it counts regions, so it bounds no region's own rows. Never counted and never held
    /// back: a caller's own bundles, later tables and failures. At least one:
    /// [`build_server`](crate::build_server) refuses zero as `InvalidData`, since no region
    /// would ever enter (`README.md`, "Streaming", *What a step takes in*).
    pub entering: u32,
}

impl StreamBudget {
    /// No limit of any kind: a library's default, which a binary replaces and a recorded
    /// session or a test keeps.
    pub const UNBOUNDED: Self =
        Self { regions: u32::MAX, region_bytes: [u64::MAX; AllocTag::COUNT], entering: u32::MAX };

    /// What a binary gives a world one anchor streams (D194). 64 regions, over the 61 one
    /// anchor has resident at a jump under `RegionPolicy`'s default, so it is refused none
    /// unless it crosses a border or jumps again while a jump is under way: a region refused
    /// then loads as those the anchor left behind leave, one a tick. 8 MiB of `AllocTag::Asset` a
    /// region, a brake on a start and no bound on what a started load takes, and no other
    /// tag, since no other follows the regions. One region a step.
    pub const ONE_ANCHOR: Self = {
        let mut region_bytes = [u64::MAX; AllocTag::COUNT];
        region_bytes[AllocTag::Asset as usize] = 8 << 20;
        Self { regions: 64, region_bytes, entering: 1 }
    };

    /// What a binary gives a server's world that thirty-two anchors stream (`README.md`,
    /// *Budgets*, *A server's numbers*). 144 regions is the number of a grid of twelve a side
    /// and not of thirty-two anchors: that many apart hold the whole of it and are refused
    /// none. On a wider grid they ask for more, up to 36 each and 1,152 together, and what
    /// passes 144 is refused as a value until others leave, so a world of one sets its own
    /// number. The share of a region and the one region a step are
    /// [`ONE_ANCHOR`](Self::ONE_ANCHOR)'s.
    pub const THIRTY_TWO_ANCHORS: Self = Self { regions: 144, ..Self::ONE_ANCHOR };
}

/// The live bytes the process's allocator charges to a tag: the binary's function over
/// its `TaggedAlloc` static (`TaggedAlloc::stats(tag).live`), which a library cannot name.
pub type HostProbe = fn(AllocTag) -> u64;

/// When a step waits for the driver.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum StreamPace {
    /// A step never waits, but the first step of a world started from a save, which waits
    /// under either pace (`README.md`, "Streaming", *A start from a save*): a region
    /// enters with the first tick that begins after its work is done and in which its turn
    /// comes, [`StreamBudget::entering`] regions a tick. Which tick that is depends on the
    /// machine; the frames that result are the session's recorded input.
    /// What a binary runs.
    #[default]
    Free,
    /// A step does not begin until the driver is [`settled`](Streamer::settled): a region
    /// requested at the sync point of tick `T` enters with tick `T + 1` or is refused
    /// there, and an unload of tick `T` has its records kept before tick `T + 1` begins.
    /// One wait lasts at most [`SETTLE_LIMIT`].
    ///
    /// The session is then a function of its inputs, whatever order the store's work ends
    /// in, on two preconditions that are the binary's to meet (`README.md`, "Streaming",
    /// *Determinism*): the store's index is fixed before anything is asked of the store,
    /// no mount and no retire after its first request or hold, whoever makes it; and the
    /// store's memory budget refuses nothing
    /// (`lactose_asset_api::MemoryBudget::UNBOUNDED`), while its IO window may be set,
    /// before the session's first hold and not changed during it. The driver can see
    /// neither through the store's traits, so a session that breaks one is not refused:
    /// it runs and waits as before, and its frames are then its recorded input, as under
    /// [`Free`](Self::Free). Each step's wait looks for the mark a broken one leaves
    /// ([`StreamStats::lockstep_memory_refusals`],
    /// [`StreamStats::lockstep_unasked_tables`]): an `error` log, the counter and a
    /// `debug_assert!`. The assertion's panic unwinds to a caller that drives the step on
    /// its own thread, as `Headless::step` does through `block_on`; in a task of the
    /// executor it aborts the process.
    ///
    /// What a SOUR session runs, and a test that names the tick a region loads or unloads
    /// at. A test helper that opens a SOUR recorder for a world asserts this pace first:
    /// a [`Free`](Self::Free) session records no hash under SOUR.
    Lockstep,
}

/// The longest one wait for the driver lasts: a [`StreamPace::Lockstep`] step's, and the
/// first step's of a world started from a save. Past it the step fails with
/// `ErrorKind::ResourceExhausted`, the server kept and nothing stepped, and the error
/// names each region waited for and what its load waits on; a later step waits again from
/// where the driver stands (`README.md`, "Streaming", *Determinism*). Sixty seconds:
/// longer than any load of a test or of a recorded session, and under the test runner's
/// own limit, so a load that never ends fails with its region named and not as a test
/// that was killed.
pub const SETTLE_LIMIT: Duration = Duration::from_secs(60);

/// What the assembly decides for a world's streaming: `WorldConfig::stream`, once
/// `stream-impl` adds the field.
#[derive(Clone, Copy, Debug)]
pub struct StreamConfig {
    /// The driver's budgets, and the regions a step takes in.
    pub budget: StreamBudget,
    /// How the driver reads host memory, or `None`: the region budget is then not
    /// applied. The allocator's counters are no function of a recorded session's inputs, so
    /// [`build_server`](crate::build_server) refuses one under [`StreamPace::Lockstep`].
    pub probe: Option<HostProbe>,
    /// When a step waits for the driver.
    pub pace: StreamPace,
}

impl StreamConfig {
    /// No budget, no probe, [`StreamPace::Free`].
    pub const UNBOUNDED: Self =
        Self { budget: StreamBudget::UNBOUNDED, probe: None, pace: StreamPace::Free };

    /// Refuses a store's `budgets` a world of this configuration cannot run over: under
    /// [`StreamPace::Lockstep`] a finite memory budget, since what a store has resident as a
    /// load is accepted is the machine's timing, and so would its refusal be
    /// (`README.md`, "Streaming", *What `Lockstep` asks of the store*). The window is allowed:
    /// it refuses by a load's own size, and holds back the rest.
    /// [`Headless::start`](crate::Headless::start) asks this, and so does whoever else makes a
    /// store for a world: the server is handed its store and cannot.
    ///
    /// # Errors
    ///
    /// `InvalidData`.
    pub fn check_store(&self, budgets: Budgets) -> Result<()> {
        if self.pace == StreamPace::Lockstep && budgets.memory != MemoryBudget::UNBOUNDED {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!(
                    "a `Lockstep` world's store has a memory budget of {} bytes: what it refuses \
                     is the machine's timing",
                    budgets.memory.resident_bytes
                ),
            ));
        }
        Ok(())
    }
}

/// The store's priority for a region's holds, from the urgency the lifecycle reports for
/// it: the anchor's priority in the high four bits, capped at 15, and in the low four 15
/// less the distance in cells, floored at zero. A higher anchor priority outranks any
/// distance, the nearer of two regions of one priority loads first, and a pinned region
/// (`RegionUrgency::PINNED`) is `LoadPriority(255)`: at the top, and not alone there,
/// since a source of priority 15 or more in the region's own cell maps to 255 as well. A
/// priority above 15 reads as 15 and a distance above 15 as 15; among urgencies whose
/// priority is at most 15 the result never falls as the urgency rises. Decides only the
/// order the store starts loads in: the driver orders its own starts and the scene's turn
/// by the `RegionUrgency` itself.
#[must_use]
pub const fn load_priority(urgency: RegionUrgency) -> LoadPriority {
    let priority = if urgency.priority > 15 { 15 } else { urgency.priority };
    let distance = if urgency.distance > 15 { 15 } else { urgency.distance };
    // Both are at most 15, so the value fits in a byte.
    LoadPriority(((priority << 4) | (15 - distance)) as u8)
}

/// What a shown world's render side is to the driver: the GPU scene's entry for a
/// region's arrival and departure (D172), named over `lactose-asset-api`'s handles so
/// that this crate names no renderer. `stream-impl` makes it a supertrait of
/// `RenderSide`; `lactose-app-client`'s object forwards `admit` to
/// `Renderer::admit(&RegionArrival { region, assets })` and `release` to
/// `Renderer::release`.
///
/// The driver calls these from the task that drives the frame, in the scene's turn
/// ([`Streamer::sync_scene`]): in a frame that draws, after the last render task is taken
/// back and `open` has answered `Ready`, before the frame's passes, which is where
/// `Renderer::prepare` could be called and so where D172 allows `admit` and `release`.
/// The calls go through the `&mut` that task holds while it owns the render side by
/// value. So no call runs beside `RenderSide::draw`, whose `prepare` belongs to the
/// render task, and none beside a pass of extract.
pub trait RegionScene {
    /// Admits `region` with its asset set as the store pinned it, whole:
    /// `PinnedTable::handles()`. A refusal is whole and is that region's alone: after one
    /// the scene holds what it held before the call.
    ///
    /// Returns the bytes the admission queued for later frames to carry
    /// (`Admission::bytes`): those of each asset new to the scene and of the region's
    /// static block, and nothing for an asset the scene already holds. The driver sums
    /// them ([`StreamStats::admitted_bytes`], [`StreamStats::readmitted_bytes`]).
    fn admit(&mut self, region: RegionId, assets: &[UntypedHandle]) -> Result<u64>;

    /// Lets `region` go. `NotFound` for a region the scene does not hold.
    fn release(&mut self, region: RegionId) -> Result<()>;

    /// A count that changes whenever the object makes its scene anew in place, and at no
    /// other time. The driver reads it at the start of each turn and admits every loaded
    /// region again when it has moved. An object made new for a world shown again
    /// (`show_again`, after a lost device) owes the count nothing: `show_again` clears the
    /// driver's record of it, and the turn that follows admits every loaded region.
    fn epoch(&self) -> u64;
}

/// The saved state of a region that is not loaded, as the driver holds it. A load reads it
/// and changes nothing of it: it leaves [`Streamer::stored`] only when the world has
/// loaded the region ([`Streamer::accepted`]), so a load that is cancelled, that fails or
/// whose bundle the world refuses leaves it as it was.
#[derive(Clone, Debug)]
pub enum StoredRegion {
    /// Records the session made: the diff of an unload's export.
    Records {
        /// The records, at the registry's schemas, against the region's current baseline.
        records: Arc<RegionRecords>,
        /// The table the region had entered the tick with when it was exported, for the
        /// section the next save writes.
        assets: Option<VersionTable>,
    },
    /// A section of the save the session started from, never read: carried to the next
    /// save as it is (`Container::carry`), decoded when its region is wanted.
    Section(Arc<EncodedSection>),
}

/// A request the driver could not meet, as a value: reported from [`Streamer::poll`] or
/// [`Streamer::sync_scene`] when it arises, and again only when its variant, its tag or
/// its kind changes while the request stands; counted in [`StreamStats`] and logged at
/// `warn` each time it is reported. The request stands, and each variant says when it is
/// tried again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StreamRefusal {
    /// [`StreamBudget::regions`] is full. The request waits, and starts at the first poll
    /// that finds room: of the requests that wait, the most urgent first, then the lowest
    /// `RegionId`.
    Regions {
        /// The region that waits.
        region: RegionId,
        /// The budget.
        budget: u32,
    },
    /// Under `tag` the process holds more than the resident regions' budgets and one
    /// more: `live` is greater than `limit`. Both saturate, so no reading and no budget
    /// overflows or underflows. The probe is read again at each poll while the request
    /// waits, since a reading falls for reasons the driver does not see.
    HostBytes {
        /// The region that waits.
        region: RegionId,
        /// The first tag over, in `AllocTag::ALL`'s order.
        tag: AllocTag,
        /// What the probe read less what it read when the driver was built, or zero
        /// where the process has shrunk below that floor.
        live: u64,
        /// `region_bytes[tag]` times the regions resident and one, or `u64::MAX` where
        /// the product is greater. A tag whose `region_bytes` is `u64::MAX` is never
        /// over.
        limit: u64,
    },
    /// The store refused a load of the region's hold under one of its own budgets: the
    /// hold failed with `ResourceExhausted`. The load ends and its holds are released;
    /// the request waits, and starts again from its first hold once the driver has let
    /// something go: at the first poll called after it has taken back both that release
    /// and one that can have lowered the store's charge, in the poll that started the
    /// refused hold's task or later. Such a release is that of a region's last holds,
    /// another's or this one's own from before the refused try (an unload's, or those of a
    /// load that was cancelled, that the sync point refused or that failed otherwise than as
    /// `Store`), or that of a wider hold that failed otherwise than for the store's memory.
    ///
    /// The release of holds the store refused for memory is no such release, this
    /// region's own and another's alike: it gives back only what its own try charged. Nor
    /// is memory the driver did not free itself (`README.md`, "Streaming", *Budgets*,
    /// *When a refused request is tried again*).
    ///
    /// One try more is owed where the part charge of another refused try can have been
    /// what refused this one (*A refused try's part charge*). A request whose last try
    /// overlapped another region's load that ended as `Store`, or a wider hold that
    /// failed with `ResourceExhausted`, each beginning before the other's release was
    /// taken back, starts once again, however many such tries it overlapped. It comes to
    /// be owed at the poll that takes back the last of their releases and its own. Owed
    /// tries start one at a time, at a poll that finds none in flight, in the order
    /// their requests came to be owed: the earlier poll first, and the driver's order
    /// among the requests one poll left owed. So a request owed again, its owed try
    /// having overlapped a refused try, starts behind every request already owed. A try
    /// that overlapped no refused try is owed nothing.
    ///
    /// A new try's holds answer `Pending` while what they retry is in flight, and a retry
    /// refused as before is not reported again.
    Store {
        /// The region that waits.
        region: RegionId,
        /// The store's failure.
        failure: AssetFailure,
    },
    /// The scene does not hold the region at its current table. The region is loaded and
    /// steps either way (`README.md`, "Streaming", *The scene*).
    ///
    /// - `ResourceExhausted`: a pool refused the admission. The scene holds nothing of
    ///   the region and none of its static instances is drawn. It is offered again in
    ///   later turns, one such region a turn: the one whose last refusal is the oldest,
    ///   then the first in the driver's order, among those whose table disagrees with
    ///   no table the scene holds when the turn's step that admits loaded regions
    ///   begins (the README's step 5, after the regions that moved were released and
    ///   admitted again), offered among that turn's arrivals in that order. One whose
    ///   table disagrees then gives the turn to the next oldest and keeps the age of
    ///   its refusal.
    /// - `VersionMismatch`: the driver made no call, because the region's table names an
    ///   asset at another version than a region the scene holds and keeps. A region the
    ///   scene already held stays held and drawn at the table it was given; one it did
    ///   not hold stays out. Either is offered in the first turn the versions agree, a
    ///   region a pool had refused before in its turn among the pool's.
    /// - Any other kind: `admit` refused the table itself. The scene holds nothing of
    ///   the region, and it is offered again when its table moves or the scene is made
    ///   anew, not before.
    Scene {
        /// The region whose current table the scene lacks.
        region: RegionId,
        /// The kind, as above.
        kind: ErrorKind,
    },
    /// The region's table holds an index-only handle of a kind [`simulation_loaders`]
    /// names: this binary registered no loader for it. Not tried again.
    Loader {
        /// The region that does not enter.
        region: RegionId,
        /// The asset.
        asset: AssetId,
        /// Its kind.
        kind: AssetKind,
    },
    /// The region cannot be made ready: it is not in the layout (`NotFound`), its section
    /// does not decode, its records do not stage or do not bundle, a hold of its load
    /// failed for a reason other than the store's budget, or a task of its load was
    /// cancelled because the executor is shutting down (`Cancelled`). Not tried again
    /// while the request stands; a `Cancel` and a new request try again.
    Load {
        /// The region that does not enter.
        region: RegionId,
        /// The error's kind.
        kind: ErrorKind,
    },
}

impl StreamRefusal {
    /// The region refused.
    pub(crate) fn region(&self) -> RegionId {
        driver::region_of(self)
    }

    /// The kind a step that cannot go on without the region fails with: `ResourceExhausted`
    /// for a budget's refusal, `Unsupported` for [`Loader`](Self::Loader), and the kind the
    /// refusal carries for the others.
    pub(crate) fn kind(&self) -> ErrorKind {
        match *self {
            Self::Regions { .. } | Self::HostBytes { .. } | Self::Store { .. } => {
                ErrorKind::ResourceExhausted
            }
            Self::Loader { .. } => ErrorKind::Unsupported,
            Self::Scene { kind, .. } | Self::Load { kind, .. } => kind,
        }
    }
}

/// The driver's counts and gauges, for `measure-m3`, `budgets` and the tests that provoke
/// each refusal. Counts are of the driver's life and never fall.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct StreamStats {
    /// Regions resident now, between two polls. A poll compares [`StreamBudget::regions`]
    /// with this count as it begins, and one more for each load it has started: an unload's
    /// diff that has ended counts until that poll takes it back, after its starts.
    pub resident: u32,
    /// The highest count so far, as a start left it or as a poll ended. No start was made
    /// that a [`StreamBudget::regions`] of this would have refused.
    pub resident_peak: u32,
    /// Of `resident`, the regions whose bundle is ready and in no frame yet, between two
    /// polls: they wait for a step to take them in ([`StreamBudget::entering`]).
    pub waiting_to_enter: u32,
    /// Bundles the driver put into a frame.
    pub entered: u64,
    /// Exports diffed and kept.
    pub unloaded: u64,
    /// Regions whose set was widened for a resident's asset.
    pub widened: u64,
    /// [`StreamRefusal::Regions`] reported.
    pub refused_regions: u64,
    /// [`StreamRefusal::HostBytes`] reported.
    pub refused_host_bytes: u64,
    /// [`StreamRefusal::Store`] reported.
    pub refused_store: u64,
    /// [`StreamRefusal::Scene`] reported.
    pub refused_scene: u64,
    /// [`StreamRefusal::Loader`] reported.
    pub refused_loader: u64,
    /// [`StreamRefusal::Load`] reported.
    pub refused_load: u64,
    /// Admissions the scene accepted, a region admitted again counted again.
    pub admitted: u64,
    /// The bytes those admissions queued, summed: what [`RegionScene::admit`] returned.
    pub admitted_bytes: u64,
    /// Of `admitted`, the admissions that followed the driver's own release of the region
    /// for a table that moved, a widened set or a later table: in the turn of the release
    /// or, where a pool refused that one, in a later turn. A scene made anew holds
    /// nothing, so its admissions are counted in `admitted` alone.
    pub readmitted: u64,
    /// Of `admitted_bytes`, the bytes those readmissions queued: what a moved table cost
    /// the frames that carry the region again.
    pub readmitted_bytes: u64,
    /// Records a rebase dropped, summed (`StagedRegion::dropped`).
    pub dropped_records: u64,
    /// Sections whose saved table was not the table the store resolved.
    pub tables_moved: u64,
    /// Calls of `AssetResidency::pinned` (verification, the row on its cost), the second
    /// read of a look that answered `Failed` among them.
    pub looks: u64,
    /// Loads the store's memory budget refused since the driver was built, as the last
    /// [`StreamPace::Lockstep`] wait read them: `ResidencyStats::refused_resident` less
    /// its reading when the driver was built. Above zero, `Lockstep`'s second
    /// precondition was broken. Zero under [`StreamPace::Free`], where it is not read.
    pub lockstep_memory_refusals: u64,
    /// Later tables a loaded region's own hold gave in a [`StreamPace::Lockstep`]
    /// session, which a store whose index was fixed before anything was asked of it
    /// never gives; a widening's table, from its wider hold, is not one. Above zero,
    /// `Lockstep`'s first precondition was broken. Zero under [`StreamPace::Free`], where
    /// it is not counted.
    pub lockstep_unasked_tables: u64,
    /// The longest `AssetResidency::hold` a background task of the driver's ran.
    pub hold_longest: Duration,
    /// The longest `AssetResidency::release`.
    pub release_longest: Duration,
    /// The longest [`Streamer::sync_scene`], on the frame's task: what a scene's turn
    /// costs the frame it runs in, its releases and admissions together.
    pub turn_longest: Duration,
}

/// What one [`Streamer::poll`] did.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct StreamFrame {
    /// The regions whose bundle this poll put into the frame, ascending.
    pub entered: Vec<RegionId>,
    /// The refusals this poll reports, in ascending region order.
    pub refusals: Vec<StreamRefusal>,
}

/// The streaming driver of one server world: it answers the lifecycle's requests from the
/// store, keeps the records of every region that is not loaded, and offers each loaded
/// region to a scene. `Server` owns one from `stream-impl` on, in place of `Cooked`, its
/// baselines and its store; it is public so that its rules are tested on it.
///
/// **Ownership.** One owner, the task that drives the frame; every method takes `&mut
/// self` or `&self` from that task and none blocks or waits. The driver holds, by
/// `RegionId`: each region's holds as `HoldId` values, never keys and never saved; the
/// baseline, the staged records, the pinned table and the ready bundle of each region it
/// loads; the join handle of each background task it started; and a clone of the executor
/// it was built with, on which all of them run. Steps of the store (`hold`, `release`) and pure work
/// (`EncodedSection::decode`, `Loader::stage`, `Loader::bundle`,
/// `RegionRecords::from_export`) run on `WorkerClass::Background` tasks and come back
/// through their join handles, which [`poll`](Self::poll) looks at and never awaits. One
/// piece of pure work is the exception: the replacement of a caller's entry for a region
/// the driver stores is built in `poll`, on the owner's thread, under `Directed` alone.
/// Lookups (`generation`, `pinned`, `newest`, and `stats` for a `Lockstep` wait's check)
/// are made from the owner's thread and never wait (D173). What is shared between threads
/// is immutable or the store's own: the `Arc<dyn AssetResidency>`, `Arc<Baseline>`,
/// `Arc<RegionRecords>`, `Arc<EncodedSection>`, `Arc<SchemaTable>`, `Arc<Migrations>` and
/// the layout's handle. The driver has no lock, no atomic and no channel of its own.
///
/// **A hold's name is never lost.** A `HoldId` is plain data and a hold has no other
/// owner, so a task that may return one is never dropped: where the driver no longer
/// wants the hold (a `Cancel`, a load that ended, the driver's own drop), the task moves
/// into the background task that releases, which awaits it and releases the name it
/// returns. Where a new hold takes the place of an old one, the old one is released only
/// after the new one's task has returned its name (`README.md`, "Streaming", *Holds*).
/// The body of a task that takes a hold is the one `hold` call; the body of a task that
/// releases is one `release` for each name it was given, after the hold tasks moved into
/// it. Neither awaits anything else, so a wait for the driver's own tasks is never a wait
/// for a load.
///
/// **Large content is dropped off the owner's thread.** An unloaded region's baseline, and
/// the bundle of a load that ends before it entered, move into the task that releases the
/// region's holds. A table a later one replaced is kept until the first
/// [`poll`](Self::poll) that finds in its `input`, at the poll's start and before it adds an
/// entry, no `assets` entry the driver made for the table's region: the
/// sync point that took the entry dropped the world's clone of the replaced table, and a
/// step that failed before its sync point leaves the entry in `input`. The table is then
/// moved into a background task. Where the driver replaces its entry in a frame that has
/// not stepped, a second later table for the region, the new entry stands in its place and
/// the wait passes to it: the table the world still holds stays kept. The table of the
/// entry replaced never reached the world, and is moved into a background task in that
/// poll. The table a scene was given goes the same way when its region moves from it or
/// leaves the scene. The driver drops no table on the owner's thread. At its end its tables
/// and baselines are dropped in the task that releases, after the last release, and its
/// `Arc` of the store after them; the world's own clones go where the world is dropped,
/// in no stated order against that task (*Threads*).
pub struct Streamer {
    executor: Executor,
    cooked: CookedWorld,
    config: StreamConfig,
    schemas: Arc<SchemaTable>,
    migrations: Arc<Migrations>,
    state: driver::State,
    scene: scene::SceneState,
}

impl Streamer {
    /// A driver over `cooked` for a world of `schemas` and `migrations`, holding `stored`
    /// as the saved state of the regions not loaded (a `SavedWorld`'s regions, or none).
    /// Keeps a clone of `executor`, on which every task of the driver's runs, the one its
    /// drop starts among them; the store behind `cooked` keeps one as well, so the driver
    /// adds no owner the pools did not already have. Samples `config.probe` once for the
    /// floor the region budget is measured from, and under [`StreamPace::Lockstep`] reads
    /// the store's `ResidencyStats::refused_resident` once, a lookup, as the count the
    /// wait's check measures from. It makes no other call on the store and starts no
    /// task.
    #[must_use]
    pub fn new(
        executor: &Executor,
        cooked: CookedWorld,
        schemas: Arc<SchemaTable>,
        migrations: Arc<Migrations>,
        config: StreamConfig,
        stored: BTreeMap<RegionId, StoredRegion>,
    ) -> Self {
        let kinds = simulation_loaders().iter().map(ErasedLoader::kind).collect();
        let mut state = driver::State::new(kinds);
        state.stored = stored;
        if let Some(probe) = config.probe {
            for tag in AllocTag::ALL {
                state.floor[tag as usize] = probe(tag);
            }
        }
        if config.pace == StreamPace::Lockstep {
            state.refused_base = cooked.store.stats().refused_resident;
        }
        Self {
            executor: executor.clone(),
            cooked,
            config,
            schemas,
            migrations,
            state,
            scene: scene::SceneState::default(),
        }
    }

    /// Answers `RegionRequest::Load { region }`: records that the region is wanted at
    /// `urgency` (`RegionLifecycle::urgency`, or `RegionUrgency::PINNED` for a region a
    /// start queues), and does no more. The next [`poll`](Self::poll) starts the load or
    /// refuses it, among every request that waits, the most urgent first. So of two
    /// requests made between two polls the more urgent is served first, whichever was
    /// made first. A region already wanted, loading or loaded is left as it is. A region
    /// whose unload's diff is still running is recorded like any other, and its load
    /// starts once those records are kept.
    pub fn request(&mut self, region: RegionId, urgency: RegionUrgency) {
        self.request_inner(region, urgency);
    }

    /// Tells the driver the urgency of a region that waits or is loading: from now on the
    /// driver orders the region by `urgency` (`README.md`, "Streaming", *Order*). Where
    /// the region is loading and [`load_priority`] of it is higher than the priority the
    /// hold its load waits on was taken at, the driver takes a second hold on the same
    /// set at the new priority, on a background task, and releases the first only once
    /// the second's task has returned its name (D173, "a method that changes a hold's
    /// priority"): released first, a waiting load that the first hold alone wanted would
    /// be cancelled and then accepted again behind its equals. A lower priority changes
    /// no hold. A region that is loaded, or not wanted, is left as it is.
    pub fn urgency(&mut self, region: RegionId, urgency: RegionUrgency) {
        self.urgency_inner(region, urgency);
    }

    /// Answers `RegionRequest::Cancel { region }`: the request is withdrawn. A load in
    /// progress ends, one whose bundle waits to enter like any other, and its holds are
    /// released on a background task; a hold whose name a task has yet to return is among
    /// them, that task moving into the release, awaited there and never dropped. The
    /// region's stored state is as it was. A bundle already put into a frame is the world's to
    /// refuse, and [`refused`](Self::refused) then ends it.
    pub fn cancel(&mut self, region: RegionId) {
        self.cancel_inner(region);
    }

    /// Before each step, on the task that drives the frame. In this order:
    ///
    /// 1. it reads the store's generation, once, before any look;
    /// 2. it starts the requests that wait, as the budgets allow with the driver as it
    ///    stood when the poll was called: the most urgent first, then the lowest
    ///    `RegionId`; a request the budgets refuse is reported here (`README.md`,
    ///    "Streaming", *Budgets*);
    /// 3. working the regions in ascending `RegionId` order, it takes what the driver's
    ///    background tasks finished, looks at each hold that is owed a look
    ///    (`AssetResidency::pinned`: once when the hold's name is taken, and again
    ///    whenever the generation read in step 1 is not the one read in step 1 of the
    ///    poll of its last look; never otherwise) and moves each region's load on. A look
    ///    that answers `Failed` is not acted on. The driver asks `AssetCatalog::newest` of
    ///    each asset of the hold's set; if any is `Pending` it waits for the generation,
    ///    and if none is it calls `pinned` again and acts on that answer;
    /// 4. it puts into the frame, of the regions whose bundle is ready, the first
    ///    [`StreamBudget::entering`] in the driver's order at the urgencies it has now:
    ///    the greater urgency, then the lower `RegionId`. Under [`StreamPace::Lockstep`],
    ///    and in the polls of the wait `Server::step` makes at the first step from a save,
    ///    it puts in all of them (`README.md`, "Streaming", *What a step takes in*).
    ///
    /// A driver that read the generation after its looks would miss a publication made
    /// between the two and never look again. It fills `input`:
    ///
    /// - `loaded` gains the bundle of each region step 4 takes, its load whole: its
    ///   baseline, its staged records and its pinned table (`RegionBundle::assets` is
    ///   `Some`: a region the driver loads never enters without the table of its set);
    /// - an entry of `loaded` the caller put there for a region the driver stores and is
    ///   not loading itself is replaced by the stored state, built here, on the task that
    ///   drives the frame, as `Server::step` builds it today: the section decoded if it
    ///   is one, then `Loader::stage` over the entry's baseline and `Loader::bundle` in
    ///   the entry's mode with the entry's table as it is, `None` included. The driver
    ///   takes no hold for such a region and does not widen its table: a caller that
    ///   carries its own bundles answers for their tables. A stored state that cannot be
    ///   staged or bundled is [`StreamRefusal::Load`], the entry leaves the frame and the
    ///   stored state is kept;
    /// - an entry of `loaded` the caller put there for a region whose unload's diff is
    ///   still running leaves the frame, and its replacement is built by the first poll
    ///   that finds those records kept and goes into that poll's frame; the driver is not
    ///   [`settled`](Self::settled) meanwhile;
    /// - `assets` gains a loaded region's later table, when a hold of the region comes to
    ///   read another: a widened set, or a version the store published since;
    /// - `failures` gains the failure of a hold that failed, which is the answer of the
    ///   second `pinned` of step 3 and never of the first, and each distinct failure once
    ///   for a region while it stays wanted or loaded (`README.md`, "Streaming",
    ///   *Failures*). A hold taken to try again answers `Pending` while what it retries
    ///   is in flight (D173 as amended with D175), so the failure of the try before is
    ///   never read as the retry's.
    ///
    /// What a poll leaves in `input` is a function of which work had ended at each poll so
    /// far, never of the order it ended in between two. Fails only where an unload's diff
    /// failed: that region's saved state is lost, and the caller ends the world as
    /// `Server::step` does today.
    pub fn poll(&mut self, input: &mut TickInput) -> Result<StreamFrame> {
        self.poll_with(input, Waker::noop(), self.config.pace == StreamPace::Lockstep, None)
    }

    /// After a step, for each bundle of the step's frame that the sync point loaded, the
    /// driver's own or the caller's, with the bundle's baseline. The region is loaded
    /// from here on: its [`StoredRegion`], if the driver held one, leaves
    /// [`stored`](Self::stored) now and not before; the driver records the baseline,
    /// which the region's unload diffs against; and every diff of the region that is
    /// running when this call is made is superseded, here and for good: its records are
    /// dropped when it ends and never kept, whatever is loaded then, since the frame
    /// replaced the state it reads, while the holds the unloaded region had are released
    /// as after any unload. For a caller's own bundle (a `Directed` frame's entry) the
    /// driver holds nothing of the store and no table, and offers the region to no scene.
    pub fn accepted(&mut self, region: RegionId, baseline: Arc<Baseline>) {
        self.accepted_inner(region, baseline);
    }

    /// After a step, for each bundle of the step's frame that the sync point refused (a
    /// `LoadFailure`): the region is not loaded and its stored state is as it was. A
    /// load of the driver's own ends there: its holds are released on a background task,
    /// and the region is not offered again while its request stands; a `Cancel` and a new
    /// request try again. The world's `LoadFailure` is the report, and the driver adds no
    /// refusal of its own.
    pub fn refused(&mut self, region: RegionId) {
        self.refused_inner(region);
    }

    /// After a step, for each export the lifecycle made (an unload, under either
    /// control): the save's code path. Starts `RegionRecords::from_export` on a
    /// background task against the baseline the driver has recorded for the region when
    /// the call is made, which the region's hold keeps resident. So the caller makes it
    /// before [`accepted`](Self::accepted) for a region that was loaded when the step
    /// began, and after it for a region the step itself loaded.
    ///
    /// When the records are kept ([`StoredRegion::Records`], with the table the region
    /// had), and only then, the region's holds are released, on a background task.
    /// Released first, the store would unload the baseline while the diff still reads it
    /// through its handle, and those bytes would be alive and charged to no budget for as
    /// long as the diff ran. Until the records are kept the driver is not
    /// [`settled`](Self::settled), a request for the region does not start and a save
    /// point waits, so every reader of the region's records sees the export of one tick.
    ///
    /// A diff that [`accepted`](Self::accepted) superseded, one frame having unloaded the
    /// region and carried a caller's bundle for it, has its records dropped and never
    /// kept: [`stored`](Self::stored) holds no loaded region, and where the region is
    /// unloaded again before that diff ends, the later unload's records are the ones
    /// kept, whichever diff ends first. The release goes on all the same, and a
    /// superseded diff that fails is logged and ends nothing. A save point that keeps or
    /// drops a diff's records starts that region's release itself, on a background task
    /// it does not await.
    pub fn unloaded(&mut self, export: RegionExport) {
        self.unloaded_inner(export);
    }

    /// After a step, for each `RegionLifecycle::take_resident_assets` entry: the region's
    /// set gains the assets a resident names beyond its table. The driver takes a hold on
    /// the wider set, on a background task, at [`load_priority`] of the urgency it last
    /// had for the region, and keeps the region's own hold beside it. When the wider hold
    /// answers `Ready`, its table replaces the region's through `TickInput::assets`, the
    /// wider hold becomes the region's, and only then is the hold before it released; the
    /// scene is given the region again in its turn. A wider hold that fails is reported
    /// as a failure and released, and the region keeps the hold and the table it had
    /// (`README.md`, "Streaming", *Widening*). An entry for a region that is not loaded
    /// is dropped.
    pub fn widen(&mut self, residents: ResidentAssets) {
        self.widen_inner(residents);
    }

    /// The scene's turn, once in each frame of a shown world that draws, while the task
    /// that drives the frame owns the render side and a region is open (`README.md`,
    /// "Streaming", *The scene*, which is the rule in full). From its own records of what
    /// it gave `scene`, and before any call that could be refused, the driver decides
    /// what the turn does:
    ///
    /// 1. A scene whose [`epoch`](RegionScene::epoch) has moved holds nothing: the driver
    ///    forgets what it gave.
    /// 2. Every region the scene holds that is no longer loaded is released.
    /// 3. A region the scene holds at an older table than its current one either moves
    ///    or is held back. It is held back, and stays held and drawn at the table the
    ///    scene has, when its current table names an asset at another version than the
    ///    current table of another held region, or than the table the scene was given
    ///    for a region that is held back. The second half is applied until it holds back
    ///    no further region, as the README's step 3 gives it: that step is the rule, and
    ///    this sentence its summary. Every region that moves is released before any is
    ///    admitted, and each is then admitted with its current table: no frame is
    ///    prepared between the two.
    /// 4. Loaded regions the scene does not hold are admitted, each with its current
    ///    table: every one never offered to this scene at that table and, of those a pool
    ///    refused in an earlier turn, the one whose last refusal is the oldest among those
    ///    whose table disagrees with no table the scene holds when this step begins, all
    ///    offered together in the driver's order (the README's *Order*). A region whose
    ///    table names an asset at another version than a region the scene holds is passed
    ///    over with no call; a pool-refused one so passed over gives the turn to the next
    ///    oldest and keeps the age of its refusal.
    ///
    /// A refused admission leaves the region held by no scene, and
    /// [`StreamRefusal::Scene`] says by its kind when it is offered again; the driver
    /// never admits a region again with an older table. Returns the refusals to report.
    /// Makes no call on the store and starts no task, and nothing it records is read by
    /// [`poll`](Self::poll), by [`settled`](Self::settled) or by a budget.
    pub fn sync_scene(&mut self, scene: &mut dyn RegionScene) -> Vec<StreamRefusal> {
        self.sync_scene_inner(scene)
    }

    /// Whether nothing the driver waits for could change a later frame: no request waits
    /// that the next poll would start; every load that began has put its bundle into a
    /// frame or has ended, refused or failed; every hold the driver has answered `Ready`
    /// at its last look, with that table in a frame, or `Failed` by the answer the driver
    /// acts on, with that failure in one, so a widened set's table is waited for; every
    /// unload's records are kept, or dropped for a superseded diff; no caller's entry
    /// waits for an unload's records; and no background task of the driver's is in
    /// flight, a release among them.
    ///
    /// What [`StreamPace::Lockstep`] waits for before a step, and the first step of a
    /// world started from a save. It is not what a save point waits for, which is the
    /// unloads' diffs alone (`README.md`, "Streaming", *Saves*). It says nothing of a
    /// version the store has yet to load because its index changed: a hold answers
    /// `Ready` with the table it has until that load ends, and the driver cannot see one
    /// coming (*Determinism*). Nothing the scene's turn records is read here.
    #[must_use]
    pub fn settled(&self) -> bool {
        self.settled_inner()
    }

    /// The saved state of every region the world has not loaded: what a save point writes
    /// beside the loaded regions' exports. A region leaves it at
    /// [`accepted`](Self::accepted) and by no other call, and enters it when its unload's
    /// records are kept; a load in progress, a cancelled load, a bundle in a frame not
    /// yet stepped and a bundle the world refused leave it as it was. Never a loaded
    /// region.
    #[must_use]
    pub fn stored(&self) -> &BTreeMap<RegionId, StoredRegion> {
        &self.state.stored
    }

    /// The baseline `region` loaded over, while it is loaded.
    #[must_use]
    pub fn baseline(&self, region: RegionId) -> Option<&Arc<Baseline>> {
        self.state.loaded.get(&region).map(|loaded| &loaded.baseline)
    }

    /// The counts and gauges.
    #[must_use]
    pub fn stats(&self) -> StreamStats {
        StreamStats {
            resident: self.state.resident(),
            waiting_to_enter: self.state.waiting_to_enter(),
            ..self.state.stats
        }
    }
}

/// The end of a driver, on every path: a `Server` shut down, one lost to a failed step, a
/// test that returns. One detached background task, on the executor the driver was built
/// with, releases every hold the driver has: the names it holds, and those its tasks have
/// yet to return, each such task moved into that one and awaited there, the releases in
/// flight first, since a release dropped is cancelled at its await. The same task
/// drops the driver's tables and baselines and its `Arc` of the store, so nothing large
/// is dropped on the thread that drops the driver. The drop waits for nothing.
///
/// On an executor that has shut down the task is dropped where it is spawned and the
/// holds are not released: the store's own end, which the binary runs after its worlds,
/// frees what they kept.
impl Drop for Streamer {
    fn drop(&mut self) {
        let mut what = self.everything();
        what.tables.extend(std::mem::take(&mut self.scene.held).into_values());
        let stored = std::mem::take(&mut self.state.stored);
        let store = Arc::clone(&self.cooked.store);
        let releases = std::mem::take(&mut self.state.releases);
        let task = async move {
            driver::finish_releases(releases).await;
            let longest = driver::release_all(store, what).await;
            drop(stored);
            longest
        };
        self.executor.spawn(WorkerClass::Background, task).detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The store of a world with no cooked content answers a hold on a table as it answers
    /// one on a set: `NotFound` where the table names a version, for its lowest entry and
    /// as pinning the table says it, and `Ready` where it names none. `release` ends each,
    /// and `stats` counts them.
    #[test]
    fn a_hold_on_a_table_in_a_world_with_no_cooked_content_is_not_found_or_empty() {
        let world = CookedWorld::empty();
        let store: &dyn AssetResidency = &*world.store;
        let version = |bits| AssetVersion::from_bits(bits).expect("a version");
        let mut table = VersionTable::new();
        for id in ["one asset", "another"] {
            table.set(AssetId::from_name(id), version(7));
        }
        let (lowest, at) = table.iter().next().expect("two entries");
        let named = store.hold_table(&table, LoadPriority(0));
        let empty = store.hold_table(&VersionTable::new(), LoadPriority(0));
        assert_eq!(store.stats().holds, 2);

        let missing = AssetFailure { id: lowest, version: Some(at), kind: ErrorKind::NotFound };
        let answer = store.pinned(named).expect("a live hold");
        assert!(matches!(answer, Readiness::Failed(failure) if failure == missing), "{answer:?}");
        let pinned = PinnedTable::pin(store, &table);
        assert!(matches!(pinned, Readiness::Failed(failure) if failure == missing), "{pinned:?}");
        let answer = store.pinned(empty).and_then(Readiness::ready).expect("an empty table");
        assert!(answer.table().is_empty() && answer.handles().is_empty());

        // Holds that name two versions of one asset each answer for their own, whatever claim
        // is withdrawn and whichever is released.
        table.set(lowest, version(8));
        let other = store.hold_table(&table, LoadPriority(9));
        store.unload(lowest, at);
        store.release(named).expect("live");
        let missing = AssetFailure { version: Some(version(8)), ..missing };
        let answer = store.pinned(other).expect("a live hold");
        assert!(matches!(answer, Readiness::Failed(failure) if failure == missing), "{answer:?}");

        for hold in [other, empty] {
            store.release(hold).expect("live");
            assert!(store.pinned(hold).is_none(), "released");
            assert_eq!(store.release(hold).unwrap_err().kind(), ErrorKind::NotFound);
        }
        assert_eq!(store.stats().holds, 0);
    }

    fn urgency(priority: u32, distance: u32) -> RegionUrgency {
        RegionUrgency { priority, distance }
    }

    /// The mapping `README.md` states: the priority's nibble over the distance's, both
    /// capped, a pinned region at the top.
    #[test]
    fn a_load_priority_is_the_anchors_priority_over_the_nearness() {
        assert_eq!(load_priority(urgency(0, 0)), LoadPriority(0x0F));
        assert_eq!(load_priority(urgency(0, 3)), LoadPriority(0x0C));
        assert_eq!(load_priority(urgency(0, 15)), LoadPriority(0x00));
        assert_eq!(load_priority(urgency(0, 900)), LoadPriority(0x00));
        assert_eq!(load_priority(urgency(2, 1)), LoadPriority(0x2E));
        assert_eq!(load_priority(urgency(15, 0)), LoadPriority(0xFF));
        assert_eq!(load_priority(urgency(4000, 0)), LoadPriority(0xFF));
        assert_eq!(load_priority(RegionUrgency::PINNED), LoadPriority(0xFF));
    }

    /// Among priorities the byte can hold, a more urgent region never gets a lower
    /// priority and a higher anchor priority outranks any distance; a priority past the
    /// cap reads as the cap.
    #[test]
    fn a_load_priority_never_inverts_an_urgency() {
        let distances = [0, 1, 2, 14, 15, 16, u32::MAX];
        let mut all = Vec::new();
        for priority in [0, 1, 7, 14, 15] {
            for distance in distances {
                all.push(urgency(priority, distance));
            }
        }
        for a in &all {
            for b in &all {
                if a > b {
                    assert!(load_priority(*a) >= load_priority(*b), "{a:?} over {b:?}");
                }
            }
        }
        assert!(load_priority(urgency(1, 15)) > load_priority(urgency(0, 0)));
        for distance in distances {
            let capped = load_priority(urgency(15, distance));
            assert_eq!(load_priority(urgency(16, distance)), capped);
            assert_eq!(load_priority(urgency(u32::MAX, distance)), capped);
        }
    }
}
