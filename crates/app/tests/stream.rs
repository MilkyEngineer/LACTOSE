//! Region streaming over the store (README, "Streaming"; D175): the driver's rules, each
//! on the driver itself over a store whose answers the test gates. Every test begins with
//! [`content`], which cooks a world into a `lactose-asset` store.
//!
//! Two things delay a load here, and they are not the same. A [`Gate`] answers `Pending`
//! in the store's place: the store behind it has finished, and the test decides when the
//! driver hears of it. [`Loads`] keeps the store's own loads from ending, so every answer
//! is the store's own for a load in flight: what the test of the store's refusal needs,
//! since the answer it is about is the one a store gives a hold taken to try again.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use lactose_app::{
    CookedWorld, RegionScene, StoredRegion, StreamBudget, StreamConfig, StreamFrame, StreamPace,
    StreamRefusal, Streamer, Workers, simulation_loaders, start_executor,
};
use lactose_asset::{PackBuilder, RegionBaseline, Storage, Store};
use lactose_asset_api::{
    Asset, AssetCatalog, AssetFailure, AssetId, AssetKind, AssetRef, AssetResidency, AssetSet,
    AssetVersion, Budgets, CookedAsset, ErasedLoader, HoldId, LoadPriority, Loader, MemoryBudget,
    PinnedTable, PublishedAssets, Readiness, ResidencyStats, UntypedHandle, VersionTable,
};
use lactose_bundle::{Baseline, ComponentData, LayoutEntry, RegionLayout, RegionLayoutLoader};
use lactose_core::{AllocTag, ComponentKey, Error, ErrorKind, Result, StableKey, Tick};
use lactose_ecs::{
    ClaimedBy, InRegion, OwnedBy, PredictedOrigin, RegionConfig, RegionId, RegionMode,
    WorldBuilder, WorldKind,
};
use lactose_io::{Io, IoConfig};
use lactose_persist::{Migrations, SchemaTable};
use lactose_present_api::{MeshAsset, MeshInstance};
use lactose_reflect::Registry;
use lactose_sim::{RegionExport, RegionUrgency, ResidentAssets, TickInput};
use lactose_task::{Executor, WorkerClass};

mod checks;
mod drops;
mod entering;
mod failures;
mod holds;
mod order;
mod recorded;
mod reload;
mod retries;
mod scene_order;
mod steps;

const A: RegionId = RegionId(1);
const B: RegionId = RegionId(2);
const C: RegionId = RegionId(3);

/// A store in front of another, whose holds answer `Pending` while an asset of their set
/// is closed here: how a test delays one asset, and ends two regions' loads in either
/// order. Opening moves the generation, as a store's own publish does. Its lookups agree
/// with each other as a store's do: a closed asset is `Pending` to `newest` as well. It
/// refuses nothing: a refusal in these tests is the store's own.
struct Gate {
    inner: Arc<dyn AssetResidency>,
    state: Mutex<Gated>,
    /// Signalled when `holding` opens.
    opened: Condvar,
}

#[derive(Default)]
struct Gated {
    closed: BTreeSet<AssetId>,
    /// Each live hold's set, and whether the hold has answered anything but `Pending`.
    sets: BTreeMap<u64, (AssetSet, bool)>,
    /// The sets of the holds that have answered, in the order of their first answer that
    /// was not `Pending`.
    returned: Vec<AssetSet>,
    moves: u64,
    /// While set, a `hold` call waits inside the gate before it reaches the store: a hold's
    /// task in flight, as long as the test wants.
    holding: bool,
    /// The `hold` calls made, and those waiting at `holding` now.
    holds: u64,
    held_back: u64,
    /// The `release` calls made.
    releases: u64,
    /// Where set, a `release` call of these holds waits inside the gate before it reaches
    /// the store, as `holding` keeps a `hold` call; the holds whose calls wait now; and
    /// those whose calls wait for nothing.
    releasing: Option<Kept>,
    releases_held_back: BTreeSet<u64>,
    let_by: BTreeSet<u64>,
    /// Each `hold` call's set as it reached the store, and each `release` call's hold's
    /// set, in call order: `true` for a hold.
    log: Vec<(bool, AssetSet)>,
    /// Where set, `pinned` opens this asset and moves the generation just after it has
    /// answered `Pending` for it: a store that publishes between the answer and the next
    /// read of its generation.
    publish_after_pending: Option<AssetId>,
    /// Where set, the gate answers one look as a store before D173's amendment does.
    before_amendment: Option<BeforeAmendment>,
    /// What each `newest` of a [`bad`] asset answered, in call order: whether `Pending`.
    newest_of_bad: Vec<(AssetId, bool)>,
    /// The `generation` calls made: one in each poll of a driver over the gate.
    generations: u64,
    /// Each step of the store (`request`, `request_newest`, `hold`, `release`, `unload`,
    /// `set_budgets`), with the name of the thread it was called on, in call order.
    steps: Vec<(&'static str, Option<String>)>,
    /// The `pinned` and `newest` calls, in call order.
    looks: Vec<Look>,
}

/// Whose `release` calls a [`Gate`] keeps waiting.
#[derive(Clone, Debug)]
enum Kept {
    /// The holds whose set names this asset.
    Naming(AssetId),
    /// The holds of exactly this set.
    Of(AssetSet),
    Every,
}

impl Kept {
    fn keeps(&self, set: &AssetSet) -> bool {
        match self {
            Self::Naming(asset) => set.contains(*asset),
            Self::Of(exactly) => set == exactly,
            Self::Every => true,
        }
    }
}

/// The `hold` calls held back at a [`Gate`]: dropping it lets them in.
#[must_use = "the holds are let in where the guard is dropped"]
struct HoldsBack<'a>(&'a Gate);

impl Drop for HoldsBack<'_> {
    fn drop(&mut self) {
        self.0.state().holding = false;
        self.0.opened.notify_all();
    }
}

/// The `release` calls held back at a [`Gate`]: dropping it lets them in.
#[must_use = "the releases are let in where the guard is dropped"]
struct ReleasesBack<'a>(&'a Gate);

impl Drop for ReleasesBack<'_> {
    fn drop(&mut self) {
        self.0.state().releasing = None;
        self.0.opened.notify_all();
    }
}

/// A `pinned` call, by its hold and whether it answered `Failed`, or a `newest` call.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Look {
    Pinned { hold: u64, failed: bool },
    Newest(AssetId),
}

/// Records a step of the store on the calling thread.
fn step_on_thread(state: &mut Gated, step: &'static str) {
    state.steps.push((step, std::thread::current().name().map(str::to_owned)));
}

/// A look answered as a store answers `pinned` by `resolve`'s rule alone (C15): the first
/// look at a hold naming both [`bad`] assets, made while the higher has failed and the lower
/// is still loading, answers the higher's failure. Inside that call, after the answer is
/// made, the gate lets the lower's load end and waits for its failure.
struct BeforeAmendment {
    faults: Arc<Faults>,
    /// The failure that look answered.
    answered: Option<AssetFailure>,
}

