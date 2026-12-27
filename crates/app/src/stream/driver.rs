//! The driver's state and its poll (`README.md`, "Streaming"): a region's load, its holds
//! and looks, the budgets and the store's retries, an unload's diff and the releases.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use lactose_asset::RegionBaseline;
use lactose_asset_api::{
    AssetFailure, AssetId, AssetKind, AssetResidency, AssetSet, HoldId, LoadPriority, PinnedTable,
    Readiness, VersionTable,
};
use lactose_bundle::{Baseline, LayoutEntry};
use lactose_core::{AllocTag, Error, ErrorKind, Result, Tick};
use lactose_ecs::{RegionId, RegionMode};
use lactose_persist::{Loader, RegionRecords, StagedRegion};
use lactose_sim::{RegionBundle, RegionExport, RegionUrgency, ResidentAssets, TickInput};
use lactose_task::{Task, WorkerClass};
use tracing::{info, warn};

use super::{
    StoredRegion, StreamFrame, StreamPace, StreamRefusal, StreamStats, Streamer, load_priority,
};
use crate::policy::LOG_TARGET;

/// A try's number: a region's load from its first hold's task, or a loaded region's
/// widening from its first wider hold's task (*A refused try's part charge*).
pub(super) type TryId = u64;

/// A hold's task: the one `hold` call, and how long it took.
type HoldTask = Task<(HoldId, Duration)>;

/// Everything the driver keeps of a region's load, a loaded region or an unload, that goes
/// to the task that releases: the names, the hold tasks that may return one, and the large
/// content that task drops after its last release.
#[derive(Default)]
pub(super) struct Releasing {
    pub(super) names: Vec<HoldId>,
    pub(super) tasks: Vec<HoldTask>,
    pub(super) tables: Vec<PinnedTable>,
    pub(super) baselines: Vec<Arc<Baseline>>,
    pub(super) bundles: Vec<RegionBundle>,
}

impl Releasing {
    fn hold(&mut self, hold: Hold) {
        self.names.push(hold.id);
    }

    fn taking(&mut self, taking: Taking) {
        self.tasks.push(taking.task);
    }

    fn is_empty(&self) -> bool {
        self.names.is_empty() && self.tasks.is_empty()
    }
}

/// A hold whose name the driver has.
pub(super) struct Hold {
    pub(super) id: HoldId,
    pub(super) set: AssetSet,
    pub(super) priority: LoadPriority,
    /// The generation read in step 1 of the poll of its last look; `None` before its first.
    looked: Option<u64>,
    /// Whether its last look gave an answer the driver acted on: `Ready`, or a `Failed`
    /// that passed the rule of *Failures*.
    answered: bool,
    /// The poll that started its task.
    started: u64,
}

/// What a hold's task is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Purpose {
    /// A load's hold on its baseline alone, or one taking its place at a higher priority.
    Baseline,
    /// A load's hold on its set, or one taking its place at a higher priority.
    Set,
    /// A loaded region's wider hold.
    Wider,
}

/// A region's one hold task in flight.
pub(super) struct Taking {
    task: HoldTask,
    set: AssetSet,
    priority: LoadPriority,
    purpose: Purpose,
    started: u64,
}

/// Where a load stands.
enum Step {
    /// Waiting for its baseline's hold to answer.
    Baseline,
    /// Its records decoded and staged on a background task.
    Stage(Task<Result<Staged>>),
    /// Waiting for its set's hold to answer.
    Set,
    /// Its bundle built on a background task.
    Bundle(Task<Result<RegionBundle>>),
    /// Its bundle built and kept here until a poll puts it into a frame (*What a step takes
    /// in*).
    Kept(RegionBundle),
    /// Its bundle in a frame, which the caller's `accepted` or `refused` ends.
    InFrame,
}

impl Step {
    fn name(&self) -> &'static str {
        match self {
            Self::Baseline => "its baseline's hold",
            Self::Stage(_) => "the stage of its records",
            Self::Set => "its set's hold",
            Self::Bundle(_) => "its bundle",
            Self::Kept(_) => "a step to enter with",
            Self::InFrame => "the sync point",
        }
    }
}

/// What a load's stage gives back.
struct Staged {
    staged: StagedRegion,
    /// The table the region's section was saved with, for `tables_moved`.
    saved: Option<VersionTable>,
}

/// A region's load, from the poll that started it to the world's answer.
pub(super) struct Load {
    entry: LayoutEntry,
    urgency: RegionUrgency,
    step: Step,
    baseline_hold: Option<Hold>,
    set_hold: Option<Hold>,
    taking: Option<Taking>,
    baseline: Option<Arc<Baseline>>,
    staged: Option<Staged>,
    table: Option<PinnedTable>,
    try_id: TryId,
    /// The last poll that took back a release that counts, another region's.
    let_go: Option<u64>,
}

/// A region the world loaded.
pub(super) struct Loaded {
    pub(super) baseline: Arc<Baseline>,
    pub(super) urgency: RegionUrgency,
    /// What the driver holds of the store for it; `None` for a caller's bundle.
    pub(super) held: Option<Held>,
}

/// A loaded region's holds and its current table.
pub(super) struct Held {
    own: Hold,
    /// The current table: the one it entered with, or the latest later table.
    pub(super) table: PinnedTable,
    wider: Option<Hold>,
    taking: Option<Taking>,
    /// The set the region wants: its own hold's, and every widening's since.
    wanted: AssetSet,
    /// The widening's try, while one is open.
    widening: Option<TryId>,
}

/// A request that stands.
pub(super) struct Request {
    pub(super) urgency: RegionUrgency,
    /// Refused for good, or its load ended: not tried again while the request stands.
    ended: bool,
    /// The store refused its last try for memory.
    store: Option<StoreWait>,
}

/// A request whose last try the store refused (*Budgets*, *When a refused request is
/// tried again*).
struct StoreWait {
    try_id: TryId,
    /// The release of its own holds is taken back.
    released: bool,
    /// A release that counts was taken back in the poll that started the refused hold's
    /// task, or later.
    let_go: bool,
    /// The other regions' tries its last try overlapped, once its own release is back.
    overlapped: Option<BTreeSet<TryId>>,
    /// The poll at which it came to be owed a try.
    owed: Option<u64>,
}

/// A try, while what it says can still matter (*A refused try's part charge*).
struct Try {
    region: RegionId,
    /// `Some(true)` for a try the store refused for memory, `Some(false)` for one that
    /// ended otherwise or entered.
    refused: Option<bool>,
    /// The release of its holds is taken back.
    released: bool,
    /// The other tries it overlapped.
    overlaps: BTreeSet<TryId>,
}

/// An unload's diff.
pub(super) struct Diff {
    task: Task<Result<RegionRecords>>,
    table: Option<VersionTable>,
    superseded: bool,
    release: Releasing,
}

/// A release in flight. A region's are taken back in the order they started, whatever the
/// order they reach the store in: a load's first hold is released by a task of its own when
/// its second takes its place, so what the last of a region's releases says, that its try is
/// over or that it can have lowered the charge, stands only once every one before it is back.
pub(super) struct Release {
    region: RegionId,
    task: Task<Duration>,
    /// Whether it can have lowered the store's charge (*Budgets*).
    counts: bool,
    try_id: Option<TryId>,
}

/// The key a refusal is reported again under when it changes: its variant, its tag and
/// its kind.
type RefusalKey = (u8, Option<AllocTag>, Option<ErrorKind>);

fn key_of(refusal: &StreamRefusal) -> RefusalKey {
    match *refusal {
        StreamRefusal::Regions { .. } => (0, None, None),
        StreamRefusal::HostBytes { tag, .. } => (1, Some(tag), None),
        StreamRefusal::Store { failure, .. } => (2, None, Some(failure.kind)),
        StreamRefusal::Scene { kind, .. } => (3, None, Some(kind)),
        StreamRefusal::Loader { .. } => (4, None, None),
        StreamRefusal::Load { kind, .. } => (5, None, Some(kind)),
    }
}

/// A failure as a key that orders: what a region reports once.
type FailureKey = (AssetId, u64, u8);

fn failure_key(failure: &AssetFailure) -> FailureKey {
    let version = failure.version.map_or(0, lactose_asset_api::AssetVersion::to_bits);
    (failure.id, version, failure.kind.to_u8())
}

