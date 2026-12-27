//! The in-memory store the conformance suite is tested against.

mod broken;
mod residency;
mod table;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard};

use lactose_core::{Error, ErrorKind, Result};

use self::broken::{Broken, Rule};
use super::Harness;
use crate::budget::{Budgets, LoadPriority, MemoryBudget};
use crate::handle::{PinnedTable, UntypedHandle};
use crate::id::{AssetId, AssetKind};
use crate::pipeline::{CookedAsset, ErasedLoader};
use crate::residency::{HoldId, ResidencyStats};
use crate::store::{AssetCatalog, AssetFailure, PublishedAssets, Readiness};
use crate::version::{AssetSet, AssetVersion, VersionTable};

/// A store for tests: cooked assets are handed to it in memory, a load is accepted in the
/// step of the call that asks for it, and the accepted loads run one at a time inside
/// [`Harness::settle`].
///
/// It is the smallest store that passes the conformance suite, its residency checks
/// included, and a stand-in for tests of crates that need a store. It is not a backend:
/// it performs no IO, has no workers and serialises every call behind one lock, so a
/// lookup waits for a step. Where the traits leave a choice to the store it makes the
/// smallest one: it loads nothing by itself when its source changes, and it asks for a
/// declared dependency only when the dependency has no current version.
///
/// Its residency is computed whole at the end of every step that can change it: what the
/// claims and holds keep and want, and at what priority, found again from nothing, so
/// that it states the contract plainly rather than quickly. Of the loads that wait to
/// start, `settle` runs the one of the highest priority and, among equals, the one
/// accepted first, and it has one load in its window at a time.
pub struct ReferenceStore {
    state: Mutex<State>,
}

/// Versions have no order of their own; maps are keyed by their bits.
type VersionKey = (AssetId, u64);

fn key_of(id: AssetId, version: AssetVersion) -> VersionKey {
    (id, version.to_bits())
}

/// A waiting load's place in the order loads start in.
type Queued = (Reverse<LoadPriority>, u64, VersionKey);

/// A published version, resident until nothing keeps it.
struct Resident {
    handle: UntypedHandle,
    dependencies: Vec<AssetId>,
    size: u64,
}

/// What `get` answers for a version: resident, or the failure of its last load.
enum Outcome {
    Resident(Resident),
    Failed(AssetFailure),
}

/// A cooked version in the source, with the order it was provided in.
struct Provided {
    order: u64,
    cooked: CookedAsset,
}

/// A load accepted and not ended.
struct Load {
    cooked: CookedAsset,
    size: u64,
    /// The order of acceptance, which breaks ties of priority.
    seq: u64,
    /// The priority a renaming asked for it again at, beside its wanters'.
    asked: LoadPriority,
    /// The highest priority among what wants it, as the last sweep found it.
    priority: LoadPriority,
    /// Its own steps' result: `None` until `settle` runs its loader, set at acceptance for
    /// a kind with no loader, which is published from the index.
    own: Option<core::result::Result<UntypedHandle, ErrorKind>>,
}

impl Load {
    fn dependencies(&self) -> &[AssetId] {
        self.cooked.header.dependencies()
    }
}

/// What a hold was taken on, for as long as it is live.
enum Held {
    Set(AssetSet),
    Table(VersionTable),
}

struct Hold {
    on: Held,
    priority: LoadPriority,
    /// The loads in flight that are the hold's own (`README.md`, "Residency", *A hold's
    /// own loads*).
    own: BTreeSet<VersionKey>,
    /// What the set lacked at the end of the step before, against which the end of a step
    /// finds what the set came to lack in it: nothing for a hold the step under way took,
    /// and nothing ever for a hold on a table.
    lacked: BTreeSet<AssetId>,
}

impl Hold {
    /// Whether the hold is on a set that names `id`. A hold on a table has no set.
    fn is_on(&self, id: AssetId) -> bool {
        matches!(&self.on, Held::Set(set) if set.contains(id))
    }
}

/// A dependency asked for as by `request_newest`, at its dependant's priority, with a
/// claim if the dependant's load carries one.
struct Ask {
    id: AssetId,
    priority: LoadPriority,
    claim: bool,
}

/// What a sweep has reached from the claims and holds.
#[derive(Default)]
struct Reached {
    kept: BTreeSet<VersionKey>,
    wanted: BTreeSet<VersionKey>,
    /// Reached, and its dependencies not yet looked at.
    stack: Vec<VersionKey>,
}

impl Reached {
    fn reach(&mut self, state: &State, key: VersionKey) {
        let fresh = if state.loads.contains_key(&key) {
            self.wanted.insert(key)
        } else {
            state.resident(key).is_some() && self.kept.insert(key)
        };
        if fresh {
            self.stack.push(key);
        }
    }

    /// The current version of `id` and the load of the version the index names.
    fn reach_asset(&mut self, state: &State, id: AssetId) {
        if let Some(&version) = state.current.get(&id) {
            self.reach(state, key_of(id, version));
        }
        if let Some(load) = state.named_load(id) {
            self.reach(state, load);
        }
    }
}

/// What a declared dependency is to a load that waits for it.
enum DepState {
    Current,
    Failed(ErrorKind),
    /// No current version; the load of the version the index names is in flight.
    Waiting(VersionKey),
}

struct State {
    loaders: BTreeMap<AssetKind, ErasedLoader>,
    /// Every cooked version handed over and not withdrawn, and the one the index names
    /// per asset.
    source: BTreeMap<VersionKey, Provided>,
    provided: u64,
    index: BTreeMap<AssetId, AssetVersion>,
    outcomes: BTreeMap<VersionKey, Outcome>,
    /// The current version per asset: resident, so every dependency it declares has a
    /// current version too.
    current: BTreeMap<AssetId, AssetVersion>,
    /// What `newest` answers for an asset without a current version: the failure of the
    /// last load to end of a version the index named when it ended, or of the last request
    /// for its newest version that found the index naming none.
    newest_failure: BTreeMap<AssetId, AssetFailure>,
    generation: u64,
    loads: BTreeMap<VersionKey, Load>,
    /// The loads not yet run, in the order `settle` runs them.
    waiting: BTreeSet<Queued>,
    /// For each asset, the loads in flight that declare it.
    waiters: BTreeMap<AssetId, BTreeSet<VersionKey>>,
    /// Loads whose end may have become decidable.
    work: Vec<VersionKey>,
    asks: Vec<Ask>,
    /// The standing claims, each at the highest priority a request placed it with.
    claims: BTreeMap<VersionKey, LoadPriority>,
    holds: BTreeMap<HoldId, Hold>,
    /// The hold the step under way took, if it took one.
    taken: Option<HoldId>,
    last_hold: u64,
    budgets: Budgets,
    stats: ResidencyStats,
    next_seq: u64,
    /// Whether the step may have ended some keeping or wanting, or moved a priority.
    swept: bool,
    /// What the step under way has asked for as `request_newest` asks.
    asked: BTreeSet<AssetId>,
    /// The failures the step under way recorded where `newest` answers them: of the
    /// version the index names, or of the asset where the index names none.
    failed: BTreeSet<(AssetId, Option<u64>)>,
    /// The one rule a store in this crate's tests of the suite breaks; none in any other.
    broken: Broken,
}