impl Gate {
    fn state(&self) -> std::sync::MutexGuard<'_, Gated> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn close(&self, asset: AssetId) {
        self.state().closed.insert(asset);
    }

    fn open(&self, asset: AssetId) {
        let mut state = self.state();
        state.closed.remove(&asset);
        state.moves += 1;
    }

    /// The log of `hold` and `release` calls.
    fn log(&self) -> Vec<(bool, AssetSet)> {
        self.state().log.clone()
    }

    /// The live holds whose set names `asset`.
    fn naming(&self, asset: AssetId) -> usize {
        self.state().sets.values().filter(|(set, _)| set.contains(asset)).count()
    }

    /// The sets of the holds that have answered, in the order they first did.
    fn returned(&self) -> Vec<AssetSet> {
        self.state().returned.clone()
    }

    /// Keeps every `hold` call waiting from now until the guard is dropped, a failed
    /// assertion included: a call left waiting here would keep the executor from ending.
    fn hold_back(&self) -> HoldsBack<'_> {
        self.state().holding = true;
        HoldsBack(self)
    }

    /// The `hold` calls made so far, those waiting at the gate among them.
    fn holds(&self) -> u64 {
        self.state().holds
    }

    /// The `hold` calls waiting at the gate now.
    fn held_back(&self) -> u64 {
        self.state().held_back
    }

    /// The `release` calls made so far.
    fn releases(&self) -> u64 {
        self.state().releases
    }

    /// Keeps every `release` call of the holds `kept` names waiting from now until the
    /// guard is dropped, a failed assertion included. Each keeps the worker it runs on.
    fn hold_releases_back(&self, kept: Kept) -> ReleasesBack<'_> {
        self.state().releasing = Some(kept);
        ReleasesBack(self)
    }

    /// The holds whose `release` calls wait at the gate now, in the order the store gave
    /// them.
    fn releases_held_back(&self) -> Vec<u64> {
        self.state().releases_held_back.iter().copied().collect()
    }

    /// Lets the `release` call of `hold` in, the others kept as they are.
    fn let_by(&self, hold: u64) {
        self.state().let_by.insert(hold);
        self.opened.notify_all();
    }

    /// Answers the next look that meets [`BeforeAmendment`]'s case as it says.
    fn answer_before_amendment(&self, faults: &Arc<Faults>) {
        let faults = Arc::clone(faults);
        self.state().before_amendment = Some(BeforeAmendment { faults, answered: None });
    }

    /// The failure the look [`BeforeAmendment`] made answered, once it has.
    fn answered_before_amendment(&self) -> Option<AssetFailure> {
        self.state().before_amendment.as_ref().and_then(|before| before.answered)
    }

    fn as_before_amendment(
        &self,
        set: &AssetSet,
        answer: Readiness<PinnedTable>,
    ) -> Readiness<PinnedTable> {
        let [lower, higher] = bad_tags();
        let mut state = self.state();
        let Some(before) = &mut state.before_amendment else { return answer };
        if before.answered.is_some()
            || !matches!(answer, Readiness::Pending)
            || !(set.contains(bad(lower)) && set.contains(bad(higher)))
        {
            return answer;
        }
        let Readiness::Failed(failure) = self.inner.newest(bad(higher)) else { return answer };
        if !matches!(self.inner.newest(bad(lower)), Readiness::Pending) {
            return answer;
        }
        before.answered = Some(failure);
        let faults = Arc::clone(&before.faults);
        drop(state);
        faults.open(lower);
        eventually(|| matches!(self.inner.newest(bad(lower)), Readiness::Failed(_)));
        Readiness::Failed(failure)
    }

    /// Opens `asset`, closed, inside the next `pinned` that answers `Pending` for it, just
    /// after the answer is made.
    fn publish_after_pending(&self, asset: AssetId) {
        self.state().publish_after_pending = Some(asset);
    }
}

impl PublishedAssets for Gate {
    fn request(&self, id: AssetId, version: AssetVersion, priority: LoadPriority) {
        step_on_thread(&mut self.state(), "request");
        self.inner.request(id, version, priority);
    }

    fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
        self.inner.get(id, version)
    }
}

impl AssetCatalog for Gate {
    fn request_newest(&self, id: AssetId, priority: LoadPriority) {
        step_on_thread(&mut self.state(), "request_newest");
        self.inner.request_newest(id, priority);
    }

    fn newest(&self, id: AssetId) -> Readiness<UntypedHandle> {
        self.state().looks.push(Look::Newest(id));
        let answer = if self.state().closed.contains(&id) {
            Readiness::Pending
        } else {
            self.inner.newest(id)
        };
        if [bad(1), bad(2)].contains(&id) {
            self.state().newest_of_bad.push((id, matches!(answer, Readiness::Pending)));
        }
        answer
    }

    fn resolve(&self, set: &AssetSet) -> Readiness<VersionTable> {
        self.inner.resolve(set)
    }

    fn generation(&self) -> u64 {
        let mut state = self.state();
        state.generations += 1;
        self.inner.generation() + state.moves
    }
}

impl AssetResidency for Gate {
    fn hold(&self, set: &AssetSet, priority: LoadPriority) -> HoldId {
        let mut state = self.state();
        step_on_thread(&mut state, "hold");
        state.holds += 1;
        state.held_back += 1;
        while state.holding {
            state = self.opened.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        state.held_back -= 1;
        drop(state);
        let hold = self.inner.hold(set, priority);
        let mut state = self.state();
        state.sets.insert(hold.to_bits(), (set.clone(), false));
        state.log.push((true, set.clone()));
        hold
    }

    fn hold_table(&self, _: &VersionTable, _: LoadPriority) -> HoldId {
        unimplemented!("the streaming driver holds sets alone, and the gate records sets")
    }

    fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
        let mut state = self.state();
        let (set, _) = state.sets.get(&hold.to_bits())?;
        let closed = set.iter().any(|asset| state.closed.contains(&asset));
        let publish = state.publish_after_pending.filter(|&asset| set.contains(asset));
        let set = set.clone();
        drop(state);
        let answer = if closed { Readiness::Pending } else { self.inner.pinned(hold)? };
        let answer = self.as_before_amendment(&set, answer);
        if closed && let Some(asset) = publish {
            self.state().publish_after_pending = None;
            self.open(asset);
        }
        let failed = matches!(answer, Readiness::Failed(_));
        self.state().looks.push(Look::Pinned { hold: hold.to_bits(), failed });
        if !matches!(answer, Readiness::Pending) {
            state = self.state();
            let state = &mut *state;
            if let Some((set, answered)) = state.sets.get_mut(&hold.to_bits())
                && !*answered
            {
                *answered = true;
                state.returned.push(set.clone());
            }
        }
        Some(answer)
    }

