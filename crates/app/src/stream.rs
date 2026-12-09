//! Region streaming over the asset store (architecture sections 9.7, 14 and 15.2; D175):
//! the cooked world a binary runs, the driver that answers a world's region requests from
//! the store's residency surface (D173), its budgets and refusals, the records of the
//! regions that are not loaded, and the entry through which a shown world's regions reach
//! and leave a GPU scene (D172).
//!
//! **Status: facade.** Every signature here is final and `README.md`, "Streaming", states
//! the rules. [`load_priority`] runs. Every other body is `todo!()` until the lane
//! `stream-impl`, which also makes the changes to this crate's older signatures that
//! `README.md` lists ("What `stream-impl` changes"): until then `Server` runs over
//! `Cooked` as it did, nothing in this crate calls into this module, and no test that
//! runs reaches a `todo!()`.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: the streaming driver is `todo!()` until `stream-impl` (D175), which \
              removes this with the last of them"
)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use lactose_asset_api::{
    AssetFailure, AssetHandle, AssetId, AssetKind, AssetResidency, ErasedLoader, LoadPriority,
    UntypedHandle, VersionTable,
};
use lactose_bundle::{Baseline, RegionLayout};
use lactose_core::{AllocTag, ErrorKind, Result};
use lactose_ecs::RegionId;
use lactose_persist::{EncodedSection, Migrations, RegionRecords, SchemaTable};
use lactose_sim::{RegionExport, RegionUrgency, ResidentAssets, TickInput};
use lactose_task::Executor;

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
        todo!("stream-impl: a cooked world of no region, over a store with nothing in it (D175)")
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
/// The collision mesh's loader may be registered only once `collision-impl` has written
/// its build (D174): it joins the list in whichever of that lane and `stream-impl` merges
/// second, with its line of the list's test.
#[must_use]
pub fn simulation_loaders() -> Vec<ErasedLoader> {
    todo!("stream-impl: the engine's loader list; the collision mesh's needs `collision-impl`")
}

/// The driver's own budgets (the milestone 3 plan, decision 5.14). The store's two, bytes
/// resident and bytes of loads in flight, are the store's (`lactose_asset_api::Budgets`),
/// set by the binary where it builds the store; their refusals reach the driver as a
/// hold's failure ([`StreamRefusal::Store`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct StreamBudget {
    /// The streaming budget's regions resident at once: the regions the driver holds
    /// anything of the store for, loading, loaded, or unloaded with their diff still
    /// running. A request past it waits, refused ([`StreamRefusal::Regions`]).
    pub regions: u32,
    /// A region's budget: the bytes of host memory one resident region may take under
    /// each tag, indexed by `AllocTag as usize`, its resident baseline counted
    /// (`AllocTag::Asset`). `u64::MAX` is no limit under that tag. Read only where
    /// [`StreamConfig::probe`] is `Some` ([`StreamRefusal::HostBytes`]).
    pub region_bytes: [u64; AllocTag::COUNT],
}

impl StreamBudget {
    /// No limit of either kind: what a world runs under until lane `budgets` gives the
    /// numbers from a file.
    pub const UNBOUNDED: Self =
        Self { regions: u32::MAX, region_bytes: [u64::MAX; AllocTag::COUNT] };
}

/// The live bytes the process's allocator charges to a tag: the binary's function over
/// its `TaggedAlloc` static (`TaggedAlloc::stats(tag).live`), which a library cannot name.
pub type HostProbe = fn(AllocTag) -> u64;

/// When a step waits for the driver.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum StreamPace {
    /// A step never waits, but the first step of a world started from a save, which waits
    /// under either pace (`README.md`, "Streaming", *A start from a save*): a region
    /// enters with the first tick that begins after its work is done. Which tick that is
    /// depends on the machine; the frames that result are the session's recorded input.
    /// What a binary runs.
    #[default]
    Free,
    /// A step does not begin until the driver is [`settled`](Streamer::settled): a region
    /// requested at the sync point of tick `T` enters with tick `T + 1` or is refused
    /// there, and an unload of tick `T` has its records kept before tick `T + 1` begins.
    /// The session is then a function of its inputs, whatever order the store's work ends
    /// in. What a SOUR session and a test run.
    Lockstep,
}

/// What the assembly decides for a world's streaming: `WorldConfig::stream`, once
/// `stream-impl` adds the field.
#[derive(Clone, Copy, Debug)]
pub struct StreamConfig {
    /// The driver's budgets.
    pub budget: StreamBudget,
    /// How the driver reads host memory, or `None`: the region budget is then not
    /// applied. A recorded session passes `None`, since the allocator's counters are no
    /// function of its inputs.
    pub probe: Option<HostProbe>,
    /// When a step waits for the driver.
    pub pace: StreamPace,
}