/// The driver's state: everything but the executor, the cooked world and the config.
pub(super) struct State {
    pub(super) requests: BTreeMap<RegionId, Request>,
    pub(super) loads: BTreeMap<RegionId, Load>,
    pub(super) loaded: BTreeMap<RegionId, Loaded>,
    pub(super) diffs: BTreeMap<RegionId, Vec<Diff>>,
    pub(super) releases: Vec<Release>,
    pub(super) stored: BTreeMap<RegionId, StoredRegion>,
    /// Callers' entries waiting for an unload's records.
    pub(super) waiting: BTreeMap<RegionId, RegionBundle>,
    /// Regions whose entry in the frame is a replacement the driver built.
    replacing: BTreeSet<RegionId>,
    /// The last `assets` entry the driver made for each region, and the tables it replaced
    /// that the world may still hold.
    made: BTreeMap<RegionId, VersionTable>,
    pub(super) replaced: BTreeMap<RegionId, Vec<PinnedTable>>,
    /// Large content to drop on a background task at the next poll.
    pub(super) dropping: Vec<PinnedTable>,
    /// The refusal each region last reported.
    reported: BTreeMap<RegionId, RefusalKey>,
    /// The failures each region reported while it stayed wanted or loaded.
    failures: BTreeMap<RegionId, BTreeSet<FailureKey>>,
    tries: BTreeMap<TryId, Try>,
    next_try: TryId,
    /// The owed try in flight.
    owed_try: Option<TryId>,
    /// An unload's diff that could not start: the region had no recorded baseline.
    lost: Vec<(RegionId, Error)>,
    pub(super) polls: u64,
    pub(super) stats: StreamStats,
    /// The probe's reading at the driver's build, by tag.
    pub(super) floor: [u64; AllocTag::COUNT],
    /// `ResidencyStats::refused_resident` at the driver's build.
    pub(super) refused_base: u64,
    /// The mode the driver's own bundles load in.
    pub(super) mode: RegionMode,
    /// The waker a `Lockstep` wait races its timer with.
    waker: Option<Waker>,
    /// Inside a server's wait, the tick its step runs: a field of the log line of a
    /// caller's entry replaced by the saved state.
    stepping: Option<Tick>,
    /// The kinds `simulation_loaders` names.
    pub(super) kinds: Vec<AssetKind>,
}

impl State {
    pub(super) fn new(kinds: Vec<AssetKind>) -> Self {
        Self {
            requests: BTreeMap::new(),
            loads: BTreeMap::new(),
            loaded: BTreeMap::new(),
            diffs: BTreeMap::new(),
            releases: Vec::new(),
            stored: BTreeMap::new(),
            waiting: BTreeMap::new(),
            replacing: BTreeSet::new(),
            made: BTreeMap::new(),
            replaced: BTreeMap::new(),
            dropping: Vec::new(),
            reported: BTreeMap::new(),
            failures: BTreeMap::new(),
            tries: BTreeMap::new(),
            next_try: 0,
            owed_try: None,
            lost: Vec::new(),
            polls: 0,
            stats: StreamStats::default(),
            floor: [0; AllocTag::COUNT],
            refused_base: 0,
            mode: RegionMode::Frozen,
            waker: None,
            stepping: None,
            kinds,
        }
    }

    /// The regions resident now: those the driver holds anything of the store for.
    pub(super) fn resident(&self) -> u32 {
        let mut regions: BTreeSet<RegionId> = self.loads.keys().copied().collect();
        regions.extend(self.loaded.iter().filter(|(_, l)| l.held.is_some()).map(|(&r, _)| r));
        regions.extend(
            self.diffs
                .iter()
                .filter(|(_, diffs)| diffs.iter().any(|diff| !diff.release.is_empty()))
                .map(|(&r, _)| r),
        );
        u32::try_from(regions.len()).unwrap_or(u32::MAX)
    }

    /// The regions whose bundle is built and in no frame yet.
    pub(super) fn waiting_to_enter(&self) -> u32 {
        let kept = self.loads.values().filter(|load| matches!(load.step, Step::Kept(_))).count();
        u32::try_from(kept).unwrap_or(u32::MAX)
    }

    /// Whether a diff of `region` that no `accepted` superseded is running.
    fn diffing(&self, region: RegionId) -> bool {
        self.diffs.get(&region).is_some_and(|diffs| diffs.iter().any(|diff| !diff.superseded))
    }

    /// Whether the entry for `region` in a frame is one the driver put there.
    fn ours(&self, region: RegionId) -> bool {
        self.replacing.contains(&region)
            || self.loads.get(&region).is_some_and(|load| matches!(load.step, Step::InFrame))
    }

    fn begin_try(&mut self, region: RegionId) -> TryId {
        let id = self.next_try;
        self.next_try += 1;
        let mut overlaps = BTreeSet::new();
        for (&other, entry) in &mut self.tries {
            if entry.region != region && !entry.released {
                entry.overlaps.insert(id);
                overlaps.insert(other);
            }
        }
        self.tries.insert(id, Try { region, refused: None, released: false, overlaps });
        id
    }

    /// The try `id` ended as `refused` says; one the store did not refuse for memory
    /// matters to no one any more.
    fn end_try(&mut self, id: TryId, refused: bool) {
        if refused {
            if let Some(entry) = self.tries.get_mut(&id) {
                entry.refused = Some(true);
            }
        } else {
            self.tries.remove(&id);
        }
    }

    /// Whether `failure` is new for `region`, recording it.
    fn first_failure(&mut self, region: RegionId, failure: &AssetFailure) -> bool {
        self.failures.entry(region).or_default().insert(failure_key(failure))
    }

    /// Reports `refusal` for its region unless it was the last one reported there.
    fn report(&mut self, frame: &mut StreamFrame, refusal: StreamRefusal) {
        let region = region_of(&refusal);
        let key = key_of(&refusal);
        if self.reported.insert(region, key) == Some(key) {
            return;
        }
        count(&mut self.stats, &refusal);
        warn!(target: LOG_TARGET, region = region.0, ?refusal, "a region's request is refused");
        frame.refusals.push(refusal);
    }

    /// Forgets what `region` reported, once it is neither wanted nor loaded.
    fn forget(&mut self, region: RegionId) {
        if !self.requests.contains_key(&region) && !self.loaded.contains_key(&region) {
            self.reported.remove(&region);
            self.failures.remove(&region);
        }
    }
}

/// The region a refusal names.
pub(super) fn region_of(refusal: &StreamRefusal) -> RegionId {
    match *refusal {
        StreamRefusal::Regions { region, .. }
        | StreamRefusal::HostBytes { region, .. }
        | StreamRefusal::Store { region, .. }
        | StreamRefusal::Scene { region, .. }
        | StreamRefusal::Loader { region, .. }
        | StreamRefusal::Load { region, .. } => region,
    }
}

/// Counts a refusal reported.
pub(super) fn count(stats: &mut StreamStats, refusal: &StreamRefusal) {
    let counter = match refusal {
        StreamRefusal::Regions { .. } => &mut stats.refused_regions,
        StreamRefusal::HostBytes { .. } => &mut stats.refused_host_bytes,
        StreamRefusal::Store { .. } => &mut stats.refused_store,
        StreamRefusal::Scene { .. } => &mut stats.refused_scene,
        StreamRefusal::Loader { .. } => &mut stats.refused_loader,
        StreamRefusal::Load { .. } => &mut stats.refused_load,
    };
    *counter += 1;
}

/// What a look acts on.
enum Look {
    Pending,
    Ready(PinnedTable),
    Failed(AssetFailure),
}

/// Looks at `hold` (*Looks*, *Failures*): `pinned`, and on `Failed` each asset's `newest`
/// and then a second `pinned`, whose answer is the one acted on.
fn look(store: &dyn AssetResidency, stats: &mut StreamStats, hold: &mut Hold, now: u64) -> Look {
    hold.looked = Some(now);
    stats.looks += 1;
    let set = &hold.set;
    let answer = |answer: Option<Readiness<PinnedTable>>| match answer {
        Some(Readiness::Ready(table)) => Look::Ready(table),
        Some(Readiness::Pending) => Look::Pending,
        Some(Readiness::Failed(failure)) => Look::Failed(failure),
        // A store that does not know a hold it gave: nothing of it can load.
        None => Look::Failed(AssetFailure {
            id: set.iter().next().unwrap_or(AssetId::NONE),
            version: None,
            kind: ErrorKind::NotFound,
        }),
    };
    let looked = match answer(store.pinned(hold.id)) {
        Look::Failed(_) => {
            if set.iter().any(|id| matches!(store.newest(id), Readiness::Pending)) {
                Look::Pending
            } else {
                stats.looks += 1;
                answer(store.pinned(hold.id))
            }
        }
        other => other,
    };
    hold.answered = !matches!(looked, Look::Pending);
    looked
}