    fn release(&self, hold: HoldId) -> Result<()> {
        let mut state = self.state();
        step_on_thread(&mut state, "release");
        let set = state.sets.remove(&hold.to_bits()).map(|(set, _)| set);
        let id = hold.to_bits();
        let gated = |state: &Gated| {
            let kept = state.releasing.as_ref().zip(set.as_ref());
            !state.let_by.contains(&id) && kept.is_some_and(|(kept, set)| kept.keeps(set))
        };
        if let Some(set) = &set {
            state.log.push((false, set.clone()));
        }
        state.releases += 1;
        state.releases_held_back.insert(id);
        while gated(&state) {
            state = self.opened.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        state.releases_held_back.remove(&id);
        drop(state);
        self.inner.release(hold)
    }

    fn unload(&self, id: AssetId, version: AssetVersion) {
        step_on_thread(&mut self.state(), "unload");
        self.inner.unload(id, version);
    }

    fn set_budgets(&self, budgets: Budgets) {
        step_on_thread(&mut self.state(), "set_budgets");
        self.inner.set_budgets(budgets);
    }

    fn stats(&self) -> ResidencyStats {
        self.inner.stats()
    }
}

/// What keeps the store's own loads in flight. While it is closed the loader `content`
/// registers for the blob kind does not return, so a blob's load that the store accepted
/// stays accepted, charged and unpublished, and every lookup answers as the store does for
/// a load in flight. A [`Gate`] cannot stand in for it: a hold the gate delays is `Pending`
/// by the gate's own rule, whatever the store behind it would say.
#[derive(Default)]
struct Loads {
    closed: Mutex<bool>,
    opened: Condvar,
    /// Each blob dropped: its first byte and the name of the thread it was dropped on.
    dropped: Mutex<Vec<(u8, Option<String>)>>,
}

impl Loads {
    fn closed(&self) -> std::sync::MutexGuard<'_, bool> {
        self.closed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Closes the loads until the guard is dropped, a failed assertion included: a
    /// loader left waiting here would keep the test's executor from ending.
    fn close(&self) -> Closed<'_> {
        *self.closed() = true;
        Closed(self)
    }

    /// Returns once the loads are open: the first thing the blob kind's loader does.
    fn wait(&self) {
        let mut closed = self.closed();
        while *closed {
            closed = self.opened.wait(closed).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// [`Loads`] closed: dropping it opens them and wakes every loader that waits.
#[must_use = "the loads open again where the guard is dropped"]
struct Closed<'a>(&'a Loads);

impl Drop for Closed<'_> {
    fn drop(&mut self) {
        *self.0.closed() = false;
        self.0.opened.notify_all();
    }
}

/// The length of each blob `content` cooks: many times an empty baseline's cooked bytes, so
/// that a memory budget with half of it to spare admits a region's baseline and refuses
/// the region's own blob.
const BLOB_BYTES: u64 = 64 * 1024;

/// A cooked world in a gated store, and what a driver over it is built with.
struct Content {
    cooked: CookedWorld,
    gate: Arc<Gate>,
    /// Open unless a test closes it.
    loads: Arc<Loads>,
    /// The loads of [`bad`] assets, each open unless a test closes it.
    faults: Arc<Faults>,
    schemas: Arc<SchemaTable>,
    migrations: Arc<Migrations>,
    /// Each region's baseline, as cooked.
    baselines: BTreeMap<RegionId, Arc<Baseline>>,
    /// The store behind the gate, for a test that mounts another pack, and the directory
    /// its packs are in.
    store: Arc<Store>,
    dir: PathBuf,
    /// The store's own executor and pool, which outlive every driver of the test.
    _store: (Executor, Io),
}

impl Content {
    /// Mounts a pack that holds [`shared`] at another version, as a later cook does: every
    /// hold that names it comes to answer with the new version, each at its next look.
    fn publish_shared_again(&self) {
        self.publish_shared(1);
    }

    /// [`Self::publish_shared_again`], each byte of the blob `fill`: each `fill` is a
    /// version of its own.
    fn publish_shared(&self, fill: u8) {
        let mut pack = PackBuilder::new();
        let bytes = vec![fill; usize::try_from(BLOB_BYTES).unwrap()];
        pack.add(shared(), &CookedAsset::new::<Blob>(bytes, []), Storage::Raw).unwrap();
        let path = self.dir.join(format!("shared-{fill}.pack"));
        let (executor, io) = &self._store;
        executor.block_on(io.replace(path.clone(), pack.finish().unwrap())).unwrap();
        executor.block_on(self.store.mount(path)).unwrap();
    }
}

/// The blob kind: bytes the store charges and no reader looks into. A blob records its
/// drop in its loader's [`Loads`].
struct Blob {
    fill: u8,
    loads: Arc<Loads>,
}

impl Drop for Blob {
    fn drop(&mut self) {
        let thread = std::thread::current().name().map(str::to_owned);
        let mut dropped = self.loads.dropped.lock().unwrap_or_else(PoisonError::into_inner);
        dropped.push((self.fill, thread));
    }
}

impl Asset for Blob {
    const KIND: AssetKind = AssetKind::from_name("stream_test/blob");
    const FORMAT_VERSION: u32 = 1;
}

/// The blob kind's loader, which waits for [`Content::loads`] before it returns.
struct BlobLoader(Arc<Loads>);

impl Loader for BlobLoader {
    type Asset = Blob;

    fn load(&self, bytes: &[u8], _: &[AssetId]) -> Result<Blob> {
        self.0.wait();
        Ok(Blob { fill: bytes.first().copied().unwrap_or(0), loads: Arc::clone(&self.0) })
    }
}

fn blob() -> CookedAsset {
    CookedAsset::new::<Blob>(vec![0; usize::try_from(BLOB_BYTES).unwrap()], [])
}

/// The one asset region `region`'s baseline names that no other region's does.
fn asset_of(region: RegionId) -> AssetId {
    AssetId::from_name(&format!("stream_test/{}", region.0))
}

/// The asset every region's baseline names.
fn shared() -> AssetId {
    AssetId::from_name("stream_test/shared")
}

/// An asset no baseline names, published: what a migrated resident brings.
fn stray() -> AssetId {
    AssetId::from_name("stream_test/stray")
}

/// A second such asset.
fn spare() -> AssetId {
    AssetId::from_name("stream_test/spare")
}

/// An asset no pack names, one for each region: what a resident names that the store
/// cannot give.
fn missing(region: RegionId) -> AssetId {
    AssetId::from_name(&format!("stream_test/missing/{}", region.0))
}

/// One of two published assets whose loads fail (`InvalidData`) once [`Faults`] lets them,
/// named by no baseline: what a resident brings that the store cannot load.
fn bad(tag: u8) -> AssetId {
    AssetId::from_name(&format!("stream_test/bad/{tag}"))
}

/// The two [`bad`] tags, the lower ID's first.
fn bad_tags() -> [u8; 2] {
    if bad(1) < bad(2) { [1, 2] } else { [2, 1] }
}

/// The kind of [`bad`] assets, whose loader fails.
struct BadAsset;

impl Asset for BadAsset {
    const KIND: AssetKind = AssetKind::from_name("stream_test/bad");
    const FORMAT_VERSION: u32 = 1;
}

/// What keeps each [`bad`] asset's load from ending, by its tag, its one byte.
#[derive(Default)]
struct Faults {
    closed: Mutex<BTreeSet<u8>>,
    opened: Condvar,
}

impl Faults {
    fn closed(&self) -> std::sync::MutexGuard<'_, BTreeSet<u8>> {
        self.closed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Closes both tags until the guard is dropped, a failed assertion included.
    fn close(&self) -> FaultsClosed<'_> {
        self.closed().extend([1, 2]);
        FaultsClosed(self)
    }

    fn open(&self, tag: u8) {
        self.closed().remove(&tag);
        self.opened.notify_all();
    }
}

/// [`Faults`] closed: dropping it opens both tags.
#[must_use = "the faults open again where the guard is dropped"]
struct FaultsClosed<'a>(&'a Faults);

impl Drop for FaultsClosed<'_> {
    fn drop(&mut self) {
        self.0.open(1);
        self.0.open(2);
    }
}

/// The bad kind's loader: waits for its asset's tag, then fails.
struct BadLoader(Arc<Faults>);

impl Loader for BadLoader {
    type Asset = BadAsset;