impl StreamConfig {
    /// No budget, no probe, [`StreamPace::Free`].
    pub const UNBOUNDED: Self =
        Self { budget: StreamBudget::UNBOUNDED, probe: None, pace: StreamPace::Free };
}

/// The store's priority for a region's holds, from the urgency the lifecycle reports for
/// it: the anchor's priority in the high four bits, capped at 15, and in the low four 15
/// less the distance in cells, floored at zero. A higher anchor priority outranks any
/// distance, the nearer of two regions of one priority loads first, and a pinned region
/// (`RegionUrgency::PINNED`) is `LoadPriority(255)`. A priority above 15 reads as 15 and
/// a distance above 15 as 15; among urgencies whose priority is at most 15 the result
/// never falls as the urgency rises. Decides only the order the store starts loads in:
/// the driver orders its own retries by the `RegionUrgency` itself.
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
    /// `PinnedTable::handles()`. A refusal is whole and is that region's alone.
    fn admit(&mut self, region: RegionId, assets: &[UntypedHandle]) -> Result<()>;

    /// Lets `region` go. `NotFound` for a region the scene does not hold.
    fn release(&mut self, region: RegionId) -> Result<()>;

    /// A count that changes whenever the object makes its scene anew, as after a lost
    /// device, and at no other time. The driver reads it at the start of each turn and
    /// admits every loaded region again when it has moved.
    fn epoch(&self) -> u64;
}

/// The saved state of a region that is not loaded, as the driver holds it.
#[derive(Clone, Debug)]
pub enum StoredRegion {
    /// Records the session made or read: the diff of an unload's export, or a section
    /// decoded and staged for a load that was then cancelled.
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

/// A request the driver could not meet, as a value: reported once from
/// [`Streamer::poll`] or [`Streamer::sync_scene`] when it arises, counted in
/// [`StreamStats`], logged once at `warn`. The request stands, and each variant says when
/// it is tried again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StreamRefusal {
    /// [`StreamBudget::regions`] is full. Tried again when the driver lets a region go.
    /// Of the requests that wait, the most urgent is tried first, then the lowest
    /// `RegionId`.
    Regions {
        /// The region that waits.
        region: RegionId,
        /// The budget.
        budget: u32,
    },
    /// Under `tag` the process holds more than the resident regions' budgets and one
    /// more: `live` less the driver's floor is past `limit`. Tried again when the driver
    /// lets a region go.
    HostBytes {
        /// The region that waits.
        region: RegionId,
        /// The first tag over, in `AllocTag::ALL`'s order.
        tag: AllocTag,
        /// What the probe read, less what it read when the driver was built.
        live: u64,
        /// `region_bytes[tag]` times the regions resident and one.
        limit: u64,
    },
    /// The store refused a load of the region's hold under one of its own budgets: the
    /// hold failed with `ResourceExhausted`. Tried again, with a new hold, when the
    /// driver lets a region go.
    Store {
        /// The region that waits.
        region: RegionId,
        /// The store's failure.
        failure: AssetFailure,
    },
    /// The scene refused the region's admission. The region is loaded and steps; its
    /// static instances are not drawn. Offered again in each turn, one refused region a
    /// turn, the most urgent first.
    Scene {
        /// The region not shown.
        region: RegionId,
        /// The kind of the scene's error: `ResourceExhausted` for a pool,
        /// `VersionMismatch` while an older region holds a shared asset at another
        /// version.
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
    /// does not decode, its records do not stage or do not bundle. Not tried again while
    /// the request stands; a `Cancel` and a new request try again.
    Load {
        /// The region that does not enter.
        region: RegionId,
        /// The error's kind.
        kind: ErrorKind,
    },
}

/// The driver's counts and gauges, for `measure-m3`, `budgets` and the tests that provoke
/// each refusal. Counts are of the driver's life and never fall.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct StreamStats {
    /// Regions resident now: what [`StreamBudget::regions`] is compared with.
    pub resident: u32,
    /// The highest `resident` so far.
    pub resident_peak: u32,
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
    /// Admissions of a region the scene held at an older table: a release and an admit in
    /// one turn, for a widened set or a later table. A scene made anew holds nothing,
    /// so its admissions are counted in `admitted` alone.
    pub readmitted: u64,
    /// Records a rebase dropped, summed (`StagedRegion::dropped`).
    pub dropped_records: u64,
    /// Sections whose saved table was not the table the store resolved.
    pub tables_moved: u64,
    /// Calls of `AssetResidency::pinned` (verification, the row on its cost).
    pub looks: u64,
    /// The longest `AssetResidency::hold` a background task of the driver's ran.
    pub hold_longest: Duration,
    /// The longest `AssetResidency::release`.
    pub release_longest: Duration,
}