/// Polls `task` once, with `waker`.
fn ready<T>(task: &mut Task<T>, waker: &Waker) -> Option<Result<T>> {
    match Pin::new(task).poll(&mut Context::from_waker(waker)) {
        Poll::Ready(output) => Some(output),
        Poll::Pending => None,
    }
}

/// *Order*: the greater urgency first, then the lower `RegionId`.
pub(super) fn order(
    a: &(RegionUrgency, RegionId),
    b: &(RegionUrgency, RegionId),
) -> core::cmp::Ordering {
    b.0.cmp(&a.0).then(a.1.cmp(&b.1))
}

impl Streamer {
    fn store(&self) -> &Arc<dyn AssetResidency> {
        &self.cooked.store
    }

    /// Starts a hold task on `set` at `priority`.
    fn take_hold(&self, set: AssetSet, priority: LoadPriority, purpose: Purpose) -> Taking {
        let store = Arc::clone(self.store());
        let held = set.clone();
        let task = self.executor.spawn(WorkerClass::Background, async move {
            let started = Instant::now();
            let hold = store.hold(&held, priority);
            (hold, started.elapsed())
        });
        self.spawned();
        Taking { task, set, priority, purpose, started: self.state.polls }
    }

    /// After a task the driver polls is spawned. Its end wakes no one until a poll has
    /// polled it once with the wait's waker, so the poll's waker is woken now: the wait
    /// polls again at once rather than at its timer (*The wait's race*). Outside a poll
    /// the waker is a no-op, and the next poll polls the task.
    fn spawned(&self) {
        self.waker().wake_by_ref();
    }

    /// Hands `what` to a task that releases it.
    fn release(&mut self, region: RegionId, what: Releasing, counts: bool, try_id: Option<TryId>) {
        if what.is_empty() && try_id.is_none() {
            self.state.dropping.extend(what.tables);
            if !what.baselines.is_empty() || !what.bundles.is_empty() {
                let content = (what.bundles, what.baselines);
                let task = async move { drop(content) };
                self.executor.spawn(WorkerClass::Background, task).detach();
            }
            return;
        }
        let task = spawn_release(&self.executor, Arc::clone(self.store()), what);
        self.state.releases.push(Release { region, task, counts, try_id });
        self.spawned();
    }

    /// The poll, with the waker its tasks are polled with, whether it is a wait's and, in a
    /// server's step, the tick of that step.
    pub(crate) fn poll_with(
        &mut self,
        input: &mut TickInput,
        waker: &Waker,
        waits: bool,
        stepping: Option<Tick>,
    ) -> Result<StreamFrame> {
        self.state.waker = Some(waker.clone());
        self.state.stepping = stepping;
        let result = self.poll_inner(input, waits);
        self.state.waker = None;
        self.state.stepping = None;
        result
    }

    fn poll_inner(&mut self, input: &mut TickInput, waits: bool) -> Result<StreamFrame> {
        self.state.polls += 1;
        // Step 1: the generation, before any look.
        let now = self.store().generation();
        let mut frame = StreamFrame::default();
        self.drop_replaced(input);
        self.callers(input, &mut frame);
        // Step 2: the starts.
        self.starts(&mut frame);
        // Step 3: the regions, ascending.
        let mut regions: BTreeSet<RegionId> = self.state.loads.keys().copied().collect();
        regions.extend(self.state.loaded.keys().copied());
        regions.extend(self.state.diffs.keys().copied());
        regions.extend(self.state.waiting.keys().copied());
        regions.extend(self.state.releases.iter().map(|release| release.region));
        let mut lost = std::mem::take(&mut self.state.lost);
        for region in regions {
            self.releases_of(region);
            if let Some(error) = self.diffs_of(region) {
                lost.push((region, error));
            }
            self.load_of(region, now, input, &mut frame);
            self.loaded_of(region, now, input);
            self.waiting_of(region, input, &mut frame);
        }
        // Step 4: the bundles this frame takes in.
        self.enter(waits, input, &mut frame);
        self.owed();
        self.prune();
        let dropping = std::mem::take(&mut self.state.dropping);
        if !dropping.is_empty() {
            self.executor.spawn(WorkerClass::Background, async move { drop(dropping) }).detach();
        }
        let resident = self.state.resident();
        self.state.stats.resident_peak = self.state.stats.resident_peak.max(resident);
        frame.entered.sort_unstable();
        frame.refusals.sort_by_key(region_of);
        if let Some((region, error)) = lost.into_iter().next() {
            warn!(target: LOG_TARGET, region = region.0, %error, "an unload's diff failed");
            return Err(error);
        }
        Ok(frame)
    }

    fn waker(&self) -> Waker {
        self.state.waker.clone().unwrap_or_else(|| Waker::noop().clone())
    }

    /// Moves into a background task each replaced table whose region's `assets` entry
    /// has left the frame.
    fn drop_replaced(&mut self, input: &TickInput) {
        let state = &mut self.state;
        let gone: Vec<RegionId> = state
            .made
            .iter()
            .filter(|&(region, made)| {
                input.assets.get(region).map(PinnedTable::table) != Some(made)
            })
            .map(|(&region, _)| region)
            .collect();
        for region in gone {
            state.made.remove(&region);
        }
        let free: Vec<RegionId> =
            state.replaced.keys().filter(|r| !state.made.contains_key(r)).copied().collect();
        for region in free {
            if let Some(tables) = state.replaced.remove(&region) {
                state.dropping.extend(tables);
            }
        }
    }

    /// A caller's entries (*A caller's bundles*).
    fn callers(&mut self, input: &mut TickInput, frame: &mut StreamFrame) {
        let callers: Vec<RegionId> =
            input.loaded.keys().copied().filter(|&region| !self.state.ours(region)).collect();
        for region in callers {
            // The caller's bundle is the one the frame carries: a request of the driver's
            // own, started or waiting, is withdrawn as `cancel` withdraws it.
            if self.state.requests.remove(&region).is_some()
                || self.state.loads.contains_key(&region)
            {
                self.end_load(region, None, None, frame);
                self.state.forget(region);
            }
            if self.state.diffing(region) {
                if let Some(entry) = input.loaded.remove(&region) {
                    self.state.waiting.insert(region, entry);
                }
                continue;
            }
            if self.state.stored.contains_key(&region) {
                let Some(entry) = input.loaded.remove(&region) else { continue };
                self.replace_entry(region, entry, input, frame);
            }
        }
    }