    fn load(&self, bytes: &[u8], _: &[AssetId]) -> Result<BadAsset> {
        let mut closed = self.0.closed();
        while closed.contains(&bytes[0]) {
            closed = self.0.opened.wait(closed).unwrap_or_else(PoisonError::into_inner);
        }
        Err(Error::new(ErrorKind::InvalidData, "a bad asset"))
    }
}

/// A kind `lactose_app::simulation_loaders` names, published from the index with no
/// loader registered, under this ID, which the set of the region [`content_naming`] is
/// given names.
fn unloadable() -> AssetId {
    AssetId::from_name("stream_test/unloadable")
}

/// Cooks `regions` into a pack, region `i` at cell `(i, 0)`, each an empty baseline
/// whose set is `asset_of` it and `shared`, with `stray` and `unloadable` published beside
/// them and no `missing` asset named anywhere; the layout names every region; the store
/// over the pack is behind a [`Gate`], its index fixed before anything is asked of it and
/// its memory budget unbounded, as `Lockstep` asks. Each `asset_of`, `shared` and `stray`
/// is a blob of the kind `stream_test/blob`, [`BLOB_BYTES`] long, whose loader waits for
/// [`Content::loads`] before it returns. Schemas of [`registry`].
fn content(regions: &[RegionId]) -> Content {
    content_naming(regions, &[])
}

/// [`content`], with the set of each region of `naming` naming its asset too.
fn content_naming(regions: &[RegionId], naming: &[(RegionId, AssetId)]) -> Content {
    let schemas = Arc::new(SchemaTable::from_registry(&registry()).unwrap());
    let migrations = Arc::new(Migrations::new());
    let mut assets: Vec<(AssetId, CookedAsset)> = Vec::new();
    for id in [shared(), stray(), spare()] {
        assets.push((id, blob()));
    }
    for tag in [1, 2] {
        assets.push((bad(tag), CookedAsset::new::<BadAsset>(vec![tag], [])));
    }
    // An anim clip's kind, which the test's store has no loader for: index-only.
    let clip = CookedAsset::new::<lactose_anim::Clip>(vec![1, 2, 3, 4], []);
    assets.push((unloadable(), clip));
    let mut baselines = BTreeMap::new();
    let mut entries = Vec::new();
    for (cell, &region) in regions.iter().enumerate() {
        assets.push((asset_of(region), blob()));
        let mut set = AssetSet::from_iter([asset_of(region), shared()]);
        for &(_, asset) in naming.iter().filter(|&&(named, _)| named == region) {
            set.insert(asset);
        }
        let baseline = Arc::new(Baseline::from_rows(set, [], []).unwrap());
        assets.push(RegionBaseline::cook(&baseline));
        entries.push(LayoutEntry {
            region: region.0,
            x: i32::try_from(cell).unwrap(),
            y: 0,
            seed: 100 + region.0,
            baseline: baseline.content_hash(),
        });
        baselines.insert(region, baseline);
    }
    let layout = RegionLayout::from_entries(entries).unwrap();
    assets.push(layout.cook());
    let mut pack = PackBuilder::new();
    for (id, cooked) in &assets {
        pack.add(*id, cooked, Storage::Raw).unwrap();
    }
    let pack = pack.finish().unwrap();

    // Three background workers, never the host's count, which is one or two on a CPU of
    // one kind of core: a `BadLoader` or `BlobLoader` call keeps its worker while its gate
    // is closed, two may be held at once, and the load that opens them needs a third.
    let workers = Workers { background_workers: Some(3), ..Workers::default() };
    let executor = start_executor(workers).unwrap();
    let platform = executor.platform().as_ref();
    let io = Io::start(platform, IoConfig::for_platform(platform)).unwrap();
    // A test is a process of its own under nextest, and two processes never replace into
    // one directory (`Io::replace`).
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("stream")
        .join(std::process::id().to_string());
    executor.block_on(io.create_dir_all(dir.clone())).unwrap();
    let path = dir.join("content.pack");
    executor.block_on(io.replace(path.clone(), pack)).unwrap();
    let loads = Arc::new(Loads::default());
    let faults = Arc::new(Faults::default());
    let loaders = vec![
        ErasedLoader::new(BadLoader(Arc::clone(&faults))),
        ErasedLoader::new(BlobLoader(Arc::clone(&loads))),
        ErasedLoader::new(RegionLayoutLoader),
    ];
    let store = Arc::new(Store::new(executor.clone(), io.clone(), loaders).unwrap());
    // The index is fixed before anything is asked of the store.
    executor.block_on(store.mount(path)).unwrap();
    store.request_newest(RegionLayout::ID, LoadPriority(255));
    executor.block_on(store.settled());
    let Readiness::Ready(layout) = store.newest(RegionLayout::ID) else {
        panic!("the layout is published");
    };
    let layout = layout.downcast::<RegionLayout>().unwrap();
    let gate =
        Arc::new(Gate { inner: store.clone(), state: Mutex::default(), opened: Condvar::new() });
    let cooked = CookedWorld { store: Arc::clone(&gate) as Arc<dyn AssetResidency>, layout };
    let _store = (executor, io);
    Content { cooked, gate, loads, faults, schemas, migrations, baselines, store, dir, _store }
}

/// The ID of `region`'s baseline in `content`, the one asset of its load's first hold.
fn baseline_of(content: &Content, region: RegionId) -> AssetId {
    RegionBaseline::id(content.baselines[&region].content_hash())
}

fn executor() -> Executor {
    start_executor(Workers { frame_workers: Some(2), ..Workers::default() }).unwrap()
}

/// A driver over `content` whose config names `pace`. No test of this file steps a world,
/// so the pace changes nothing the driver does here: it says which kind of session the
/// test's polls stand for. `Lockstep` where a test compares what a wait put into its
/// frame. `Free` where it delays an asset past a frame, which a `Lockstep` step would
/// wait out, and where it reads a probe or has the store's memory budget refuse, under
/// neither of which `Lockstep`'s claim holds (`README.md`, "Streaming", *Determinism*).
fn driver(
    executor: &Executor,
    content: &Content,
    budget: StreamBudget,
    probe: Option<fn(AllocTag) -> u64>,
    pace: StreamPace,
) -> Streamer {
    let config = StreamConfig { budget, probe, pace };
    let (schemas, migrations) = (Arc::clone(&content.schemas), Arc::clone(&content.migrations));
    Streamer::new(executor, content.cooked.clone(), schemas, migrations, config, BTreeMap::new())
}