/// What one [`Streamer::poll`] did.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct StreamFrame {
    /// The regions whose bundle this poll put into the frame, ascending.
    pub entered: Vec<RegionId>,
    /// The refusals that arose since the last poll, in ascending region order.
    pub refusals: Vec<StreamRefusal>,
}

/// The streaming driver of one server world: it answers the lifecycle's requests from the
/// store, keeps the records of every region that is not loaded, and offers each loaded
/// region to a scene. `Server` owns one from `stream-impl` on, in place of `Cooked`, its
/// baselines and its store; it is public so that its rules are tested on it.
///
/// **Ownership.** One owner, the task that drives the frame; every method takes `&mut
/// self` or `&self` from that task and none blocks or waits. The driver holds, by
/// `RegionId`: each region's two holds as `HoldId` values, never keys and never saved;
/// the baseline, the staged records and the pinned table of each region it loads; the
/// join handle of each background task it started. Steps of the store (`hold`, `release`)
/// and pure work (`EncodedSection::decode`, `Loader::stage`, `Loader::bundle`,
/// `RegionRecords::from_export`) run on `WorkerClass::Background` tasks and come back
/// through their join handles, which [`poll`](Self::poll) looks at and never awaits.
/// Lookups (`generation`, `pinned`) are made from the owner's thread and never wait
/// (D173). What is shared between threads is immutable or the store's own: the
/// `Arc<dyn AssetResidency>`, `Arc<Baseline>`, `Arc<RegionRecords>`,
/// `Arc<EncodedSection>`, `Arc<SchemaTable>`, `Arc<Migrations>` and the layout's handle.
/// The driver has no lock, no atomic and no channel of its own.
pub struct Streamer {
    cooked: CookedWorld,
    config: StreamConfig,
}

impl Streamer {
    /// A driver over `cooked` for a world of `schemas` and `migrations`, holding `stored`
    /// as the saved state of the regions not loaded (a `SavedWorld`'s regions, or none).
    /// Samples `config.probe` once for the floor the region budget is measured from. It
    /// makes no call on the store.
    #[must_use]
    pub fn new(
        cooked: CookedWorld,
        schemas: Arc<SchemaTable>,
        migrations: Arc<Migrations>,
        config: StreamConfig,
        stored: BTreeMap<RegionId, StoredRegion>,
    ) -> Self {
        todo!("stream-impl: the streaming driver (D175)")
    }

    /// Answers `RegionRequest::Load { region }`: the region is wanted at `urgency`
    /// (`RegionLifecycle::urgency`, or `RegionUrgency::PINNED` for a region a start
    /// queues). Under the budgets, starts the region's load: a hold on its baseline alone
    /// (`RegionBaseline::id` of the layout's hash for it) at [`load_priority`], taken on
    /// a background task. A region already wanted is left as it is.
    pub fn request(&mut self, executor: &Executor, region: RegionId, urgency: RegionUrgency) {
        todo!("stream-impl: a region's request (D175)")
    }

    /// Tells the driver the urgency of a region it is loading has changed. Where
    /// [`load_priority`] of it is higher than the one its holds were taken at, the driver
    /// takes a second hold at the new priority and releases the first (D173, "a method
    /// that changes a hold's priority"); a lower one changes nothing.
    pub fn urgency(&mut self, executor: &Executor, region: RegionId, urgency: RegionUrgency) {
        todo!("stream-impl: a load's priority follows its anchor (D175)")
    }

    /// Answers `RegionRequest::Cancel { region }`: the request is withdrawn, the region's
    /// holds are released on a background task, and what the load had staged from a
    /// section is kept as [`StoredRegion::Records`]. A bundle already put into a frame is
    /// the world's to refuse.
    pub fn cancel(&mut self, executor: &Executor, region: RegionId) {
        todo!("stream-impl: a cancelled request releases its holds (D175)")
    }

    /// Before each step, on the task that drives the frame: takes what the driver's
    /// background tasks finished, reads the store's generation and looks at each hold
    /// that is owed a look (`AssetResidency::pinned`: once when the hold's name is taken,
    /// once for each move of the generation, never otherwise), moves each region's load
    /// on, and fills `input`:
    ///
    /// - `loaded` gains the bundle of every region whose load is whole: its baseline, its
    ///   staged records and its pinned table (`RegionBundle::assets` is `Some`: a region
    ///   never enters without the table of its set);
    /// - an entry of `loaded` the caller put there for a region the driver stores is
    ///   replaced by the stored state, the entry lending its mode, its baseline and its
    ///   table (`README.md`, "Saves and loads");
    /// - `assets` gains a loaded region's later table, when its hold comes to read
    ///   another: a widened set, or a version the store published since;
    /// - `failures` gains each distinct failure of a hold once.
    ///
    /// Regions are worked in ascending `RegionId` order, so what a poll leaves in `input`
    /// is a function of which work had ended, never of the order it ended in. Fails only
    /// where an unload's diff failed: that region's saved state is lost, and the caller
    /// ends the world as `Server::step` does today.
    pub fn poll(&mut self, executor: &Executor, input: &mut TickInput) -> Result<StreamFrame> {
        todo!("stream-impl: the driver's poll (D175)")
    }