    /// Builds the replacement of a caller's entry for stored `region`, on this thread.
    fn replace_entry(
        &mut self,
        region: RegionId,
        entry: RegionBundle,
        input: &mut TickInput,
        frame: &mut StreamFrame,
    ) {
        let Some(stored) = self.state.stored.get(&region) else {
            input.loaded.insert(region, entry);
            return;
        };
        info!(
            target: LOG_TARGET,
            region = region.0,
            tick = self.state.stepping.map(|tick| tick.0),
            "a frame's bundle for a saved region loads the saved state"
        );
        let built = (|| {
            let records = match stored {
                StoredRegion::Records { records, .. } => (**records).clone(),
                StoredRegion::Section(section) => section.decode()?.records,
            };
            if records.region != region {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!(
                        "the records stored for region {} are region {}'s",
                        region.0, records.region.0
                    ),
                ));
            }
            let loader = Loader::new(&self.schemas, &self.migrations);
            let staged = loader.stage(&records, &entry.baseline)?;
            let dropped = staged.dropped.len();
            let bundle =
                loader.bundle(&staged.records, entry.baseline, entry.mode, entry.assets)?;
            Ok::<_, Error>((bundle, dropped))
        })();
        match built {
            Ok((bundle, dropped)) => {
                self.dropped(region, dropped);
                input.loaded.insert(region, bundle);
                self.state.replacing.insert(region);
            }
            Err(error) => {
                warn!(
                    target: LOG_TARGET,
                    region = region.0,
                    %error,
                    "a stored region's state cannot be built for a frame's bundle"
                );
                let refusal = StreamRefusal::Load { region, kind: error.kind() };
                count(&mut self.state.stats, &refusal);
                frame.refusals.push(refusal);
            }
        }
    }

    fn dropped(&mut self, region: RegionId, dropped: usize) {
        if dropped > 0 {
            warn!(target: LOG_TARGET, region = region.0, dropped, "a rebase dropped records");
            self.state.stats.dropped_records += dropped as u64;
        }
    }

    /// Whether `region`'s waiting request may start at this poll, budgets aside.
    fn eligible(&self, region: RegionId, owed_pick: Option<RegionId>) -> bool {
        let Some(request) = self.state.requests.get(&region) else { return false };
        if request.ended
            || self.state.loads.contains_key(&region)
            || self.state.loaded.contains_key(&region)
            || self.state.diffing(region)
        {
            return false;
        }
        match &request.store {
            None => true,
            Some(wait) => (wait.released && wait.let_go) || owed_pick == Some(region),
        }
    }

    /// The requests that wait, in *Order*, and the owed one whose try may start.
    fn candidates(&self) -> (Vec<RegionId>, Option<RegionId>) {
        let mut waiting: Vec<(RegionUrgency, RegionId)> = self
            .state
            .requests
            .iter()
            .filter(|(_, request)| !request.ended)
            .map(|(&region, request)| (request.urgency, region))
            .collect();
        waiting.sort_by(order);
        let polls = self.state.polls;
        let owed_pick = if self.state.owed_try.is_some() {
            None
        } else {
            waiting
                .iter()
                .filter_map(|&(_, region)| {
                    let wait = self.state.requests[&region].store.as_ref()?;
                    wait.owed.filter(|&at| at < polls).map(|at| (at, region))
                })
                .min_by_key(|&(at, _)| at)
                .map(|(_, region)| region)
        };
        (waiting.into_iter().map(|(_, region)| region).collect(), owed_pick)
    }

    /// The budgets' refusal of a start with `resident` regions resident.
    fn over_budget(&self, region: RegionId, resident: u32) -> Option<StreamRefusal> {
        let budget = self.config.budget;
        if resident >= budget.regions {
            return Some(StreamRefusal::Regions { region, budget: budget.regions });
        }
        let probe = self.config.probe?;
        for tag in AllocTag::ALL {
            let share = budget.region_bytes[tag as usize];
            if share == u64::MAX {
                continue;
            }
            let live = probe(tag).saturating_sub(self.state.floor[tag as usize]);
            let limit = share.saturating_mul(u64::from(resident) + 1);
            if live > limit {
                return Some(StreamRefusal::HostBytes { region, tag, live, limit });
            }
        }
        None
    }

    /// Whether the next poll would start a request (`settled`'s first clause), or refuse
    /// one for good.
    pub(super) fn would_start(&self) -> bool {
        let (waiting, owed_pick) = self.candidates();
        // The next poll counts one more of its own.
        let mut polls = self.candidates_after(owed_pick);
        let resident = self.state.resident();
        waiting.into_iter().any(|region| {
            let eligible = self.eligible(region, owed_pick) || polls.remove(&region);
            eligible
                && (self.cooked.layout.entry(region.0).is_none()
                    || self.over_budget(region, resident).is_none())
        })
    }

    /// The owed requests the next poll may pick that this one could not, its count having
    /// moved past the poll that left them owed.
    fn candidates_after(&self, owed_pick: Option<RegionId>) -> BTreeSet<RegionId> {
        if owed_pick.is_some() || self.state.owed_try.is_some() {
            return BTreeSet::new();
        }
        let polls = self.state.polls;
        self.state
            .requests
            .iter()
            .filter(|(_, request)| !request.ended)
            .filter_map(|(&region, request)| {
                request.store.as_ref()?.owed.filter(|&at| at == polls).map(|_| region)
            })
            .take(1)
            .collect()
    }

    /// Step 2: the requests that wait, in *Order*, as the budgets allow.
    fn starts(&mut self, frame: &mut StreamFrame) {
        let (waiting, owed_pick) = self.candidates();
        let mut resident = self.state.resident();
        for region in waiting {
            if !self.eligible(region, owed_pick) {
                continue;
            }
            let Some(entry) = self.cooked.layout.entry(region.0).copied() else {
                if let Some(request) = self.state.requests.get_mut(&region) {
                    request.ended = true;
                }
                let refusal = StreamRefusal::Load { region, kind: ErrorKind::NotFound };
                self.state.report(frame, refusal);
                continue;
            };
            if let Some(refusal) = self.over_budget(region, resident) {
                self.state.report(frame, refusal);
                continue;
            }
            let urgency = self.state.requests[&region].urgency;
            if let Some(request) = self.state.requests.get_mut(&region) {
                request.store = None;
            }
            let try_id = self.state.begin_try(region);
            if owed_pick == Some(region) {
                self.state.owed_try = Some(try_id);
            }
            let set = AssetSet::from_iter([RegionBaseline::id(entry.baseline)]);
            let taking = self.take_hold(set, load_priority(urgency), Purpose::Baseline);
            self.state.loads.insert(
                region,
                Load {
                    entry,
                    urgency,
                    step: Step::Baseline,
                    baseline_hold: None,
                    set_hold: None,
                    taking: Some(taking),
                    baseline: None,
                    staged: None,
                    table: None,
                    try_id,
                    let_go: None,
                },
            );
            resident += 1;
            // What the budget would have had to allow: the finished diffs counted at this
            // poll's start are gone at its end, where the gauge is read again.
            let peak = &mut self.state.stats.resident_peak;
            *peak = (*peak).max(resident);
        }
    }

    /// Ends `region`'s load: its holds released, the refusal reported, the request ended
    /// unless the store refused it for memory, when it waits to try again.
    fn end_load(
        &mut self,
        region: RegionId,
        refusal: Option<StreamRefusal>,
        store_refused: Option<u64>,
        frame: &mut StreamFrame,
    ) {
        let Some(load) = self.state.loads.remove(&region) else { return };
        let mut what = Releasing::default();
        what.baselines.extend(load.baseline);
        what.tables.extend(load.table);
        if let Step::Kept(bundle) = load.step {
            what.bundles.push(bundle);
        }
        for hold in [load.baseline_hold, load.set_hold].into_iter().flatten() {
            what.hold(hold);
        }
        if let Some(taking) = load.taking {
            what.taking(taking);
        }
        self.state.end_try(load.try_id, store_refused.is_some());
        if let Some(request) = self.state.requests.get_mut(&region) {
            match store_refused {
                Some(failed) => {
                    request.store = Some(StoreWait {
                        try_id: load.try_id,
                        released: false,
                        let_go: load.let_go.is_some_and(|at| at >= failed),
                        overlapped: None,
                        owed: None,
                    });
                }
                None => request.ended = true,
            }
        }
        if let Some(refusal) = refusal {
            self.state.report(frame, refusal);
        }
        self.release(region, what, store_refused.is_none(), Some(load.try_id));
    }

    /// Step 3's releases of `region`, in the order they started: one that has not ended keeps
    /// back those after it.
    fn releases_of(&mut self, region: RegionId) {
        let waker = self.waker();
        let mut index = 0;
        while index < self.state.releases.len() {
            let release = &mut self.state.releases[index];
            if release.region != region {
                index += 1;
                continue;
            }
            let Some(took) = ready(&mut release.task, &waker) else { break };
            let release = self.state.releases.remove(index);
            if let Ok(took) = took {
                let longest = &mut self.state.stats.release_longest;
                *longest = (*longest).max(took);
            }
            self.released(&release);
        }
    }

    /// A release taken back.
    fn released(&mut self, release: &Release) {
        let polls = self.state.polls;
        if release.counts {
            for (&other, request) in &mut self.state.requests {
                if other == release.region {
                    continue;
                }
                if let Some(wait) = &mut request.store {
                    wait.let_go = true;
                }
            }
            // A load in flight can have been refused already, and says so at a later poll.
            for (&other, load) in &mut self.state.loads {
                if other != release.region {
                    load.let_go = Some(polls);
                }
            }
        }
        let Some(try_id) = release.try_id else { return };
        if self.state.owed_try == Some(try_id) {
            self.state.owed_try = None;
        }
        let overlaps = self.state.tries.get_mut(&try_id).map(|entry| {
            entry.released = true;
            entry.overlaps.clone()
        });
        if let Some(request) = self.state.requests.get_mut(&release.region)
            && let Some(wait) = &mut request.store
            && wait.try_id == try_id
        {
            wait.released = true;
            wait.overlapped = Some(overlaps.unwrap_or_default());
        }
    }

    /// Step 3's diffs of `region`: records kept or dropped, and the release started.
    /// Returns the error of a diff that lost the region's saved state.
    fn diffs_of(&mut self, region: RegionId) -> Option<Error> {
        let waker = self.waker();
        let diffs = self.state.diffs.get_mut(&region)?;
        let mut ended = Vec::new();
        let mut index = 0;
        while index < diffs.len() {
            if let Some(result) = ready(&mut diffs[index].task, &waker) {
                ended.push((diffs.remove(index), result.and_then(|records| records)));
            } else {
                index += 1;
            }
        }
        if diffs.is_empty() {
            self.state.diffs.remove(&region);
        }
        let mut lost = None;
        for (diff, result) in ended {
            if let Some(error) = self.diff_ended(region, diff, result) {
                lost.get_or_insert(error);
            }
        }
        lost
    }

    /// An unload's diff that ended: its records kept or dropped, and its release started.
    fn diff_ended(
        &mut self,
        region: RegionId,
        diff: Diff,
        result: Result<RegionRecords>,
    ) -> Option<Error> {
        let Diff { table, superseded, release, .. } = diff;
        let mut lost = None;
        match (superseded, result) {
            (true, Err(error)) => {
                warn!(target: LOG_TARGET, region = region.0, %error, "a superseded diff failed");
            }
            (true, Ok(_)) => {}
            (false, Ok(records)) => {
                let records = Arc::new(records);
                self.state.stored.insert(region, StoredRegion::Records { records, assets: table });
                self.state.stats.unloaded += 1;
            }
            (false, Err(error)) => lost = Some(error),
        }
        self.release(region, release, true, None);
        lost
    }

    /// Step 3's load of `region`.
    fn load_of(
        &mut self,
        region: RegionId,
        now: u64,
        input: &mut TickInput,
        frame: &mut StreamFrame,
    ) {
        if !self.state.loads.contains_key(&region) {
            return;
        }
        if !self.hold_returned(region, frame) {
            return;
        }
        if !self.work_returned(region, frame) {
            return;
        }
        // The look, and the next step.
        let store = Arc::clone(self.store());
        let state = &mut self.state;
        let Some(load) = state.loads.get_mut(&region) else { return };
        let hold = match load.step {
            Step::Baseline => load.baseline_hold.as_mut(),
            Step::Set => load.set_hold.as_mut(),
            _ => None,
        };
        if let Some(hold) = hold
            && hold.looked != Some(now)
        {
            let started = hold.started;
            let baseline = matches!(load.step, Step::Baseline);
            match look(&*store, &mut state.stats, hold, now) {
                Look::Pending => {}
                Look::Failed(failure) => {
                    self.hold_failed(region, failure, started, input, frame);
                    return;
                }
                Look::Ready(table) if baseline => self.baseline_ready(region, &table, frame),
                Look::Ready(table) => self.set_ready(region, table, frame),
            }
        }
        self.raise(region);
    }

    /// The hold task of `region`'s load, if it returned. False where the load ended.
    fn hold_returned(&mut self, region: RegionId, frame: &mut StreamFrame) -> bool {
        let waker = self.waker();
        let Some(load) = self.state.loads.get_mut(&region) else { return false };
        let Some(taking) = load.taking.as_mut() else { return true };
        let Some(result) = ready(&mut taking.task, &waker) else { return true };
        let taking = load.taking.take().expect("polled above");
        let (id, took) = match result {
            Ok(returned) => returned,
            Err(error) => {
                let refusal = StreamRefusal::Load { region, kind: error.kind() };
                self.end_load(region, Some(refusal), None, frame);
                return false;
            }
        };
        let longest = &mut self.state.stats.hold_longest;
        *longest = (*longest).max(took);
        let hold = Hold {
            id,
            set: taking.set,
            priority: taking.priority,
            looked: None,
            answered: false,
            started: taking.started,
        };
        let load = self.state.loads.get_mut(&region).expect("checked above");
        let mut old = Releasing::default();
        if taking.purpose == Purpose::Baseline {
            old.names.extend(load.baseline_hold.replace(hold).map(|hold| hold.id));
        } else {
            // The set's hold takes the baseline's place, and a raised one the set's:
            // either way the older goes once the newer has its name.
            if load.set_hold.is_none() {
                old.names.extend(load.baseline_hold.take().map(|hold| hold.id));
            }
            old.names.extend(load.set_hold.replace(hold).map(|hold| hold.id));
        }
        self.release(region, old, false, None);
        true
    }

    /// The work task of `region`'s load, if it returned. False where the load ended or its
    /// bundle is built.
    fn work_returned(&mut self, region: RegionId, frame: &mut StreamFrame) -> bool {
        let waker = self.waker();
        let Some(load) = self.state.loads.get_mut(&region) else { return false };
        let worked = match &mut load.step {
            Step::Stage(task) => ready(task, &waker).map(|result| {
                load.step = Step::Set;
                Work::Staged(result.and_then(|staged| staged))
            }),
            Step::Bundle(task) => {
                ready(task, &waker).map(|result| Work::Bundled(result.and_then(|bundle| bundle)))
            }
            _ => None,
        };
        match worked {
            None => true,
            Some(Work::Staged(Ok(staged))) => {
                self.dropped(region, staged.staged.dropped.len());
                let load = self.state.loads.get_mut(&region).expect("checked above");
                let mut set = staged.staged.assets.clone();
                set.insert(RegionBaseline::id(load.entry.baseline));
                let mut priority = load_priority(load.urgency);
                if let Some(hold) = &load.baseline_hold {
                    priority = priority.max(hold.priority);
                }
                load.staged = Some(staged);
                // A raised baseline hold still in flight is no longer wanted: its task may
                // return a name, so it goes to a release and is never dropped.
                if let Some(raised) = load.taking.take() {
                    let mut old = Releasing::default();
                    old.taking(raised);
                    self.release(region, old, false, None);
                }
                let taking = self.take_hold(set, priority, Purpose::Set);
                self.state.loads.get_mut(&region).expect("checked above").taking = Some(taking);
                true
            }
            Some(Work::Bundled(Ok(bundle))) => {
                load.step = Step::Kept(bundle);
                // The store can refuse nothing of this load any more.
                let try_id = load.try_id;
                self.state.end_try(try_id, false);
                if self.state.owed_try == Some(try_id) {
                    self.state.owed_try = None;
                }
                false
            }
            Some(Work::Staged(Err(error)) | Work::Bundled(Err(error))) => {
                warn!(target: LOG_TARGET, region = region.0, %error, "a region's load failed");
                let refusal = StreamRefusal::Load { region, kind: error.kind() };
                self.end_load(region, Some(refusal), None, frame);
                false
            }
        }
    }

    /// *What a step takes in*: puts the kept bundles into the frame, all of them where
    /// `waits`, else the first `StreamBudget::entering` in *Order*.
    fn enter(&mut self, waits: bool, input: &mut TickInput, frame: &mut StreamFrame) {
        let mut kept: Vec<(RegionUrgency, RegionId)> = self
            .state
            .loads
            .iter()
            .filter(|(_, load)| matches!(load.step, Step::Kept(_)))
            .map(|(&region, load)| (load.urgency, region))
            .collect();
        if !waits {
            kept.sort_by(order);
            kept.truncate(usize::try_from(self.config.budget.entering).unwrap_or(usize::MAX));
        }
        for (_, region) in kept {
            let load = self.state.loads.get_mut(&region).expect("found above");
            if let Step::Kept(bundle) = std::mem::replace(&mut load.step, Step::InFrame) {
                input.loaded.insert(region, bundle);
                frame.entered.push(region);
                self.state.stats.entered += 1;
            }
        }
    }

    /// A load's hold failed: the failure reported once, the load ended.
    fn hold_failed(
        &mut self,
        region: RegionId,
        failure: AssetFailure,
        started: u64,
        input: &mut TickInput,
        frame: &mut StreamFrame,
    ) {
        if self.state.first_failure(region, &failure) {
            input.failures.push(failure);
        }
        if failure.kind == ErrorKind::ResourceExhausted {
            let refusal = StreamRefusal::Store { region, failure };
            self.end_load(region, Some(refusal), Some(started), frame);
        } else {
            let refusal = StreamRefusal::Load { region, kind: failure.kind };
            self.end_load(region, Some(refusal), None, frame);
        }
    }

    /// Step 2 of a load: the baseline, then its records staged on a background task.
    fn baseline_ready(&mut self, region: RegionId, table: &PinnedTable, frame: &mut StreamFrame) {
        let load = self.state.loads.get_mut(&region).expect("a load");
        let id = RegionBaseline::id(load.entry.baseline);
        let handle = table.handles().iter().find(|handle| handle.id() == id).cloned();
        let baseline = match handle.map(|handle| handle.downcast::<RegionBaseline>()) {
            Some(Ok(handle)) => Arc::clone(handle.baseline()),
            Some(Err(failure)) => {
                let refusal = StreamRefusal::Load { region, kind: failure.kind };
                self.end_load(region, Some(refusal), None, frame);
                return;
            }
            None => {
                let refusal = StreamRefusal::Load { region, kind: ErrorKind::NotFound };
                self.end_load(region, Some(refusal), None, frame);
                return;
            }
        };
        let entry = load.entry;
        let stored = self.state.stored.get(&region).cloned();
        let (schemas, migrations) = (Arc::clone(&self.schemas), Arc::clone(&self.migrations));
        let staging = Arc::clone(&baseline);
        let task = self.executor.spawn(WorkerClass::Background, async move {
            let (records, saved) = match stored {
                Some(StoredRegion::Records { records, .. }) => ((*records).clone(), None),
                Some(StoredRegion::Section(section)) => {
                    let content = section.decode()?;
                    (content.records, content.assets)
                }
                None => (RegionRecords::cooked(region, entry.seed, entry.baseline), None),
            };
            // `Loader::stage` takes another region's records over this region's baseline,
            // dropping what it cannot place: stored records keyed under the wrong region
            // are refused before they are staged.
            if records.region != region {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!(
                        "the records stored for region {} are region {}'s",
                        region.0, records.region.0
                    ),
                ));
            }
            let staged = Loader::new(&schemas, &migrations).stage(&records, &staging)?;
            Ok(Staged { staged, saved })
        });
        let load = self.state.loads.get_mut(&region).expect("a load");
        load.baseline = Some(baseline);
        load.step = Step::Stage(task);
        self.spawned();
    }

    /// Step 5 of a load: the set's table checked, then its bundle on a background task.
    fn set_ready(&mut self, region: RegionId, table: PinnedTable, frame: &mut StreamFrame) {
        let unloadable = table
            .handles()
            .iter()
            .find(|handle| handle.is_index_only() && self.state.kinds.contains(&handle.kind()))
            .map(|handle| (handle.id(), handle.kind()));
        if let Some((asset, kind)) = unloadable {
            let refusal = StreamRefusal::Loader { region, asset, kind };
            self.state.dropping.push(table);
            self.end_load(region, Some(refusal), None, frame);
            return;
        }
        let load = self.state.loads.get_mut(&region).expect("a load");
        let staged = load.staged.take().expect("a set's hold follows the stage");
        let baseline = Arc::clone(load.baseline.as_ref().expect("staged over its baseline"));
        if let Some(saved) = &staged.saved
            && saved != table.table()
        {
            info!(
                target: LOG_TARGET,
                region = region.0,
                "a section's saved table is not the store's: the region loads with the store's"
            );
            self.state.stats.tables_moved += 1;
        }
        let (schemas, migrations) = (Arc::clone(&self.schemas), Arc::clone(&self.migrations));
        let mode = self.state.mode;
        let pinned = table.clone();
        let task = self.executor.spawn(WorkerClass::Background, async move {
            let loader = Loader::new(&schemas, &migrations);
            loader.bundle(&staged.staged.records, baseline, mode, Some(pinned))
        });
        let load = self.state.loads.get_mut(&region).expect("a load");
        load.table = Some(table);
        load.step = Step::Bundle(task);
        self.spawned();
    }

    /// A second hold at a risen priority, where the load waits on a hold taken lower.
    fn raise(&mut self, region: RegionId) {
        let Some(load) = self.state.loads.get(&region) else { return };
        if load.taking.is_some() {
            return;
        }
        let wanted = load_priority(load.urgency);
        let (hold, purpose) = match load.step {
            Step::Baseline => (load.baseline_hold.as_ref(), Purpose::Baseline),
            Step::Set => (load.set_hold.as_ref(), Purpose::Set),
            _ => return,
        };
        let Some(hold) = hold else { return };
        if hold.answered || hold.priority >= wanted {
            return;
        }
        let taking = self.take_hold(hold.set.clone(), wanted, purpose);
        self.state.loads.get_mut(&region).expect("checked above").taking = Some(taking);
    }

    /// Step 3 for a loaded region: its wider hold's task, its looks, its later tables.
    fn loaded_of(&mut self, region: RegionId, now: u64, input: &mut TickInput) {
        let waker = self.waker();
        let store = Arc::clone(self.store());
        let lockstep = self.config.pace == StreamPace::Lockstep;
        let state = &mut self.state;
        let Some(loaded) = state.loaded.get_mut(&region) else { return };
        let urgency = loaded.urgency;
        let Some(held) = loaded.held.as_mut() else { return };
        let mut release = Releasing::default();
        let mut counts = false;
        let mut try_end = None;
        // The wider hold's task.
        if let Some(taking) = held.taking.as_mut()
            && let Some(result) = ready(&mut taking.task, &waker)
        {
            let taking = held.taking.take().expect("polled above");
            match result {
                Ok((id, took)) => {
                    state.stats.hold_longest = state.stats.hold_longest.max(took);
                    let hold = Hold {
                        id,
                        set: taking.set,
                        priority: taking.priority,
                        looked: None,
                        answered: false,
                        started: taking.started,
                    };
                    if let Some(old) = held.wider.replace(hold) {
                        release.hold(old);
                    }
                }
                Err(_) => held.wanted = held.own.set.clone(),
            }
        }
        let mut later = None;
        let mut failures = Vec::new();
        // The region's own hold.
        if held.own.looked != Some(now) {
            match look(&*store, &mut state.stats, &mut held.own, now) {
                Look::Ready(table) if table.table() != held.table.table() => {
                    if lockstep {
                        state.stats.lockstep_unasked_tables += 1;
                    }
                    later = Some(table);
                }
                Look::Failed(failure) => failures.push(failure),
                Look::Ready(_) | Look::Pending => {}
            }
        }
        // The wider hold.
        if let Some(wider) = held.wider.as_mut()
            && wider.looked != Some(now)
        {
            match look(&*store, &mut state.stats, wider, now) {
                Look::Ready(table) => {
                    let wider = held.wider.take().expect("looked above");
                    release.hold(std::mem::replace(&mut held.own, wider));
                    if table.table() != held.table.table() {
                        later = Some(table);
                    }
                    if held.taking.is_none() {
                        try_end = held.widening.take().map(|id| (id, false));
                    }
                }
                Look::Failed(failure) => {
                    failures.push(failure);
                    release.hold(held.wider.take().expect("looked above"));
                    if let Some(taking) = held.taking.take() {
                        release.taking(taking);
                    }
                    held.wanted = held.own.set.clone();
                    let refused = failure.kind == ErrorKind::ResourceExhausted;
                    counts = !refused;
                    try_end = held.widening.take().map(|id| (id, refused));
                }
                Look::Pending => {}
            }
        }
        // A widening that wants more than the holds it has.
        let base = held.wider.as_ref().map_or(&held.own.set, |wider| &wider.set);
        let more = held.taking.is_none() && held.wanted.iter().any(|id| !base.contains(id));
        let wanted = held.wanted.clone();
        if let Some(table) = later {
            self.later_table(region, table, input);
        }
        for failure in failures {
            if self.state.first_failure(region, &failure) {
                input.failures.push(failure);
            }
        }
        let try_id = try_end.map(|(id, refused)| {
            self.state.end_try(id, refused);
            id
        });
        if !release.is_empty() {
            self.release(region, release, counts, try_id);
        }
        if more {
            self.widen_hold(region, wanted, urgency);
        }
    }

    /// Takes a wider hold for loaded `region`.
    fn widen_hold(&mut self, region: RegionId, set: AssetSet, urgency: RegionUrgency) {
        let taking = self.take_hold(set, load_priority(urgency), Purpose::Wider);
        let fresh = self
            .state
            .loaded
            .get(&region)
            .and_then(|loaded| loaded.held.as_ref())
            .is_some_and(|held| held.widening.is_none());
        let try_id = fresh.then(|| self.state.begin_try(region));
        if let Some(held) = self.state.loaded.get_mut(&region).and_then(|l| l.held.as_mut()) {
            held.taking = Some(taking);
            if let Some(id) = try_id {
                held.widening = Some(id);
            }
        }
    }

    /// A loaded region's later table into the frame (*Later tables*, *Threads*).
    fn later_table(&mut self, region: RegionId, table: PinnedTable, input: &mut TickInput) {
        let state = &mut self.state;
        let Some(held) = state.loaded.get_mut(&region).and_then(|l| l.held.as_mut()) else {
            return;
        };
        let old = std::mem::replace(&mut held.table, table.clone());
        let ours = state
            .made
            .get(&region)
            .is_some_and(|made| input.assets.get(&region).map(PinnedTable::table) == Some(made));
        if ours {
            // The entry it replaces never reached the world.
            state.dropping.extend(input.assets.remove(&region));
            state.dropping.push(old);
        } else {
            state.replaced.entry(region).or_default().push(old);
        }
        state.made.insert(region, table.table().clone());
        input.assets.insert(region, table);
    }

    /// Step 3 for a caller's entry waiting for `region`'s records.
    fn waiting_of(&mut self, region: RegionId, input: &mut TickInput, frame: &mut StreamFrame) {
        if self.state.diffing(region) {
            return;
        }
        let Some(entry) = self.state.waiting.remove(&region) else { return };
        if self.state.stored.contains_key(&region) {
            self.replace_entry(region, entry, input, frame);
        } else {
            input.loaded.insert(region, entry);
        }
    }

    /// The requests that came to be owed a try at this poll (*A refused try's part
    /// charge*).
    fn owed(&mut self) {
        let polls = self.state.polls;
        let tries = &self.state.tries;
        for request in self.state.requests.values_mut() {
            let Some(wait) = &mut request.store else { continue };
            if wait.owed.is_some() || !wait.released {
                continue;
            }
            let Some(overlapped) = &mut wait.overlapped else { continue };
            let mut refused = false;
            let mut open = false;
            overlapped.retain(|id| match tries.get(id) {
                Some(Try { refused: Some(true), released: true, .. }) => {
                    refused = true;
                    true
                }
                Some(Try { refused: Some(false), .. }) | None => false,
                Some(_) => {
                    open = true;
                    true
                }
            });
            if open {
                continue;
            }
            if refused {
                wait.owed = Some(polls);
            }
            wait.overlapped = None;
        }
    }

    /// Forgets each released try nothing can ask of any more. A try in flight asks of every
    /// try it overlapped, a refused wider hold's among them, which no request keeps: once
    /// it is refused, its request is owed a try by them.
    fn prune(&mut self) {
        let mut wanted: BTreeSet<TryId> = BTreeSet::new();
        for request in self.state.requests.values() {
            if let Some(wait) = &request.store {
                wanted.insert(wait.try_id);
                wanted.extend(wait.overlapped.iter().flatten());
            }
        }
        for entry in self.state.tries.values().filter(|entry| !entry.released) {
            wanted.extend(&entry.overlaps);
        }
        self.state.tries.retain(|id, entry| !entry.released || wanted.contains(id));
    }

    // The calls between steps.

    pub(super) fn request_inner(&mut self, region: RegionId, urgency: RegionUrgency) {
        let state = &mut self.state;
        if state.requests.contains_key(&region)
            || state.loads.contains_key(&region)
            || state.loaded.contains_key(&region)
        {
            return;
        }
        state.requests.insert(region, Request { urgency, ended: false, store: None });
    }

    pub(super) fn urgency_inner(&mut self, region: RegionId, urgency: RegionUrgency) {
        if self.state.loaded.contains_key(&region) {
            return;
        }
        let Some(request) = self.state.requests.get_mut(&region) else { return };
        request.urgency = urgency;
        if let Some(load) = self.state.loads.get_mut(&region) {
            load.urgency = urgency;
            self.raise(region);
        }
    }

    pub(super) fn cancel_inner(&mut self, region: RegionId) {
        self.state.requests.remove(&region);
        let loading =
            self.state.loads.get(&region).is_some_and(|load| !matches!(load.step, Step::InFrame));
        if loading {
            self.end_load(region, None, None, &mut StreamFrame::default());
        }
        self.state.forget(region);
    }

    pub(super) fn accepted_inner(&mut self, region: RegionId, baseline: Arc<Baseline>) {
        if let Some(diffs) = self.state.diffs.get_mut(&region) {
            for diff in diffs {
                diff.superseded = true;
            }
        }
        self.state.stored.remove(&region);
        self.state.replacing.remove(&region);
        let request = self.state.requests.remove(&region);
        let ours =
            self.state.loads.get(&region).is_some_and(|load| matches!(load.step, Step::InFrame));
        let loaded = if ours {
            let load = self.state.loads.remove(&region).expect("checked above");
            let mut old = Releasing::default();
            old.names.extend(load.baseline_hold.map(|hold| hold.id));
            if let Some(raised) = load.taking {
                old.taking(raised);
            }
            self.release(region, old, false, None);
            let own = load.set_hold.expect("a bundle follows its set's hold");
            let table = load.table.expect("a bundle follows its table");
            let wanted = own.set.clone();
            let held = Held { own, table, wider: None, taking: None, wanted, widening: None };
            Loaded { baseline, urgency: load.urgency, held: Some(held) }
        } else {
            if self.state.loads.contains_key(&region) {
                self.end_load(region, None, None, &mut StreamFrame::default());
            }
            let least = RegionUrgency { priority: 0, distance: u32::MAX };
            Loaded {
                baseline,
                urgency: request.map_or(least, |request| request.urgency),
                held: None,
            }
        };
        if let Some(old) = self.state.loaded.insert(region, loaded) {
            self.retire(region, old);
        }
    }

    /// Releases what a replaced `Loaded` held.
    fn retire(&mut self, region: RegionId, old: Loaded) {
        let mut what = Releasing::default();
        what.baselines.push(old.baseline);
        if let Some(held) = old.held {
            what.hold(held.own);
            what.tables.push(held.table);
            if let Some(wider) = held.wider {
                what.hold(wider);
            }
            if let Some(taking) = held.taking {
                what.taking(taking);
            }
            if let Some(id) = held.widening {
                self.state.end_try(id, false);
            }
        }
        self.release(region, what, true, None);
    }

    pub(super) fn refused_inner(&mut self, region: RegionId) {
        self.state.replacing.remove(&region);
        let ours =
            self.state.loads.get(&region).is_some_and(|load| matches!(load.step, Step::InFrame));
        if ours {
            self.end_load(region, None, None, &mut StreamFrame::default());
        }
    }

    pub(super) fn unloaded_inner(&mut self, export: RegionExport) {
        let region = export.region;
        let Some(loaded) = self.state.loaded.remove(&region) else {
            self.state.lost.push((region, no_baseline(region)));
            return;
        };
        let mut release = Releasing::default();
        let mut table = None;
        if let Some(held) = loaded.held {
            table = Some(held.table.table().clone());
            release.hold(held.own);
            release.tables.push(held.table);
            if let Some(wider) = held.wider {
                release.hold(wider);
            }
            if let Some(taking) = held.taking {
                release.taking(taking);
            }
            if let Some(id) = held.widening {
                self.state.end_try(id, false);
            }
        }
        let baseline = loaded.baseline;
        release.baselines.push(Arc::clone(&baseline));
        let schemas = Arc::clone(&self.schemas);
        let task = self.executor.spawn(WorkerClass::Background, async move {
            RegionRecords::from_export(&export, &baseline, &schemas)
        });
        let diff = Diff { task, table, superseded: false, release };
        self.state.diffs.entry(region).or_default().push(diff);
        self.state.forget(region);
    }

    pub(super) fn widen_inner(&mut self, residents: ResidentAssets) {
        let region = residents.region;
        let Some(loaded) = self.state.loaded.get_mut(&region) else { return };
        let urgency = loaded.urgency;
        let Some(held) = loaded.held.as_mut() else { return };
        let before = held.wanted.len();
        held.wanted.extend(residents.assets.iter());
        if held.wanted.len() == before {
            return;
        }
        self.state.stats.widened += 1;
        if held.taking.is_none() {
            let wanted = held.wanted.clone();
            self.widen_hold(region, wanted, urgency);
        }
    }

    /// Whether nothing the driver waits for could change a later frame.
    pub(super) fn settled_inner(&self) -> bool {
        let state = &self.state;
        state.loads.values().all(|load| matches!(load.step, Step::InFrame))
            && state.diffs.is_empty()
            && state.waiting.is_empty()
            && state.releases.is_empty()
            && state.lost.is_empty()
            && state
                .loaded
                .values()
                .filter_map(|loaded| loaded.held.as_ref())
                .all(|held| held.own.answered && held.wider.is_none() && held.taking.is_none())
            && !self.would_start()
    }

    /// The regions that wait or are loading: those a `Server` step tells the urgency of.
    pub(crate) fn wanted(&self) -> Vec<RegionId> {
        let state = &self.state;
        let mut regions: BTreeSet<RegionId> = state
            .requests
            .iter()
            .filter(|(_, request)| !request.ended)
            .map(|(&region, _)| region)
            .collect();
        regions.extend(state.loads.keys().copied());
        regions.into_iter().collect()
    }

    /// What each region a wait waited for waits on, for the error past `SETTLE_LIMIT`.
    pub(crate) fn waiting_on(&self) -> String {
        let state = &self.state;
        let mut lines = Vec::new();
        for (region, load) in &state.loads {
            if matches!(load.step, Step::InFrame) {
                continue;
            }
            if matches!(load.step, Step::Kept(_)) {
                lines.push(format!("region {} waits on {}", region.0, load.step.name()));
                continue;
            }
            if load.taking.is_some() {
                lines.push(format!("region {} waits on a hold's task", region.0));
                continue;
            }
            let looked = [&load.baseline_hold, &load.set_hold]
                .into_iter()
                .flatten()
                .next_back()
                .and_then(|hold| hold.looked);
            let on = load.step.name();
            lines.push(match looked {
                Some(generation) => {
                    format!(
                        "region {} waits on {on}, pending since generation {generation}",
                        region.0
                    )
                }
                None => format!("region {} waits on {on}", region.0),
            });
        }
        for (region, loaded) in &state.loaded {
            if let Some(held) = &loaded.held
                && (!held.own.answered || held.wider.is_some() || held.taking.is_some())
            {
                lines.push(format!("region {} waits on its own hold or a widening", region.0));
            }
        }
        for region in state.diffs.keys() {
            lines.push(format!("region {} waits on an unload's diff", region.0));
        }
        for region in state.waiting.keys() {
            lines.push(format!("region {}'s frame entry waits on an unload's diff", region.0));
        }
        for release in &state.releases {
            lines.push(format!("region {} waits on a release", release.region.0));
        }
        if self.would_start() {
            lines.push("a request waits that the next poll would start".to_owned());
        }
        lines.join("; ")
    }

    /// A save point's wait: every unload's diff, by its handle, its records kept or
    /// dropped and its release started and not awaited.
    pub(crate) async fn finish_diffs(&mut self) -> Result<()> {
        let diffs = std::mem::take(&mut self.state.diffs);
        let mut lost = None;
        for (region, diffs) in diffs {
            for mut diff in diffs {
                let result = (&mut diff.task).await.and_then(|records| records);
                if let Some(error) = self.diff_ended(region, diff, result) {
                    lost.get_or_insert(error);
                }
            }
        }
        lost.map_or(Ok(()), Err)
    }

    /// The store's memory refusals since the driver was built, for a `Lockstep` wait's
    /// check: one `stats` read.
    pub(crate) fn memory_refusals(&mut self) -> u64 {
        let refused = self.store().stats().refused_resident.saturating_sub(self.state.refused_base);
        self.state.stats.lockstep_memory_refusals = refused;
        refused
    }

    /// The mode the driver's own bundles load in: `Simulated` for a `Directed` start from
    /// a save, `Frozen` under `Anchored`.
    pub(crate) fn set_load_mode(&mut self, mode: RegionMode) {
        self.state.mode = mode;
    }

    /// Everything the driver holds, for its end.
    pub(super) fn everything(&mut self) -> Releasing {
        let state = &mut self.state;
        let mut what = Releasing::default();
        for (_, load) in std::mem::take(&mut state.loads) {
            what.baselines.extend(load.baseline);
            what.tables.extend(load.table);
            if let Step::Kept(bundle) = load.step {
                what.bundles.push(bundle);
            }
            for hold in [load.baseline_hold, load.set_hold].into_iter().flatten() {
                what.hold(hold);
            }
            if let Some(taking) = load.taking {
                what.taking(taking);
            }
        }
        for (_, loaded) in std::mem::take(&mut state.loaded) {
            what.baselines.push(loaded.baseline);
            if let Some(held) = loaded.held {
                what.hold(held.own);
                what.tables.push(held.table);
                if let Some(wider) = held.wider {
                    what.hold(wider);
                }
                if let Some(taking) = held.taking {
                    what.taking(taking);
                }
            }
        }
        for (_, diffs) in std::mem::take(&mut state.diffs) {
            for diff in diffs {
                let Releasing { names, tasks, tables, baselines, bundles } = diff.release;
                what.names.extend(names);
                what.tasks.extend(tasks);
                what.tables.extend(tables);
                what.baselines.extend(baselines);
                what.bundles.extend(bundles);
            }
        }
        for (_, tables) in std::mem::take(&mut state.replaced) {
            what.tables.extend(tables);
        }
        what.tables.append(&mut state.dropping);
        what
    }
}