/// `Lockstep`'s wait, as `Server::step` makes it, and for a `Free` test the frames a world
/// would step until the driver is settled, folded into one input: polls into the one
/// frame until then, and orders what the polls reported, since the order in which they
/// reported it follows the order work ended in: the regions that entered ascending, the
/// refusals by region and, for one region, as they arose, and the failures by asset,
/// version and kind. `open` is called before the first poll for whose number `held`
/// answers `false`, and the wait does not end before it: how a test keeps a gate closed
/// inside a wait. Returns what the wait did.
fn settle_after(
    driver: &mut Streamer,
    input: &mut TickInput,
    held: impl Fn(u32) -> bool,
    open: impl FnOnce(),
) -> StreamFrame {
    let mut all = StreamFrame::default();
    let mut open = Some(open);
    for polls in 1..=5_000 {
        if !held(polls)
            && let Some(open) = open.take()
        {
            open();
        }
        let mut frame = driver.poll(input).unwrap();
        all.entered.append(&mut frame.entered);
        all.refusals.append(&mut frame.refusals);
        if open.is_none() && driver.settled() {
            all.entered.sort_unstable();
            all.refusals.sort_by_key(region_of);
            input.failures.sort_by_key(|failure| {
                let version = failure.version.map_or(0, AssetVersion::to_bits);
                (failure.id, version, failure.kind.to_u8())
            });
            return all;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("the driver did not settle");
}

fn settle(driver: &mut Streamer, input: &mut TickInput) -> StreamFrame {
    settle_after(driver, input, |_| false, || ())
}

fn region_of(refusal: &StreamRefusal) -> RegionId {
    match *refusal {
        StreamRefusal::Regions { region, .. }
        | StreamRefusal::HostBytes { region, .. }
        | StreamRefusal::Store { region, .. }
        | StreamRefusal::Scene { region, .. }
        | StreamRefusal::Loader { region, .. }
        | StreamRefusal::Load { region, .. } => region,
    }
}

/// What `Server::step` tells the driver after a step whose sync point loaded every bundle
/// of `input`.
fn accept(driver: &mut Streamer, input: &TickInput) {
    for (&region, bundle) in &input.loaded {
        driver.accepted(region, Arc::clone(&bundle.baseline));
    }
}

/// Polls `frames` times, a millisecond apart, into `input`: a driver that is waiting.
fn wait(driver: &mut Streamer, input: &mut TickInput, frames: u32) {
    for _ in 0..frames {
        let frame = driver.poll(input).unwrap();
        assert!(frame.refusals.is_empty(), "{:?}", frame.refusals);
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Polls into `input`, a millisecond apart and with nothing to report, until `done`.
fn wait_until(driver: &mut Streamer, input: &mut TickInput, done: impl Fn() -> bool) {
    for _ in 0..5_000 {
        if done() {
            return;
        }
        wait(driver, input, 1);
    }
    panic!("what the test waited for did not come");
}

fn near(distance: u32) -> RegionUrgency {
    RegionUrgency { priority: 0, distance }
}

/// Waits, a millisecond apart, until `done`, polling nothing: what a test does once its
/// driver is gone.
fn eventually(done: impl Fn() -> bool) {
    for _ in 0..5_000 {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("what the test waited for did not come");
}

/// Decision 5.11 and the plan's proof for `stream-impl`: a region never enters before its
/// set is published, shown by delaying one asset.
#[test]
fn a_region_does_not_enter_before_its_set_is_pinned() {
    let content = content(&[A]);
    let executor = executor();
    let mut driver = driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Free);
    content.gate.close(asset_of(A));
    driver.request(A, near(1));

    let mut input = TickInput::default();
    wait(&mut driver, &mut input, 50);
    assert!(input.loaded.is_empty() && !driver.settled(), "the baseline alone is not the set");

    content.gate.open(asset_of(A));
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.entered, [A]);
    let bundle = &input.loaded[&A];
    let table = bundle.assets.as_ref().expect("a region enters with its table").table();
    assert!(table.get(asset_of(A)).is_some());
    assert_eq!(bundle.baseline.content_hash(), content.baselines[&A].content_hash());
    assert_eq!(driver.stats().entered, 1);
}

/// Everything of one bundle that a frame holds, as values that compare.
#[derive(PartialEq, Eq, Debug)]
struct Entered {
    seed: u64,
    mode: RegionMode,
    baseline: u64,
    overlay: Option<u64>,
    resources: Vec<ComponentData>,
    transient_resources: Vec<ComponentKey>,
    table: Option<VersionTable>,
}

/// Everything one step is given and told: the frame the wait filled, whole, and what the
/// wait reported.
#[derive(PartialEq, Eq, Debug)]
struct Step {
    loaded: BTreeMap<RegionId, Entered>,
    assets: BTreeMap<RegionId, VersionTable>,
    failures: Vec<AssetFailure>,
    unloaded: BTreeSet<RegionId>,
    frame: StreamFrame,
}

fn step_of(input: &TickInput, frame: StreamFrame) -> Step {
    let entered = |bundle: &lactose_sim::RegionBundle| Entered {
        seed: bundle.seed,
        mode: bundle.mode,
        baseline: bundle.baseline.content_hash(),
        overlay: bundle.overlay.as_ref().map(|overlay| overlay.digest()),
        resources: bundle.resources.clone(),
        transient_resources: bundle.transient_resources.clone(),
        table: bundle.assets.as_ref().map(|pinned| pinned.table().clone()),
    };
    Step {
        loaded: input.loaded.iter().map(|(&region, bundle)| (region, entered(bundle))).collect(),
        assets: input.assets.iter().map(|(&r, pinned)| (r, pinned.table().clone())).collect(),
        failures: input.failures.clone(),
        unloaded: input.unloaded.clone(),
        frame,
    }
}

/// One session of five steps over three regions under a regions budget of two, with every
/// hold on a set of region `last` answering last in each wait: the gate keeps
/// `asset_of(last)` closed for the first fifty polls of every wait, and in the first wait
/// until the other region's set has answered as well, and every such set names it.
/// Returns each step, and which of `A` and `B` had a hold on its set answer first.
fn session_with_last(last: RegionId) -> (Vec<Step>, RegionId) {
    let content = content(&[A, B, C]);
    let executor = executor();
    let budget = StreamBudget { regions: 2, ..StreamBudget::UNBOUNDED };
    let mut driver = driver(&executor, &content, budget, None, StreamPace::Lockstep);
    let other = if last == A { B } else { A };
    let answered = || content.gate.returned().iter().any(|set| set.contains(asset_of(other)));
    let mut steps = Vec::new();
    let mut step = |driver: &mut Streamer| {
        let mut input = TickInput::default();
        content.gate.close(asset_of(last));
        let held = |polls: u32| polls <= 50 || (steps.is_empty() && !answered());
        let open = || content.gate.open(asset_of(last));
        let frame = settle_after(driver, &mut input, held, open);
        accept(driver, &input);
        steps.push(step_of(&input, frame));
    };

    // The least urgent is asked for first, and is the one the budget holds back.
    driver.request(C, near(3));
    driver.request(B, near(2));
    driver.request(A, near(1));
    step(&mut driver);

    // A resident brings each region an asset its table lacks: a later table for each.
    for region in [B, A] {
        let assets = AssetSet::from_iter([stray()]);
        driver.widen(ResidentAssets { tick: Tick(1), region, assets });
    }
    step(&mut driver);

    // And one the store cannot give: two failures in one wait, and no table moves.
    for region in [B, A] {
        let assets = AssetSet::from_iter([missing(region)]);
        driver.widen(ResidentAssets { tick: Tick(2), region, assets });
    }
    step(&mut driver);

    // A unloads and is wanted again at once: its records first, then its load from them,
    // ahead of C, which still waits.
    driver.unloaded(export_of(A, &content.baselines[&A]));
    driver.request(A, near(1));
    step(&mut driver);

    // B goes for good, and C has room at last.
    driver.unloaded(export_of(B, &content.baselines[&B]));
    step(&mut driver);

    let first = content
        .gate
        .returned()
        .iter()
        .find_map(|set| [A, B].into_iter().find(|&region| set.contains(asset_of(region))))
        .expect("a hold on a region's set answered");
    (steps, first)
}

/// *Determinism*: the frames of a `Lockstep` session, and what each wait reports, are the
/// same whichever region's holds answer last. The two sessions differ in nothing else, and
/// the gate shows that they did differ in that.
#[test]
fn the_order_loads_end_in_does_not_reach_a_lockstep_frame() {
    let (with_a_last, first_a) = session_with_last(A);
    let (with_b_last, first_b) = session_with_last(B);
    assert_eq!((first_a, first_b), (B, A), "the two sessions' holds answered in opposite orders");

    let [loads, widens, fails, reload, last] = &with_a_last[..] else {
        panic!("five steps: {with_a_last:?}");
    };
    assert_eq!(loads.frame.entered, [A, B]);
    assert_eq!(loads.frame.refusals, [StreamRefusal::Regions { region: C, budget: 2 }]);
    assert!(loads.loaded.values().all(|entered| entered.table.is_some()));
    assert_eq!(widens.assets.keys().copied().collect::<Vec<_>>(), [A, B]);
    assert!(widens.assets.values().all(|table| table.get(stray()).is_some()));
    let mut failed = [missing(A), missing(B)];
    failed.sort_unstable();
    assert_eq!(fails.failures.iter().map(|failure| failure.id).collect::<Vec<_>>(), failed);
    assert!(fails.assets.is_empty() && fails.frame.refusals.is_empty());
    assert_eq!(reload.frame.entered, [A], "the more urgent of the two that waited");
    assert!(reload.frame.refusals.is_empty(), "C's refusal is reported once");
    assert_eq!(last.frame.entered, [C]);

    assert_eq!(with_a_last, with_b_last);
}

/// Decision 5.14: the regions budget refuses with a value and a counter, the less urgent
/// request waits whichever was made first, and it starts when a region goes.
#[test]
fn the_regions_budget_refuses_the_least_urgent_and_tries_again() {
    let content = content(&[A, B]);
    let executor = executor();
    let budget = StreamBudget { regions: 1, ..StreamBudget::UNBOUNDED };
    let mut driver = driver(&executor, &content, budget, None, StreamPace::Lockstep);
    driver.request(B, near(3));
    driver.request(A, near(1));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.entered, [A], "the nearer region is the one that loads");
    assert_eq!(frame.refusals, [StreamRefusal::Regions { region: B, budget: 1 }]);
    assert_eq!((driver.stats().refused_regions, driver.stats().resident), (1, 1));
    accept(&mut driver, &input);

    // A unloads: an empty world's export of it is enough for the diff.
    driver.unloaded(export_of(A, &content.baselines[&A]));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.entered, [B]);
    assert!(frame.refusals.is_empty(), "a refusal is reported once");
    assert!(matches!(driver.stored().get(&A), Some(StoredRegion::Records { .. })));
    assert_eq!(driver.stats().resident_peak, 1);
}

/// The count a start is compared at holds a diff that has ended until the poll takes it back,
/// after its starts, and `resident_peak` is that count: the least budget that refuses nothing.
#[test]
fn the_highest_count_is_the_one_a_start_was_compared_at() {
    let content = content(&[A, B]);
    // One background worker runs what it is given in the order it was given.
    let workers = Workers { background_workers: Some(1), ..Workers::default() };
    let executor = start_executor(workers).unwrap();
    let asked_as_a_diff_ends = |regions: u32| {
        let budget = StreamBudget { regions, ..StreamBudget::UNBOUNDED };
        let mut driver = driver(&executor, &content, budget, None, StreamPace::Free);
        driver.request(A, near(1));
        let mut input = TickInput::default();
        assert_eq!(settle(&mut driver, &mut input).entered, [A]);
        accept(&mut driver, &input);
        assert_eq!(driver.stats().resident_peak, 1);

        driver.unloaded(export_of(A, &content.baselines[&A]));
        executor.block_on(executor.spawn(WorkerClass::Background, async {})).unwrap();
        driver.request(B, near(1));
        let frame = driver.poll(&mut TickInput::default()).unwrap();
        assert_eq!(driver.stats().unloaded, 1, "the diff had ended before the poll");
        (frame.refusals, driver.stats())
    };

    let (refusals, stats) = asked_as_a_diff_ends(2);
    assert!(refusals.is_empty(), "{refusals:?}");
    assert_eq!((stats.resident, stats.resident_peak), (1, 2), "B, and A beside it at the start");
    let (refusals, stats) = asked_as_a_diff_ends(stats.resident_peak - 1);
    assert_eq!(refusals, [StreamRefusal::Regions { region: B, budget: 1 }]);
    assert_eq!((stats.resident, stats.resident_peak), (0, 1));
}

/// The components every world maintains, and the one a resident names an asset by.
fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register::<InRegion>().unwrap();
    registry.register::<OwnedBy>().unwrap();
    registry.register::<ClaimedBy>().unwrap();
    registry.register::<PredictedOrigin>().unwrap();
    registry.register::<MeshInstance>().unwrap();
    registry
}