impl ReferenceStore {
    /// A store that loads with `loaders`, one per asset kind, under [`Budgets::UNBOUNDED`].
    ///
    /// # Panics
    ///
    /// Panics if two loaders produce the same kind.
    #[must_use]
    pub fn new(loaders: Vec<ErasedLoader>) -> Self {
        Self::breaking(loaders, None)
    }

    fn breaking(loaders: Vec<ErasedLoader>, rule: Option<Rule>) -> Self {
        let mut by_kind = BTreeMap::new();
        for loader in loaders {
            let kind = loader.kind();
            assert!(by_kind.insert(kind, loader).is_none(), "two loaders for {kind:?}");
        }
        Self {
            state: Mutex::new(State {
                loaders: by_kind,
                source: BTreeMap::new(),
                provided: 0,
                index: BTreeMap::new(),
                outcomes: BTreeMap::new(),
                current: BTreeMap::new(),
                newest_failure: BTreeMap::new(),
                generation: 0,
                loads: BTreeMap::new(),
                waiting: BTreeSet::new(),
                waiters: BTreeMap::new(),
                work: Vec::new(),
                asks: Vec::new(),
                claims: BTreeMap::new(),
                holds: BTreeMap::new(),
                taken: None,
                last_hold: 0,
                budgets: Budgets::UNBOUNDED,
                stats: ResidencyStats::default(),
                next_seq: 0,
                swept: true,
                asked: BTreeSet::new(),
                failed: BTreeSet::new(),
                broken: Broken { rule, ..Broken::default() },
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("a loader panicked while the reference store was loading")
    }
}

impl Harness for ReferenceStore {
    fn catalog(&self) -> &dyn AssetCatalog {
        self
    }

    fn provide(&self, id: AssetId, version: AssetVersion, cooked: CookedAsset) {
        let mut state = self.state();
        state.provided += 1;
        let order = state.provided;
        state.source.insert(key_of(id, version), Provided { order, cooked });
        let old = state.index.insert(id, version);
        if old != Some(version) {
            state.renamed(id, old);
        }
        state.finish_step();
    }

    fn settle(&self) {
        let mut state = self.state();
        loop {
            if let Some(&(_, _, key)) = state.waiting.first() {
                state.run(key);
            } else if state.loads.is_empty() {
                break;
            } else {
                // Nothing waits to start and nothing can end: what is left waits in cycles.
                state.decide_cycles();
            }
            state.finish_step();
        }
    }
}

/// The failure every lookup of [`AssetId::NONE`] answers with.
fn no_asset() -> AssetFailure {
    AssetFailure { id: AssetId::NONE, version: None, kind: ErrorKind::NotFound }
}

impl State {
    fn resident(&self, key: VersionKey) -> Option<&Resident> {
        match self.outcomes.get(&key)? {
            Outcome::Resident(resident) => Some(resident),
            Outcome::Failed(_) => None,
        }
    }

    fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
        if id.is_none() {
            return Readiness::Failed(no_asset());
        }
        match self.outcomes.get(&key_of(id, version)) {
            Some(Outcome::Resident(resident)) => Readiness::Ready(resident.handle.clone()),
            Some(Outcome::Failed(failure)) => Readiness::Failed(*failure),
            None => Readiness::Pending,
        }
    }

    fn newest(&self, id: AssetId) -> Readiness<UntypedHandle> {
        if id.is_none() {
            return Readiness::Failed(no_asset());
        }
        if let Some(&version) = self.current.get(&id) {
            let resident =
                self.resident(key_of(id, version)).expect("a current version is resident");
            return Readiness::Ready(resident.handle.clone());
        }
        match self.newest_failure.get(&id) {
            Some(failure) => Readiness::Failed(*failure),
            None => Readiness::Pending,
        }
    }

    fn resolve(&self, set: &AssetSet) -> Readiness<VersionTable> {
        let mut pending = false;
        for id in set.iter() {
            match self.newest(id) {
                Readiness::Ready(_) => {}
                Readiness::Pending => pending = true,
                Readiness::Failed(failure) => return Readiness::Failed(failure),
            }
        }
        if pending {
            return Readiness::Pending;
        }
        // Every member has a current version. A dependency is lacked where a version was
        // made current without it: the lowest lacked one that has failed is the answer.
        let (reached, lacked) = self.reach(set);
        if !lacked.is_empty() {
            if !self.breaks(Rule::LackedDependencyIsPending) {
                for &id in &lacked {
                    if let Readiness::Failed(failure) = self.newest(id) {
                        return Readiness::Failed(failure);
                    }
                }
            }
            return Readiness::Pending;
        }
        let mut table = VersionTable::new();
        for id in reached {
            table.set(id, self.current[&id]);
        }
        Readiness::Ready(table)
    }

    /// What `set` reaches through current versions, and of that what it lacks.
    fn reach(&self, set: &AssetSet) -> (BTreeSet<AssetId>, BTreeSet<AssetId>) {
        let mut reached: BTreeSet<AssetId> = set.iter().collect();
        let mut queue: Vec<AssetId> = set.iter().collect();
        let mut lacked = BTreeSet::new();
        while let Some(id) = queue.pop() {
            let Some(&version) = self.current.get(&id) else {
                lacked.insert(id);
                continue;
            };
            let resident = self.resident(key_of(id, version)).expect("a current version");
            for &dependency in &resident.dependencies {
                if reached.insert(dependency) {
                    queue.push(dependency);
                }
            }
        }
        (reached, lacked)
    }

    fn lacked(&self, set: &AssetSet) -> BTreeSet<AssetId> {
        self.reach(set).1
    }

    /// What `hold`'s set lacks: nothing for a hold on a table.
    fn lacked_by(&self, hold: &Hold) -> BTreeSet<AssetId> {
        match &hold.on {
            Held::Set(set) => self.lacked(set),
            Held::Table(table) if self.breaks(Rule::TableLacksDependencies) => {
                self.lacked_by_entries(table)
            }
            Held::Table(_) => BTreeSet::new(),
        }
    }

    /// `pinned(hold)` of a hold on a set: `resolve` of the set, pinned from the same
    /// state, and `Pending` instead of `Failed` while a load of the hold's own is in flight
    /// for an asset the set lacks. [`State::pinned_table`] answers for a hold on a table.
    fn pinned(&self, hold: &Hold) -> Readiness<PinnedTable> {
        let set = match &hold.on {
            Held::Set(set) => set,
            Held::Table(table) => return self.pinned_table(hold, table),
        };
        let answer = self.pin(set);
        if matches!(answer, Readiness::Failed(_)) && self.waits_for_own(hold, set) {
            return Readiness::Pending;
        }
        answer
    }

    fn waits_for_own(&self, hold: &Hold, set: &AssetSet) -> bool {
        let lacked = self.lacked(set);
        let own = |id: AssetId| hold.own.iter().any(|key| key.0 == id);
        if self.breaks(Rule::PinnedIsResolved) {
            false
        } else if self.breaks(Rule::MasksForAnyOwnLoad) {
            !hold.own.is_empty()
        } else if self.breaks(Rule::MasksWhileAnyMemberLoads) {
            lacked.iter().any(|&id| set.contains(id) && self.named_load(id).is_some())
        } else if self.breaks(Rule::MasksOnlyEveryFailure) {
            let failed = |id: AssetId| matches!(self.newest(id), Readiness::Failed(_));
            lacked.iter().all(|&id| !failed(id) || own(id)) && lacked.iter().any(|&id| own(id))
        } else {
            lacked.iter().any(|&id| own(id))
        }
    }

    /// `resolve` of the set, pinned from the same state.
    fn pin(&self, set: &AssetSet) -> Readiness<PinnedTable> {
        match self.resolve(set) {
            Readiness::Ready(table) => {
                let handles = table
                    .iter()
                    .map(|(id, version)| {
                        let resident = self.resident(key_of(id, version));
                        resident.expect("a hold keeps its table resident").handle.clone()
                    })
                    .collect();
                let pinned = PinnedTable::from_handles(table, handles);
                Readiness::Ready(pinned.expect("one handle per entry, in order"))
            }
            Readiness::Pending => Readiness::Pending,
            Readiness::Failed(failure) => Readiness::Failed(failure),
        }
    }

    fn stats(&self) -> ResidencyStats {
        let counted = |hold: &&Hold| {
            matches!(hold.on, Held::Set(_)) || !self.breaks(Rule::TableHoldsAreNotCounted)
        };
        let holds = self.holds.values().filter(counted).count() as u64;
        ResidencyStats { holds, ..self.stats }
    }

    fn breaks(&self, rule: Rule) -> bool {
        self.broken.rule == Some(rule)
    }

    /// The place of a waiting load among the others: by priority, then by acceptance.
    fn queued(&self, priority: LoadPriority, seq: u64, key: VersionKey) -> Queued {
        let ignored = self.breaks(Rule::StartsInAcceptanceOrder);
        (Reverse(if ignored { LoadPriority(0) } else { priority }), seq, key)
    }

    fn is_current(&self, key: VersionKey) -> bool {
        self.current.get(&key.0).map(|version| version.to_bits()) == Some(key.1)
    }

    fn named_load(&self, id: AssetId) -> Option<VersionKey> {
        let key = key_of(id, *self.index.get(&id)?);
        self.loads.contains_key(&key).then_some(key)
    }

    fn touch(&mut self, id: AssetId) {
        if let Some(waiting) = self.waiters.get(&id) {
            self.work.extend(waiting.iter().copied());
        }
    }

    /// Records a failure for `get`, and for `newest` if the index names the version.
    fn record_failure(&mut self, failure: AssetFailure) {
        let version = failure.version.expect("a load's failure names its version");
        if self.index.get(&failure.id) == Some(&version) {
            self.newest_failure.insert(failure.id, failure);
            self.failed.insert((failure.id, Some(version.to_bits())));
        }
        if self.breaks(Rule::SkipsForAnyVersionsFailure) {
            self.broken.failed.insert(failure.id);
        }
        self.outcomes.insert(key_of(failure.id, version), Outcome::Failed(failure));
        self.generation += 1;
        self.touch(failure.id);
    }

    /// `PublishedAssets::request`, with a claim on the version, and what a hold on a table
    /// asks for its entries, without one: a load of the version unless it is resident or
    /// loading.
    fn exact(&mut self, id: AssetId, version: AssetVersion, priority: LoadPriority, claim: bool) {
        let key = key_of(id, version);
        if claim {
            self.claim(key, priority);
        }
        if self.resident(key).is_some() || self.loads.contains_key(&key) {
            return;
        }
        if self.source.contains_key(&key) {
            self.accept(id, version, priority, claim);
            self.ask_dependencies();
        } else {
            self.record_failure(AssetFailure {
                id,
                version: Some(version),
                kind: ErrorKind::NotFound,
            });
        }
    }

    fn claim(&mut self, key: VersionKey, priority: LoadPriority) {
        let claimed = self.claims.entry(key).or_insert(priority);
        *claimed = (*claimed).max(priority);
        self.swept = true;
    }

    /// `AssetCatalog::request_newest`, with a claim, and what a hold asks for its members,
    /// without one.
    fn newest_once(&mut self, id: AssetId, priority: LoadPriority, claim: bool) {
        self.asked.insert(id);
        let Some(&version) = self.index.get(&id) else {
            // A request for the newest version of an asset the index does not name is a
            // failed load, recorded every time it is made.
            self.newest_failure
                .insert(id, AssetFailure { id, version: None, kind: ErrorKind::NotFound });
            self.failed.insert((id, None));
            if self.breaks(Rule::SkipsForAnyVersionsFailure) {
                self.broken.failed.insert(id);
            }
            self.generation += 1;
            self.touch(id);
            return;
        };
        let key = key_of(id, version);
        if claim {
            self.claim(key, priority);
        }
        if let Some(resident) = self.resident(key) {
            // A dependency unloaded while the version was not current is asked for again,
            // the lowest first off the stack.
            let mut missing: Vec<AssetId> = resident
                .dependencies
                .iter()
                .copied()
                .filter(|dependency| !self.current.contains_key(dependency))
                .collect();
            if !self.breaks(Rule::AsksHighestFirst) {
                missing.reverse();
            }
            // Only a request for the newest version makes a published one current: the
            // index may have come back to a version that was published earlier.
            if self.current.insert(id, version) != Some(version) {
                if !self.breaks(Rule::RecurrentAsksNothing) {
                    self.asks.extend(missing.into_iter().map(|id| Ask { id, priority, claim }));
                }
                self.newest_failure.remove(&id);
                self.generation += 1;
                self.swept = true;
                self.touch(id);
            }
        } else if !self.loads.contains_key(&key) {
            self.accept(id, version, priority, claim);
        }
    }

    fn charge(&mut self, size: u64) {
        self.stats.charged_bytes += size;
        self.stats.charged_peak = self.stats.charged_peak.max(self.stats.charged_bytes);
    }

    /// Gives back what an accepted load charged, as it ends unpublished.
    fn discharge(&mut self, size: u64) {
        if !self.breaks(Rule::ChargesAtPublication) {
            self.stats.charged_bytes -= size;
        }
    }

    fn ask_dependencies(&mut self) {
        while let Some(Ask { id, priority, claim }) = self.asks.pop() {
            self.newest_once(id, priority, claim);
        }
    }

    /// Accepts the load of `version` of `id`, which the source holds: charged, or refused
    /// by a budget, the memory budget first, and its dependencies asked for.
    fn accept(&mut self, id: AssetId, version: AssetVersion, priority: LoadPriority, claim: bool) {
        let key = key_of(id, version);
        let cooked = self.source[&key].cooked.clone();
        let kind = cooked.header.kind();
        let size = if self.loaders.contains_key(&kind) { cooked.bytes.len() as u64 } else { 0 };
        let refused =
            AssetFailure { id, version: Some(version), kind: ErrorKind::ResourceExhausted };
        let fits = |state: &Self| {
            state.stats.charged_bytes.saturating_add(size) <= state.budgets.memory.resident_bytes
        };
        if !fits(self) && self.breaks(Rule::UnloadsToMakeRoom) {
            let resident: Vec<VersionKey> = self.outcomes.keys().copied().collect();
            for key in resident {
                if !fits(self) {
                    self.force_unload(key);
                }
            }
        }
        if !fits(self) {
            self.stats.refused_resident += 1;
            if self.breaks(Rule::CountsBothBudgets) && size > self.budgets.io.in_flight_bytes {
                self.stats.refused_in_flight += 1;
            }
            self.record_failure(refused);
            if self.breaks(Rule::RefusalKeepsGeneration) {
                self.generation -= 1;
            }
            return;
        }
        if size > self.budgets.io.in_flight_bytes && !self.breaks(Rule::IgnoresWindow) {
            self.stats.refused_in_flight += 1;
            self.record_failure(refused);
            return;
        }
        if !self.breaks(Rule::ChargesAtPublication) {
            self.charge(size);
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        let own = if self.loaders.contains_key(&kind) {
            self.waiting.insert(self.queued(priority, seq, key));
            None
        } else {
            self.work.push(key);
            if self.breaks(Rule::NoLoaderIsUnsupported) {
                Some(Err(ErrorKind::Unsupported))
            } else if self.breaks(Rule::HashesIndexOnly) && cooked.version() != version {
                Some(Err(ErrorKind::InvalidData))
            } else {
                Some(Ok(UntypedHandle::from_index(id, version, kind)))
            }
        };
        // Pushed highest first, so that the lowest is asked for first, and whole.
        let mut dependencies = cooked.header.dependencies().to_vec();
        if !self.breaks(Rule::AsksHighestFirst) {
            dependencies.reverse();
        }
        for dependency in dependencies {
            self.waiters.entry(dependency).or_default().insert(key);
            if !self.current.contains_key(&dependency) {
                self.asks.push(Ask { id: dependency, priority, claim });
            }
        }
        if self.breaks(Rule::OwnIsWhatItsStepAccepted) || self.breaks(Rule::TableOwnsWhatItAccepted)
        {
            self.broken.accepted.insert(key);
        }
        if claim {
            self.claim(key, priority);
        }
        let load = Load { cooked, size, seq, asked: LoadPriority(0), priority, own };
        self.loads.insert(key, load);
        self.swept = true;
    }

    /// The index names another version of `id`, or none, where it named `old`: the
    /// renaming rule for a load of `old` that a hold on a set or a dependant wanted. A hold
    /// on a table names its versions itself: the renamed load stays its own.
    fn renamed(&mut self, id: AssetId, old: Option<AssetVersion>) {
        if self.breaks(Rule::TableFollowsItsAssets) {
            self.ask_for_tables(id);
        }
        let Some(old) = old.map(|old| key_of(id, old)).filter(|old| self.loads.contains_key(old))
        else {
            return;
        };
        if self.breaks(Rule::TableLoadsAreRenamed) {
            self.broken.renamed.insert(old);
            self.swept = true;
        }
        // The renamed load is the own load of no hold on a set from here, whatever keeps it
        // going; the load the step accepts or finds in flight in its place is, for each
        // hold it was.
        let mut owners = Vec::new();
        for (&hold, held) in &mut self.holds {
            if matches!(held.on, Held::Table(_)) {
                if self.broken.rule == Some(Rule::TableRenamingForgetsOwn) {
                    held.own.remove(&old);
                }
                continue;
            }
            let owned = if self.broken.rule == Some(Rule::RenamingKeepsOwnLoads) {
                held.own.contains(&old)
            } else {
                held.own.remove(&old)
            };
            if owned {
                owners.push(hold);
            }
        }
        self.ask_renamed(id, old);
        let replacement =
            self.named_load(id).filter(|_| !self.breaks(Rule::RenamingForgetsOwnLoads));
        for hold in owners {
            let held = self.holds.get_mut(&hold).expect("an owner is live");
            held.own.extend(replacement);
        }
    }

    /// What the renaming of the load `old` asks for in its place.
    fn ask_renamed(&mut self, id: AssetId, old: VersionKey) {
        let priority = self.loads[&old].priority;
        let held = self.holds.values().any(|hold| hold.is_on(id));
        let declared = self.waiters.get(&id).is_some_and(|waiting| !waiting.is_empty())
            || self.outcomes.iter().any(|(&(owner, version), outcome)| {
                matches!(outcome, Outcome::Resident(resident) if resident.dependencies.contains(&id))
                    && self.is_current((owner, version))
            });
        self.swept = true;
        let claimed = self.claims.contains_key(&old);
        if self.breaks(Rule::RenameAsksNothing)
            || claimed && self.breaks(Rule::RenameAsksOnlyWhereItCancels)
        {
            return;
        }
        if !held && !declared {
            // Named by no source and with no current version, the asset answers `newest`
            // with the failure a request would record; the claimed load goes on.
            let unnamed = !self.index.contains_key(&id) && !self.current.contains_key(&id);
            if unnamed && !self.breaks(Rule::UnnamedClaimRecordsNothing) {
                self.newest_once(id, priority, false);
            }
            return;
        }
        match self.index.get(&id) {
            None => {
                if !self.current.contains_key(&id) {
                    self.newest_once(id, priority, false);
                }
            }
            Some(&version) => {
                self.newest_once(id, priority, false);
                self.ask_dependencies();
                if let Some(load) = self.loads.get_mut(&key_of(id, version)) {
                    load.asked = load.asked.max(priority);
                }
            }
        }
    }

    /// Runs the loader of the first waiting load, alone in the window.
    fn run(&mut self, key: VersionKey) {
        let load = &self.loads[&key];
        let queued = self.queued(load.priority, load.seq, key);
        self.waiting.remove(&queued);
        let load = self.loads.get_mut(&key).expect("a waiting load is in flight");
        self.stats.in_flight_bytes = load.size;
        self.stats.in_flight_peak = self.stats.in_flight_peak.max(load.size);
        self.stats.started += 1;
        let header = &load.cooked.header;
        let loader = &self.loaders[&header.kind()];
        let version = AssetVersion::from_bits(key.1).expect("a key holds a version");
        let own = loader.load(key.0, version, header, &load.cooked.bytes);
        load.own = Some(own.map_err(|error| error.kind()));
        self.stats.in_flight_bytes = 0;
        self.work.push(key);
    }

    fn dep_state(&self, dependency: AssetId) -> DepState {
        if self.current.contains_key(&dependency) || self.table_provides(dependency) {
            return DepState::Current;
        }
        if let Some(load) = self.named_load(dependency) {
            return DepState::Waiting(load);
        }
        // Every dependency was asked for when its dependant was accepted, and a renaming
        // asks again, so one with neither a current version nor a load has a failure.
        let failure = self.newest_failure.get(&dependency);
        DepState::Failed(failure.map_or(ErrorKind::NotFound, |failure| failure.kind))
    }

    /// Ends every load whose own steps and dependencies have ended.
    fn progress(&mut self) {
        while let Some(key) = self.work.pop() {
            let Some(load) = self.loads.get(&key) else { continue };
            let Some(own) = &load.own else { continue };
            let mut failed = None;
            let mut waits = false;
            for &dependency in load.dependencies() {
                match self.dep_state(dependency) {
                    DepState::Current => {}
                    DepState::Failed(kind) => {
                        failed.get_or_insert(kind);
                    }
                    DepState::Waiting(_) => waits = true,
                }
            }
            if waits {
                continue;
            }
            // Its first failing dependency fails the dependant, with the dependency's
            // kind and before anything of the dependant's own.
            let ending = match (failed, own) {
                (Some(kind), _) => Err(kind),
                (None, Err(kind)) => Err(*kind),
                (None, Ok(handle)) => Ok(handle.clone()),
            };
            self.end(key, ending);
        }
    }

    /// Ends the load `key`, published or failed, in one step with the move of the
    /// generation.
    fn end(&mut self, key: VersionKey, ending: core::result::Result<UntypedHandle, ErrorKind>) {
        let load = self.remove_load(key);
        let (id, version) = (key.0, AssetVersion::from_bits(key.1).expect("a version"));
        if self.broken.dropped.remove(&key) {
            self.discharge(load.size);
            return;
        }
        match ending {
            Ok(handle) => {
                if self.breaks(Rule::ChargesAtPublication) {
                    self.charge(load.size);
                }
                self.stats.resident_bytes += load.size;
                let dependencies = load.dependencies().to_vec();
                let resident = Resident { handle, dependencies, size: load.size };
                self.outcomes.insert(key, Outcome::Resident(resident));
                if self.index.get(&id) == Some(&version) {
                    self.newest_failure.remove(&id);
                    if self.current.insert(id, version).is_some() {
                        self.swept = true;
                    }
                    if self.breaks(Rule::HoldKeepsWhatItSaw) {
                        for (&hold, held) in &self.holds {
                            if held.is_on(id) {
                                self.broken.seen.entry(hold).or_default().insert(key);
                            }
                        }
                    }
                } else {
                    // Resident and not current: it keeps nothing of what it declares.
                    self.swept = true;
                }
                self.generation += 1;
                self.touch(id);
            }
            Err(kind) => {
                self.discharge(load.size);
                self.swept = true;
                self.record_failure(AssetFailure { id, version: Some(version), kind });
            }
        }
    }

    fn remove_load(&mut self, key: VersionKey) -> Load {
        let load = self.loads.remove(&key).expect("an ending load is in flight");
        for held in self.holds.values_mut() {
            held.own.remove(&key);
        }
        let queued = self.queued(load.priority, load.seq, key);
        self.waiting.remove(&queued);
        for dependency in load.dependencies() {
            if let Some(waiting) = self.waiters.get_mut(dependency) {
                waiting.remove(&key);
                if waiting.is_empty() {
                    self.waiters.remove(dependency);
                }
            }
        }
        load
    }

    /// Decides every cycle of loads that waits for nothing outside it, once no load waits
    /// to start and none can end: each member fails for its lowest dependency that is not
    /// current, with that dependency's kind, a member's decided kind, or `InvalidData`
    /// where following lowest dependencies from member to member comes back round.
    fn decide_cycles(&mut self) {
        let waits = |state: &Self, key: VersionKey| -> Vec<VersionKey> {
            let load = &state.loads[&key];
            load.dependencies()
                .iter()
                .filter_map(|&dependency| match state.dep_state(dependency) {
                    DepState::Waiting(target) => Some(target),
                    DepState::Current | DepState::Failed(_) => None,
                })
                .collect()
        };
        let components = strongly_connected(self.loads.keys().copied(), |key| waits(self, key));
        let mut component_of = BTreeMap::new();
        for (number, component) in components.iter().enumerate() {
            for &member in component {
                component_of.insert(member, number);
            }
        }
        let mut endings = Vec::new();
        for (number, members) in components.iter().enumerate() {
            let sink = members.iter().all(|&member| {
                waits(self, member).iter().all(|target| component_of[target] == number)
            });
            if !sink {
                continue;
            }
            // The first dependency of each member that is not current: a failure outside
            // the cycle, or another member.
            let first: BTreeMap<VersionKey, core::result::Result<ErrorKind, VersionKey>> = members
                .iter()
                .map(|&member| {
                    let load = &self.loads[&member];
                    let lowest = load.dependencies().iter().find_map(|&dependency| {
                        match self.dep_state(dependency) {
                            DepState::Current => None,
                            DepState::Failed(kind) => Some(Ok(kind)),
                            DepState::Waiting(target) => Some(Err(target)),
                        }
                    });
                    (member, lowest.expect("a member waits for a member"))
                })
                .collect();
            // Following first dependencies from member to member ends at a failure, or
            // comes back round; everything on the way ends as that does.
            let mut decided: BTreeMap<VersionKey, ErrorKind> = BTreeMap::new();
            for &member in members {
                let mut path = Vec::new();
                let mut on_path = BTreeSet::new();
                let mut node = member;
                let kind = loop {
                    if let Some(&kind) = decided.get(&node) {
                        break kind;
                    }
                    if !on_path.insert(node) {
                        break ErrorKind::InvalidData;
                    }
                    path.push(node);
                    match first[&node] {
                        Ok(kind) => break kind,
                        Err(target) => node = target,
                    }
                };
                for node in path {
                    decided.insert(node, kind);
                }
            }
            endings.extend(decided);
        }
        assert!(!endings.is_empty(), "loads that wait for nothing in flight");
        for (member, kind) in endings {
            self.end(member, Err(kind));
        }
    }

    /// Ends the step: ends what can end and, while the step may have ended some keeping or
    /// wanting, sweeps; then asks for what a live hold's set came to lack in the step, the
    /// lowest first, looking again after each ask has ended what it can.
    fn finish_step(&mut self) {
        let mut asked = BTreeSet::new();
        let mut looked = false;
        loop {
            self.progress();
            if self.swept {
                self.swept = false;
                self.sweep();
                continue;
            }
            if looked && self.breaks(Rule::LooksOnceAtStepEnd) {
                break;
            }
            looked = true;
            let mut any = false;
            while let Some((id, priority)) = self.next_end_ask() {
                assert!(asked.insert(id), "the step's end asks for {id:?} a second time");
                self.newest_once(id, priority, false);
                self.ask_dependencies();
                any = true;
                if !self.breaks(Rule::LooksOnceAtStepEnd) {
                    break;
                }
            }
            if !any {
                break;
            }
            self.swept = true;
        }
        self.own_what_came_to_lack(&asked);
        self.own_what_the_table_names();
        self.asked.clear();
        self.failed.clear();
        self.broken.failed.clear();
        self.broken.accepted.clear();
        self.taken = None;
    }

    /// The next ask at the step's end: of the assets a live hold's set came to lack in the
    /// step that have neither the load of the version the index names in flight nor a
    /// failure the step recorded where `newest` answers it, the lowest, at the highest
    /// priority among the live holds whose sets lack it.
    fn next_end_ask(&self) -> Option<(AssetId, LoadPriority)> {
        if self.breaks(Rule::AsksNothingAtStepEnd) {
            return None;
        }
        let over_all: BTreeSet<AssetId> = if self.breaks(Rule::ComesToLackOverAllHolds) {
            self.holds.values().flat_map(|held| held.lacked.iter().copied()).collect()
        } else {
            BTreeSet::new()
        };
        let mut lacking: BTreeMap<AssetId, LoadPriority> = BTreeMap::new();
        let mut asks = BTreeSet::new();
        let mut first = None;
        for held in self.holds.values() {
            let lacked = self.lacked_by(held);
            for &id in &lacked {
                let priority = lacking.entry(id).or_insert(held.priority);
                *priority = (*priority).max(held.priority);
            }
            let before =
                if self.breaks(Rule::ComesToLackOverAllHolds) { &over_all } else { &held.lacked };
            for &id in lacked.difference(before) {
                if self.named_load(id).is_none() && !self.failed_in_step(id) {
                    asks.insert(id);
                    first.get_or_insert((id, held.priority));
                }
            }
        }
        if self.breaks(Rule::AsksHoldByHold) {
            return first;
        }
        let &id = asks.first()?;
        Some((id, lacking[&id]))
    }

    /// Whether the step recorded a failure of the version the index names for `id`, or of
    /// the asset where the index names none.
    fn failed_in_step(&self, id: AssetId) -> bool {
        if self.breaks(Rule::SkipsForAnyVersionsFailure) && self.broken.failed.contains(&id) {
            return true;
        }
        let named = self.index.get(&id).map(|version| version.to_bits());
        self.failed.contains(&(id, named))
    }

    /// At the step's end, the load in flight for each asset a live hold's set came to lack
    /// in the step is the hold's own, whoever's step it is and whichever ask accepted it;
    /// `end_asked` is what the step's end asked for.
    fn own_what_came_to_lack(&mut self, end_asked: &BTreeSet<AssetId>) {
        let mut holds = std::mem::take(&mut self.holds);
        for (&hold, held) in &mut holds {
            let lacked = self.lacked_by(held);
            for &id in lacked.difference(&held.lacked) {
                let skipped = self.breaks(Rule::OwnLoadsAreMembers) && !held.is_on(id)
                    || self.breaks(Rule::OwnOnlyFromItsStep) && self.taken != Some(hold)
                    || self.breaks(Rule::EndAsksAreNotOwn) && end_asked.contains(&id);
                let Some(key) = self.named_load(id).filter(|_| !skipped) else { continue };
                let found = !self.broken.accepted.contains(&key);
                if !(found && self.breaks(Rule::OwnIsWhatItsStepAccepted)) {
                    held.own.insert(key);
                }
            }
            held.lacked = lacked;
        }
        self.holds = holds;
    }

    /// Finds again, from the claims and holds alone, what is kept and what is wanted at
    /// which priority; unloads every resident version nothing keeps and cancels every load
    /// nothing wants.
    fn sweep(&mut self) {
        // Reachability: a kept version that is resident and current, and a wanted load,
        // keep the current version and want the named load of each dependency.
        let mut reached = Reached::default();
        for &key in self.claims.keys() {
            reached.reach(self, key);
        }
        for (hold, held) in &self.holds {
            match &held.on {
                Held::Set(set) => {
                    for member in set.iter() {
                        reached.reach_asset(self, member);
                    }
                }
                Held::Table(table) => {
                    for (id, version) in table.iter() {
                        self.reach_entry(&mut reached, *hold, key_of(id, version));
                    }
                }
            }
            for &key in self.broken.seen.get(hold).into_iter().flatten() {
                reached.reach(self, key);
            }
        }
        let loads_keep = !self.breaks(Rule::OnlyResidentDependantsKeep);
        while let Some(key) = reached.stack.pop() {
            let dependencies = match self.loads.get(&key) {
                Some(load) => load.dependencies(),
                None if self.is_current(key) => &self.resident(key).expect("kept").dependencies,
                None => continue,
            };
            for &dependency in dependencies {
                if loads_keep || !self.loads.contains_key(&key) {
                    reached.reach_asset(self, dependency);
                } else if let Some(load) = self.named_load(dependency) {
                    reached.reach(self, load);
                }
            }
        }
        let Reached { mut kept, wanted, .. } = reached;
        if self.breaks(Rule::KeepersAreCounted) {
            self.count_keepers(&mut kept);
        }

        // Priorities: a wanted load's own, from its claim and a renaming, and a kept
        // version's claim; then the holds' on what their members reach (the load of the
        // named version and the current version) and on the versions their tables name;
        // then what each load or kept current
        // version passes to what its dependencies reach, highest first so that each is
        // final once. Only a load's priority orders anything; a kept version's passes on.
        let through_versions = !self.breaks(Rule::PriorityPassesOnlyThroughLoads);
        let mut best: BTreeMap<VersionKey, LoadPriority> = BTreeMap::new();
        for &key in wanted.iter().chain(kept.iter().filter(|_| through_versions)) {
            let mut priority = self.loads.get(&key).map(|load| load.asked).unwrap_or_default();
            if let Some(&claimed) = self.claims.get(&key) {
                priority = priority.max(claimed);
            }
            best.insert(key, priority);
        }
        // What an asset reaches that a priority can be given: its named version's load,
        // and its current version where priorities pass through versions.
        let reached_by = |state: &Self, id: AssetId| {
            let current = state.current.get(&id).map(|&version| key_of(id, version));
            [state.named_load(id), current.filter(|_| through_versions)]
        };
        for hold in self.holds.values() {
            let nodes: Vec<VersionKey> = match &hold.on {
                Held::Set(set) => {
                    set.iter().flat_map(|id| reached_by(self, id)).flatten().collect()
                }
                Held::Table(_)
                    if self.breaks(Rule::TableRaisesNothing)
                        || self.breaks(Rule::TablePriorityStopsAtItsEntries) =>
                {
                    Vec::new()
                }
                Held::Table(table) => {
                    table.iter().map(|(id, version)| key_of(id, version)).collect()
                }
            };
            for node in nodes {
                if let Some(priority) = best.get_mut(&node) {
                    *priority = (*priority).max(hold.priority);
                }
            }
        }
        let mut buckets: Vec<Vec<VersionKey>> = vec![Vec::new(); 256];
        for (&key, priority) in &best {
            buckets[usize::from(priority.0)].push(key);
        }
        let mut done = BTreeSet::new();
        let inherits = !self.breaks(Rule::DependencyKeepsItsOwnPriority);
        for level in (0..=u8::MAX).rev() {
            while let Some(key) = buckets[usize::from(level)].pop() {
                if !inherits || best[&key].0 != level || !done.insert(key) {
                    continue;
                }
                let dependencies = match self.loads.get(&key) {
                    Some(load) => load.dependencies(),
                    None if self.is_current(key) => &self.resident(key).expect("kept").dependencies,
                    None => continue,
                };
                for &dependency in dependencies {
                    for node in reached_by(self, dependency).into_iter().flatten() {
                        // A version a broken rule keeps without reaching has no priority.
                        let Some(priority) = best.get_mut(&node) else { continue };
                        if priority.0 < level {
                            *priority = LoadPriority(level);
                            buckets[usize::from(level)].push(node);
                        }
                    }
                }
            }
        }

        if self.breaks(Rule::TablePriorityStopsAtItsEntries) {
            for hold in self.holds.values() {
                let Held::Table(table) = &hold.on else { continue };
                for (id, version) in table.iter() {
                    if let Some(priority) = best.get_mut(&key_of(id, version)) {
                        *priority = (*priority).max(hold.priority);
                    }
                }
            }
        }

        let releasing = self.broken.releasing.take();
        let releases_table = std::mem::take(&mut self.broken.releases_table);
        let unwanted: Vec<VersionKey> = self
            .loads
            .keys()
            .filter(|key| !wanted.contains(key) && !releases_table)
            .filter(|key| match &releasing {
                Some(_) if self.breaks(Rule::ReleaseLetsItsLoadsRun) => false,
                Some(set) if self.breaks(Rule::ReleaseCancelsOnlyItsMembers) => set.contains(key.0),
                _ => true,
            })
            .copied()
            .collect();
        for key in unwanted {
            let load = self.remove_load(key);
            self.discharge(load.size);
            self.stats.cancelled += 1;
        }
        for (key, mut priority) in best {
            let Some(load) = self.loads.get(&key) else { continue };
            if self.breaks(Rule::PriorityIsKeptFromAcceptance) {
                priority = load.priority;
            } else if self.breaks(Rule::PriorityNeverFalls) {
                priority = priority.max(load.priority);
            }
            if load.priority != priority && load.own.is_none() {
                let old = self.queued(load.priority, load.seq, key);
                let new = self.queued(priority, load.seq, key);
                self.waiting.remove(&old);
                self.waiting.insert(new);
            }
            self.loads.get_mut(&key).expect("wanted").priority = priority;
        }
        if self.breaks(Rule::NeverUnloads) {
            return;
        }
        let unkept: Vec<VersionKey> = self
            .outcomes
            .iter()
            .filter(|(key, outcome)| {
                matches!(outcome, Outcome::Resident(_)) && !kept.contains(*key)
            })
            .map(|(&key, _)| key)
            .collect();
        for &key in &unkept {
            self.unload_resident(key);
        }
        if !unkept.is_empty() {
            self.generation += 1;
        }
    }

    /// Adds to `kept` every resident current version that another one kept or added
    /// declares: keeping as a count of keepers, which a cycle keeps up by itself.
    fn count_keepers(&self, kept: &mut BTreeSet<VersionKey>) {
        let mut counted: BTreeSet<VersionKey> = self
            .outcomes
            .iter()
            .filter(|&(&key, outcome)| {
                matches!(outcome, Outcome::Resident(_)) && self.is_current(key)
            })
            .map(|(&key, _)| key)
            .filter(|key| !kept.contains(key))
            .collect();
        loop {
            let keepers: BTreeSet<AssetId> = kept
                .iter()
                .chain(&counted)
                .filter(|&&key| self.is_current(key))
                .flat_map(|&key| self.resident(key).expect("resident").dependencies.iter().copied())
                .collect();
            let before = counted.len();
            counted.retain(|key| keepers.contains(&key.0));
            if counted.len() == before {
                break;
            }
        }
        kept.extend(counted);
    }

    /// Takes a resident version out of the answers.
    fn unload_resident(&mut self, key: VersionKey) {
        let Some(Outcome::Resident(resident)) = self.outcomes.remove(&key) else {
            unreachable!("an unloaded version is resident")
        };
        if self.is_current(key) {
            self.current.remove(&key.0);
        }
        self.stats.resident_bytes -= resident.size;
        self.stats.charged_bytes -= resident.size;
        self.stats.unloaded += 1;
        if self.breaks(Rule::UnloadedContentIsKept) {
            self.broken.kept.push(resident.handle);
        }
    }

    /// Unloads `key` if it is resident, whatever keeps it: only a broken rule does.
    fn force_unload(&mut self, key: VersionKey) {
        if self.resident(key).is_some() {
            self.unload_resident(key);
            self.generation += 1;
        }
    }

    /// `set_budgets`: the new limits, and the refusal of every waiting load larger than
    /// the whole new window.
    fn set_budgets(&mut self, mut budgets: Budgets) {
        if self.breaks(Rule::NoMemoryLimit) {
            budgets.memory = MemoryBudget::UNBOUNDED;
        }
        self.budgets = budgets;
        let too_large: Vec<VersionKey> = self
            .waiting
            .iter()
            .map(|&(_, _, key)| key)
            .filter(|key| self.loads[key].size > budgets.io.in_flight_bytes)
            .collect();
        if !self.breaks(Rule::SmallerWindowRefusesNothing) {
            for key in too_large {
                self.stats.refused_in_flight += 1;
                self.end(key, Err(ErrorKind::ResourceExhausted));
            }
        }
        self.swept = true;
    }

    /// A live hold on `on`, named, with nothing asked for yet.
    fn take(&mut self, on: Held, priority: LoadPriority) -> HoldId {
        self.last_hold += 1;
        let hold = HoldId::from_bits(self.last_hold).expect("a count from one");
        let taken = Hold { on, priority, own: BTreeSet::new(), lacked: BTreeSet::new() };
        self.holds.insert(hold, taken);
        self.taken = Some(hold);
        self.swept = true;
        hold
    }

    fn hold(&mut self, set: &AssetSet, priority: LoadPriority) -> HoldId {
        let hold = self.take(Held::Set(set.clone()), priority);
        let mut members: Vec<AssetId> = set.iter().collect();
        if self.breaks(Rule::HoldTakesMembersDescending) {
            members.reverse();
        }
        for member in members {
            self.newest_once(member, priority, false);
            if self.breaks(Rule::HoldSkipsDependencies) {
                self.asks.clear();
            }
            self.ask_dependencies();
        }
        // Then each dependency the set lacks, the lowest first and each ask whole, until it
        // lacks none the step has not asked for: a member found current, or made current,
        // may be current without one.
        while !self.breaks(Rule::HoldAsksMembersOnly) {
            let unasked: Vec<AssetId> =
                self.lacked(set).into_iter().filter(|id| !self.asked.contains(id)).collect();
            let Some(&lowest) = unasked.first() else { break };
            if self.breaks(Rule::HoldAsksBreadthFirst) {
                for id in unasked {
                    self.newest_once(id, priority, false);
                }
            } else {
                self.newest_once(lowest, priority, false);
            }
            self.ask_dependencies();
        }
        hold
    }

    fn release(&mut self, hold: HoldId) -> Result<()> {
        let Some(Hold { on, .. }) = self.holds.remove(&hold) else {
            return Err(Error::new(
                ErrorKind::NotFound,
                "no live hold of this store has that name",
            ));
        };
        self.broken.seen.remove(&hold);
        if self.breaks(Rule::HoldNamesAreReused) {
            self.last_hold -= 1;
        }
        self.swept = true;
        let set = match on {
            Held::Set(set) => set,
            Held::Table(table) => {
                self.break_table_release(&table);
                return Ok(());
            }
        };
        for member in set.iter() {
            let current = self.current.get(&member).map(|&version| key_of(member, version));
            if let Some(key) = current.filter(|_| self.breaks(Rule::ReleaseUnloadsClaims)) {
                self.claims.remove(&key);
            }
            let shared = self.holds.values().any(|other| other.is_on(member));
            if let Some(key) = current.filter(|_| shared && self.breaks(Rule::ReleaseUnloadsShared))
            {
                self.force_unload(key);
            }
            if self.breaks(Rule::ReleaseForgetsFailures) {
                self.newest_failure.remove(&member);
                self.outcomes.retain(|&(id, _), outcome| {
                    id != member || matches!(outcome, Outcome::Resident(_))
                });
            }
        }
        self.broken.releasing = Some(set);
        Ok(())
    }

    /// `unload`: the claim on the version withdrawn.
    fn unload(&mut self, key: VersionKey) {
        if self.claims.remove(&key).is_none() {
            return;
        }
        if self.breaks(Rule::UnloadIgnoresDependants)
            || self.breaks(Rule::UnloadIgnoresTables) && self.named_by_a_table(key)
        {
            self.force_unload(key);
        }
        if self.breaks(Rule::UnloadCancelsHeldLoads) && self.loads.contains_key(&key) {
            let load = self.remove_load(key);
            self.discharge(load.size);
            self.stats.cancelled += 1;
        }
        self.swept = true;
    }

    /// The index names, for `id`, the version provided last that the source still holds.
    fn withdraw(&mut self, id: AssetId, version: AssetVersion) {
        let key = key_of(id, version);
        self.source.remove(&key);
        if self.breaks(Rule::WithdrawalUnloads) {
            self.force_unload(key);
        }
        if self.index.get(&id) != Some(&version) {
            return;
        }
        let behind = self
            .source
            .range((id, 0)..=(id, u64::MAX))
            .max_by_key(|(_, provided)| provided.order)
            .map(|(&(_, bits), _)| AssetVersion::from_bits(bits).expect("a version"));
        match behind {
            Some(behind) => self.index.insert(id, behind),
            None => self.index.remove(&id),
        };
        if self.breaks(Rule::WithdrawnLoadRunsUnrecorded) && self.loads.contains_key(&key) {
            // Kept going by a claim of its own, and dropped at its end.
            self.claims.insert(key, LoadPriority(0));
            self.broken.dropped.insert(key);
            return;
        }
        self.renamed(id, Some(version));
    }
}

/// The strongly connected components of the graph over `nodes` whose edges `edges`
/// gives, by an iterative Tarjan: a chain of loads is as long as a cook makes it, and a
/// thread's stack is not.
fn strongly_connected(
    nodes: impl Iterator<Item = VersionKey>,
    edges: impl Fn(VersionKey) -> Vec<VersionKey>,
) -> Vec<Vec<VersionKey>> {
    struct Visit {
        index: usize,
        low: usize,
        on_stack: bool,
    }
    let mut visits: BTreeMap<VersionKey, Visit> = BTreeMap::new();
    let mut stack = Vec::new();
    let mut components = Vec::new();
    for root in nodes {
        if visits.contains_key(&root) {
            continue;
        }
        let mut frames = vec![(root, edges(root), 0)];
        let index = visits.len();
        visits.insert(root, Visit { index, low: index, on_stack: true });
        stack.push(root);
        while let Some((node, targets, next)) = frames.last_mut() {
            let node = *node;
            if let Some(&target) = targets.get(*next) {
                *next += 1;
                match visits.get(&target) {
                    None => {
                        let index = visits.len();
                        visits.insert(target, Visit { index, low: index, on_stack: true });
                        stack.push(target);
                        frames.push((target, edges(target), 0));
                    }
                    Some(visit) if visit.on_stack => {
                        let index = visit.index;
                        let low = &mut visits.get_mut(&node).expect("opened").low;
                        *low = (*low).min(index);
                    }
                    Some(_) => {}
                }
                continue;
            }
            frames.pop();
            let Visit { index, low, .. } = visits[&node];
            if let Some((parent, _, _)) = frames.last() {
                let parent_low = &mut visits.get_mut(parent).expect("opened").low;
                *parent_low = (*parent_low).min(low);
            }
            if low == index {
                let mut component = Vec::new();
                loop {
                    let member = stack.pop().expect("the component's members are stacked");
                    visits.get_mut(&member).expect("opened").on_stack = false;
                    component.push(member);
                    if member == node {
                        break;
                    }
                }
                components.push(component);
            }
        }
    }
    components
}

impl PublishedAssets for ReferenceStore {
    fn request(&self, id: AssetId, version: AssetVersion, priority: LoadPriority) {
        if !id.is_none() {
            let mut state = self.state();
            state.exact(id, version, priority, true);
            state.finish_step();
        }
    }

    fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
        self.state().get(id, version)
    }
}

impl AssetCatalog for ReferenceStore {
    fn request_newest(&self, id: AssetId, priority: LoadPriority) {
        if !id.is_none() {
            let mut state = self.state();
            state.newest_once(id, priority, true);
            state.ask_dependencies();
            state.finish_step();
        }
    }

    fn newest(&self, id: AssetId) -> Readiness<UntypedHandle> {
        self.state().newest(id)
    }

    fn resolve(&self, set: &AssetSet) -> Readiness<VersionTable> {
        self.state().resolve(set)
    }

    fn generation(&self) -> u64 {
        self.state().generation
    }
}