/// What a load's work task gives back.
enum Work {
    Staged(Result<Staged>),
    Bundled(Result<RegionBundle>),
}

/// Awaits every release in flight, so none is cancelled by its handle's drop.
pub(super) async fn finish_releases(releases: Vec<Release>) {
    for release in releases {
        let _ = release.task.await;
    }
}

/// The task that releases `what`.
fn spawn_release(
    executor: &lactose_task::Executor,
    store: Arc<dyn AssetResidency>,
    what: Releasing,
) -> Task<Duration> {
    executor.spawn(WorkerClass::Background, release_all(store, what))
}

/// The body of a task that releases: it awaits each hold task and releases each name, then
/// drops the tables, the bundles and the baselines, then the store. Returns the longest
/// release.
pub(super) async fn release_all(store: Arc<dyn AssetResidency>, what: Releasing) -> Duration {
    let Releasing { mut names, tasks, tables, baselines, bundles } = what;
    for task in tasks {
        if let Ok((name, _)) = task.await {
            names.push(name);
        }
    }
    let mut longest = Duration::ZERO;
    for name in names {
        let started = Instant::now();
        if let Err(error) = store.release(name) {
            warn!(target: LOG_TARGET, %error, "a hold's release failed");
        }
        longest = longest.max(started.elapsed());
    }
    drop(tables);
    drop(bundles);
    drop(baselines);
    drop(store);
    longest
}