/// What a resident that names `asset` carries.
fn mesh(asset: AssetId) -> MeshInstance {
    MeshInstance::new(AssetRef::<MeshAsset>::new(asset))
}

/// An empty world's export of `region` over `baseline`.
fn export_of(region: RegionId, baseline: &Baseline) -> RegionExport {
    export_naming(region, baseline, None)
}

/// [`export_of`], a resident of the region naming `named`.
fn export_naming(region: RegionId, baseline: &Baseline, named: Option<AssetId>) -> RegionExport {
    let mut world = WorldBuilder::new(WorldKind::Server, Arc::new(registry())).build().unwrap();
    world.create_region(RegionConfig { id: region, seed: 1, mode: RegionMode::Frozen }).unwrap();
    world.load_region(region, baseline, None).unwrap();
    if let Some(asset) = named {
        let key = StableKey::Net(world.allocate_net_id().unwrap());
        world.spawn(key, region, (mesh(asset),)).unwrap();
    }
    RegionExport { region, rows: world.export_region(region).unwrap() }
}

/// What the probe below reads under `AllocTag::Ecs`. A test is a process of its own under
/// nextest, so nothing else moves it.
static LIVE: AtomicU64 = AtomicU64::new(0);

fn probe(tag: AllocTag) -> u64 {
    if tag == AllocTag::Ecs { LIVE.load(Ordering::Relaxed) } else { 0 }
}

/// Decision 5.14: a region's budget in host bytes by tag, measured from the floor the
/// driver sampled when it was built, in arithmetic that saturates, and read again at each
/// poll.
#[test]
fn the_region_budget_refuses_by_tag() {
    let content = content(&[A, B]);
    let executor = executor();
    let mut region_bytes = [u64::MAX; AllocTag::COUNT];
    region_bytes[AllocTag::Ecs as usize] = 999;
    let budget = StreamBudget { region_bytes, ..StreamBudget::UNBOUNDED };
    LIVE.store(4096, Ordering::Relaxed);
    let mut driver = driver(&executor, &content, budget, Some(probe), StreamPace::Free);
    // The process has grown by 1000 bytes of `Ecs` with no region resident: one region's
    // share is 999.
    LIVE.store(5096, Ordering::Relaxed);
    driver.request(A, near(1));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    let over = StreamRefusal::HostBytes { region: A, tag: AllocTag::Ecs, live: 1000, limit: 999 };
    assert_eq!(frame.refusals, [over]);
    assert!(input.loaded.is_empty());
    assert_eq!(driver.stats().refused_host_bytes, 1);

    // The reading falls with no region let go, below the floor itself: the next poll
    // reads it, as zero, and the region loads. Nothing is reported a second time.
    LIVE.store(100, Ordering::Relaxed);
    let frame = settle(&mut driver, &mut input);
    assert_eq!((frame.entered, frame.refusals), (vec![A], vec![]));
    accept(&mut driver, &input);

    // With a region resident, a tag with no limit still has none: its product saturates.
    // `Ecs` has room for two regions' share now.
    LIVE.store(4096 + 1998, Ordering::Relaxed);
    driver.request(B, near(1));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert_eq!((frame.entered, frame.refusals), (vec![B], vec![]));
    assert_eq!(driver.stats().refused_host_bytes, 1);
}