    /// After a step, for a bundle of the caller's own that the sync point accepted (a
    /// `Directed` frame's entry for a region the driver did not store): records the
    /// baseline the region loaded over, which its unload diffs against. The driver holds
    /// nothing of the store for such a region.
    pub fn accepted(&mut self, region: RegionId, baseline: Arc<Baseline>) {
        todo!("stream-impl: a caller's bundle, recorded for its unload (D175)")
    }

    /// After a step, for each export the lifecycle made (an unload, under either
    /// control): the save's code path. Starts `RegionRecords::from_export` on a
    /// background task against the baseline the region loaded over, which the driver
    /// still holds; when the records are kept ([`StoredRegion::Records`], with the table
    /// the region had), and only then, releases the region's holds. Until they are kept
    /// the region is not [`settled`](Self::settled), a request for it waits, and a save
    /// point waits, so every reader of the region's records sees the export of one tick.
    pub fn unloaded(&mut self, executor: &Executor, export: RegionExport) {
        todo!("stream-impl: an unload is the save's diff (D175)")
    }

    /// After a step, for each `RegionLifecycle::take_resident_assets` entry: the region's
    /// set gains the assets a resident names beyond its table. The driver takes a second
    /// hold on the widened set and releases the first; when it is pinned, the region's
    /// table is replaced through `TickInput::assets` and the scene is given the region
    /// again.
    pub fn widen(&mut self, executor: &Executor, residents: ResidentAssets) {
        todo!("stream-impl: a region's set widens for a resident (D175)")
    }

    /// The scene's turn, once in each frame of a shown world that draws, while the task
    /// that drives the frame owns the render side and a region is open (`README.md`,
    /// "Streaming", *The scene*): releases from `scene` every region that is no
    /// longer loaded, then admits, most urgent first, every loaded region whose pinned
    /// table the scene has not been given, with `PinnedTable::handles()`. A region the
    /// scene holds at an older table is released and admitted in this one call, so no
    /// frame is prepared between the two; if the admission is refused the region is
    /// admitted again with the table it had. A scene whose [`epoch`](RegionScene::epoch)
    /// has moved is given every loaded region again. Returns the refusals that arose.
    /// Makes no call on the store and starts no task.
    pub fn sync_scene(&mut self, scene: &mut dyn RegionScene) -> Vec<StreamRefusal> {
        todo!("stream-impl: a region's arrival and departure reach the scene (D175)")
    }

    /// Whether nothing the driver waits for could change a later frame: every request has
    /// entered a frame or stands refused or failed; every hold the driver has answered
    /// `Ready` at its last look, with that table in a frame, or `Failed`, with that
    /// failure in one, so a widened set and a version the store is still loading are
    /// waited for; every unload's records are kept; and no background task of the
    /// driver's is in flight. What [`StreamPace::Lockstep`] waits for before a step, and
    /// a save point before it reads [`stored`](Self::stored).
    #[must_use]
    pub fn settled(&self) -> bool {
        todo!("stream-impl: whether the driver is settled (D175)")
    }

    /// The saved state of every region that is not loaded: what a save point writes
    /// beside the loaded regions' exports. Never a loaded region.
    #[must_use]
    pub fn stored(&self) -> &BTreeMap<RegionId, StoredRegion> {
        todo!("stream-impl: the regions not loaded (D175)")
    }

    /// The baseline `region` loaded over, while it is loaded.
    #[must_use]
    pub fn baseline(&self, region: RegionId) -> Option<&Arc<Baseline>> {
        todo!("stream-impl: a loaded region's baseline (D175)")
    }

    /// The counts and gauges.
    #[must_use]
    pub fn stats(&self) -> StreamStats {
        todo!("stream-impl: the driver's counts (D175)")
    }

    /// Ends the driver: releases every hold it has, the ones whose names its tasks have
    /// yet to return among them, in one detached background task. The store is the
    /// binary's to shut down after its worlds.
    pub fn shutdown(self, executor: &Executor) {
        todo!("stream-impl: the driver's holds released at the end (D175)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