/// The error of an unload whose region the driver recorded no baseline for.
fn no_baseline(region: RegionId) -> Error {
    Error::new(
        ErrorKind::NotFound,
        format!("region {} has no recorded baseline: it was not loaded through a bundle", region.0),
    )
}

#[cfg(test)]
impl Streamer {
    /// Makes the newest diff of `region` end only once `gate` has resolved, for a test
    /// that orders the ends of diffs against each other and against a save. The diff runs
    /// as before; only its end, as the driver sees it, waits.
    pub(crate) fn gate_diff(
        &mut self,
        region: RegionId,
        gate: impl Future<Output = ()> + Send + 'static,
    ) {
        let executor = self.executor.clone();
        let diff = self.state.diffs.get_mut(&region).and_then(|diffs| diffs.last_mut());
        let diff = diff.expect("a diff of the region runs");
        let placeholder = executor.spawn(WorkerClass::Background, std::future::pending());
        let diffing = std::mem::replace(&mut diff.task, placeholder);
        diff.task = executor.spawn(WorkerClass::Background, async move {
            gate.await;
            diffing.await.and_then(|records| records)
        });
    }

    /// The diffs of `region` that have not ended.
    pub(crate) fn diffs_of_region(&self, region: RegionId) -> usize {
        self.state.diffs.get(&region).map_or(0, Vec::len)
    }
}