/// A store's own budget refusal is a hold's failure: reported to the world once, as
/// architecture section 14's event, and tried again when the driver has let another
/// region go, and not before.
///
/// The refusal is the store's own, by its memory budget; the gate delays and refuses
/// nothing. The retried load is then kept in flight inside the store over many polls,
/// where `newest` still answers the failure of the try before. The region enters only
/// over a store that answers a hold taken to try again `Pending` (D173 as amended with
/// D175, "A hold's own loads"): over one that answers `pinned` by `resolve`'s rule alone
/// the driver reads the old failure as the retry's and releases, and the store cancels
/// the retry.
#[test]
fn a_stores_refusal_is_reported_once_and_tried_again() {
    let content = content(&[A, B]);
    let executor = executor();
    let mut driver = driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Free);
    let store = &content.cooked.store;
    driver.request(B, near(1));
    let mut input = TickInput::default();
    settle(&mut driver, &mut input);
    accept(&mut driver, &input);

    // Room for what B keeps and for A's baseline, and none for A's own blob.
    let room = store.stats().charged_bytes + BLOB_BYTES / 2;
    let memory = MemoryBudget { resident_bytes: room };
    store.set_budgets(Budgets { memory, ..Budgets::UNBOUNDED });
    driver.request(A, near(1));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    let [StreamRefusal::Store { region: A, failure }] = frame.refusals[..] else {
        panic!("{:?}", frame.refusals);
    };
    assert_eq!((failure.id, failure.kind), (asset_of(A), ErrorKind::ResourceExhausted));
    assert_eq!(input.failures, [failure]);
    assert_eq!((driver.stats().refused_store, store.stats().refused_resident), (1, 1));

    // The store has room now, and the driver has let nothing go: the refused load's own
    // release starts no try, and a raised budget is nothing the driver sees.
    store.set_budgets(Budgets::UNBOUNDED);
    let mut input = TickInput::default();
    wait(&mut driver, &mut input, 50);
    assert!(input.loaded.is_empty() && driver.settled(), "nothing was let go");
    assert_eq!((content.gate.naming(asset_of(A)), store.stats().refused_resident), (0, 1));

    // B goes while the store's loads are kept from ending. A is held again: its blob is
    // accepted and stays in flight, the store's `newest` still answers the refusal, and
    // the new hold does not.
    let closed = content.loads.close();
    let cancelled = store.stats().cancelled;
    driver.unloaded(export_of(B, &content.baselines[&B]));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.naming(asset_of(A)) == 1);
    wait(&mut driver, &mut input, 50);
    assert!(matches!(store.newest(asset_of(A)), Readiness::Failed(old) if old == failure));
    assert!(input.loaded.is_empty() && !driver.settled(), "the retry is still loading");
    assert_eq!(store.stats().cancelled, cancelled, "the retry was not given up");
    assert_eq!(content.gate.naming(asset_of(A)), 1, "by the one hold that waits for it");

    drop(closed);
    let frame = settle(&mut driver, &mut input);
    assert_eq!((frame.entered, frame.refusals), (vec![A], vec![]));
    assert!(input.failures.is_empty(), "a failure enters once");
    assert_eq!((driver.stats().refused_store, store.stats().refused_resident), (1, 1));
}

/// Verification, the row on loaders: a table with an index-only handle of a simulation
/// kind is refused, and a region outside the layout is.
#[test]
fn a_region_with_no_loader_or_no_layout_entry_is_refused() {
    let content = content_naming(&[A, C], &[(C, unloadable())]);
    let executor = executor();
    let mut driver =
        driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Lockstep);
    driver.request(C, near(1));
    driver.request(RegionId(99), near(1));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert!(input.loaded.is_empty());
    // By region, whichever was found first: the layout's at the first poll, the loader's
    // only once the set is pinned.
    let [StreamRefusal::Loader { region, asset, kind }, outside] = frame.refusals[..] else {
        panic!("{:?}", frame.refusals);
    };
    assert_eq!((region, asset), (C, unloadable()));
    assert_ne!(kind, AssetKind::from_name("stream_test/blob"));
    assert_eq!(outside, StreamRefusal::Load { region: RegionId(99), kind: ErrorKind::NotFound });
    assert_eq!((driver.stats().refused_loader, driver.stats().refused_load), (1, 1));
}

/// Verification, the row on loaders: one list for every binary whose worlds step, with a
/// loader for each kind of the engine's that a system reads through a region's table, and
/// the layout's. A kind added to an engine crate with no line here is a region refused in
/// one binary and stepped in another.
#[test]
fn the_loader_list_names_every_simulation_kind_of_the_engine() {
    let kinds: Vec<AssetKind> = simulation_loaders().iter().map(ErasedLoader::kind).collect();
    let owed = [
        <lactose_anim::Clip as Asset>::KIND,
        <lactose_anim::StateMachine as Asset>::KIND,
        <lactose_anim::Skeleton as Asset>::KIND,
        <lactose_physics_api::CollisionMesh as Asset>::KIND,
        <lactose_bundle::RegionLayout as Asset>::KIND,
    ];
    for kind in owed {
        assert_eq!(kinds.iter().filter(|&&listed| listed == kind).count(), 1, "{kind:?}");
    }
    assert_eq!(kinds.len(), owed.len(), "a loader the list's test does not name");
}

/// A scene that records what it is given, refuses the regions it is told to as a full
/// pool does, refuses an asset at two versions as the renderer does, and can be made anew.
/// It frees what it releases at once, which a renderer does not do for a texture: the
/// turn's rules that follow from that are held over the renderer itself (README, "Proof
/// for D175").
#[derive(Default)]
struct Scene {
    held: BTreeMap<RegionId, Vec<(AssetId, AssetVersion)>>,
    refuse: BTreeSet<RegionId>,
    /// Where set, the regions the pool has room for: an admit beyond them is refused.
    pool: Option<usize>,
    epoch: u64,
    calls: Vec<(char, RegionId)>,
}

impl Scene {
    /// The bytes an admission queues here: a hundred for each asset new to the scene.
    const ASSET_BYTES: u64 = 100;

    fn holds(&self, region: RegionId, asset: AssetId) -> bool {
        self.held.get(&region).is_some_and(|set| set.iter().any(|&(id, _)| id == asset))
    }
}

impl RegionScene for Scene {
    fn admit(&mut self, region: RegionId, assets: &[UntypedHandle]) -> Result<u64> {
        self.calls.push(('a', region));
        if self.refuse.contains(&region) || self.pool.is_some_and(|room| self.held.len() >= room) {
            return Err(Error::new(ErrorKind::ResourceExhausted, "the scene's pool is full"));
        }
        if self.held.contains_key(&region) {
            return Err(Error::new(ErrorKind::InvalidData, "the region is held"));
        }
        let set: Vec<_> = assets.iter().map(|handle| (handle.id(), handle.version())).collect();
        let held = || self.held.values().flatten();
        if set.iter().any(|&(id, version)| held().any(|&(other, at)| other == id && at != version))
        {
            return Err(Error::new(ErrorKind::VersionMismatch, "an asset at two versions"));
        }
        let new = set.iter().filter(|&&(id, _)| held().all(|&(other, _)| other != id)).count();
        self.held.insert(region, set);
        Ok(new as u64 * Self::ASSET_BYTES)
    }

    fn release(&mut self, region: RegionId) -> Result<()> {
        self.calls.push(('r', region));
        self.held.remove(&region).map(drop).ok_or_else(|| Error::new(ErrorKind::NotFound, "none"))
    }

    fn epoch(&self) -> u64 {
        self.epoch
    }
}

/// How a region's arrival reaches the scene and leaves it: after the world has it, whole,
/// in the driver's order; a pool's refusal that region's alone and offered again; a
/// widened set as a release and an admit in one turn, and unheld, never admitted with the
/// older table, where a pool refuses that admit; every region again after the scene is
/// made anew; the bytes each admission queued counted.
#[test]
fn a_scene_follows_the_loaded_regions() {
    let content = content(&[A, B]);
    let executor = executor();
    let mut driver =
        driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Lockstep);
    let mut scene = Scene::default();
    scene.refuse.insert(B);
    driver.request(B, near(2));
    driver.request(A, near(1));
    assert!(driver.sync_scene(&mut scene).is_empty() && scene.calls.is_empty());

    // The world's entry does not wait for the scene, and the scene's refusal of B does
    // not hold A back.
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [A, B]);
    assert!(driver.sync_scene(&mut scene).is_empty(), "offered only once the world has them");
    accept(&mut driver, &input);
    let refusals = driver.sync_scene(&mut scene);
    assert_eq!(refusals, [StreamRefusal::Scene { region: B, kind: ErrorKind::ResourceExhausted }]);
    assert_eq!(scene.calls, [('a', A), ('a', B)], "the most urgent first");
    assert!(scene.holds(A, asset_of(A)) && scene.holds(A, shared()));
    // A's own asset, the shared one and its baseline were new to the scene.
    let first = driver.stats().admitted_bytes;
    assert_eq!((driver.stats().admitted, first), (1, 3 * Scene::ASSET_BYTES));
    assert!(driver.settled(), "nothing of the scene's is waited for");

    // Offered again in the next turn, and reported once.
    scene.refuse.clear();
    assert!(driver.sync_scene(&mut scene).is_empty());
    assert_eq!(scene.held.len(), 2);
    assert!(driver.sync_scene(&mut scene).is_empty());
    assert_eq!(scene.calls.len(), 3, "a region shown is not offered again");
    let both = driver.stats().admitted_bytes;
    assert_eq!(both, first + 2 * Scene::ASSET_BYTES, "the shared asset is queued once");

    // A resident brings an asset A's table lacks: the world gets the wider table, then
    // the scene gets A again, released and admitted in one turn. The pool refuses that
    // admit: A is held by no scene, and is not admitted with the table it had.
    let assets = AssetSet::from_iter([stray()]);
    driver.widen(ResidentAssets { tick: Tick(4), region: A, assets });
    let mut input = TickInput::default();
    settle(&mut driver, &mut input);
    assert!(input.assets[&A].table().get(stray()).is_some());
    scene.calls.clear();
    scene.refuse.insert(A);
    let refusals = driver.sync_scene(&mut scene);
    assert_eq!(refusals, [StreamRefusal::Scene { region: A, kind: ErrorKind::ResourceExhausted }]);
    assert_eq!(scene.calls, [('r', A), ('a', A)]);
    assert!(!scene.held.contains_key(&A));
    assert_eq!((driver.stats().widened, driver.stats().readmitted), (1, 0));

    // The next turn offers it again, with the wider table, and counts what that queued.
    scene.refuse.clear();
    scene.calls.clear();
    assert!(driver.sync_scene(&mut scene).is_empty());
    assert_eq!(scene.calls, [('a', A)]);
    assert!(scene.holds(A, stray()));
    let stats = driver.stats();
    assert_eq!((stats.readmitted, stats.readmitted_bytes), (1, 3 * Scene::ASSET_BYTES));
    assert_eq!(stats.admitted_bytes, both + stats.readmitted_bytes);

    // The scene is made anew: nothing is loaded twice, every region is admitted again.
    let looks = driver.stats().looks;
    scene.held.clear();
    scene.epoch += 1;
    scene.calls.clear();
    assert!(driver.sync_scene(&mut scene).is_empty());
    assert_eq!(scene.calls, [('a', A), ('a', B)]);
    assert_eq!(driver.stats().looks, looks, "the driver kept each region's pinned table");
    assert_eq!(driver.stats().readmitted, 1, "a scene made anew held nothing");

    // B unloads: the scene lets it go in the next turn, whatever the diff is doing.
    driver.unloaded(export_of(B, &content.baselines[&B]));
    scene.calls.clear();
    assert!(driver.sync_scene(&mut scene).is_empty());
    assert_eq!(scene.calls, [('r', B)]);
}

/// Section 15.2: an unload is the save's diff, the records are kept before the holds are
/// released, they stay stored until the world has loaded the region again, a bundle the
/// world refuses loses nothing, and the holds end with the driver.
#[test]
fn an_unload_keeps_its_records_and_the_region_loads_from_them() {
    let content = content(&[A]);
    let executor = executor();
    let mut driver =
        driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Lockstep);
    driver.request(A, near(1));
    let mut input = TickInput::default();
    settle(&mut driver, &mut input);
    assert!(driver.baseline(A).is_none(), "not loaded until the world says so");
    accept(&mut driver, &input);
    assert!(driver.baseline(A).is_some() && driver.stored().is_empty());
    let held = content.cooked.store.stats().holds;
    assert!(held >= 1);

    driver.unloaded(export_of(A, &content.baselines[&A]));
    assert!(!driver.settled(), "the diff is owed");
    driver.request(A, near(1));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.entered, [A], "the request waited for the records and loaded from them");
    assert_eq!(driver.stats().unloaded, 1);
    assert_eq!(input.loaded[&A].seed, 1, "the export's seed, not the layout's");
    let stored =
        |driver: &Streamer| matches!(driver.stored().get(&A), Some(StoredRegion::Records { .. }));
    assert!(stored(&driver), "a bundle in a frame is not a loaded region");

    // The world refuses the bundle: the records are where they were, the load has ended
    // and is not offered again while the request stands.
    driver.refused(A);
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert!(frame.entered.is_empty() && frame.refusals.is_empty() && stored(&driver));

    // A `Cancel` and a new request try again, and the world's acceptance is what takes
    // the region out of the stored ones.
    driver.cancel(A);
    driver.request(A, near(1));
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [A]);
    assert!(stored(&driver));
    accept(&mut driver, &input);
    assert!(driver.stored().is_empty(), "a loaded region is never stored");

    drop(driver);
    eventually(|| content.cooked.store.stats().holds == 0);
}
