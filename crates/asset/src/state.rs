//! What the store decides under its lock: the mounted packs, the loads in flight, the
//! claims and holds, the budgets, and every rule of `README.md`, "Behaviour the signatures
//! cannot express" and "Residency", that says when a load is accepted, started, ended or
//! cancelled and when a version is unloaded. What lookups read is the store's own copy of
//! [`Published`], which a step changes here and the store publishes after it.
//!
//! Nothing here reads, spawns, wakes, waits, drops what a step lets go of, or tells a
//! `tracing` subscriber anything: a [`Step`] collects each of those as [`Effects`], which
//! the store carries out once the lock is released. A lock holder runs the store's own map
//! work and nothing else.
//!
//! Every walk over dependencies (accepting a load's dependencies, a mount's rule 3, a
//! cycle's search and decision, residency's keeping, `resolve`) is a loop over a work
//! list, never a recursion per link, so a chain is as long as a cook makes it.
//!
//! Residency's keeping is incremental: a step changes what reaches a load, a version or an
//! asset only below what it changed. What it adds (a claim, a hold, an accepted load, a
//! version made current, a load newly named) it passes down while that raises something;
//! below what it may have taken away (a release, an unload, a version no longer current, a
//! load ended or renamed) it finds the reach again from what lies outside that region. So
//! a step's work follows what it changes, not what the store holds; with the feature
//! `test-hooks` a store can check every step against a sweep from the claims and holds.

use std::borrow::Cow;
use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::btree_map::Entry as MapEntry;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::task::Waker;

use lactose_asset_api::{
    AssetFailure, AssetId, AssetKind, AssetSet, AssetVersion, Budgets, ErasedLoader, HoldId,
    LoadPriority, UntypedHandle, VersionTable,
};
use lactose_core::{Error, ErrorKind, Result};
use lactose_io::File;
use lactose_task::Task;

use crate::map::SharedMap;
use crate::pack::Entry;
use crate::published::{Answer, AssetEntry, Held, LiveHold, Published};
use crate::trace::{LoadTrace, Trace};

/// The loaders, one per kind, fixed for the store's life.
pub(crate) type Loaders = BTreeMap<AssetKind, ErasedLoader>;

/// A load, a published version or a recorded failure: one `(AssetId, AssetVersion)`.
pub(crate) type Key = (AssetId, u64);

pub(crate) fn key(id: AssetId, version: AssetVersion) -> Key {
    (id, version.to_bits())
}

/// An ID, a version or a kind as `AssetFailure`'s `Display` writes them.
pub(crate) struct Hex(pub(crate) u64);

impl fmt::Display for Hex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#018x}", self.0)
    }
}

/// A mounted pack: its open file and its decoded index, sorted by ID.
pub(crate) struct Pack {
    pub(crate) file: File,
    pub(crate) entries: Vec<Entry>,
}

impl Pack {
    fn find(&self, id: AssetId) -> Option<usize> {
        self.entries.binary_search_by_key(&id, |entry| entry.id).ok()
    }
}

/// One place in the mount order: the path its `mount` was given, and the pack from the
/// moment the mount resolved `Ok` until it is retired.
struct Place {
    path: PathBuf,
    pack: Option<Arc<Pack>>,
}

/// One entry of one mounted pack.
#[derive(Clone)]
struct Source {
    pack: Arc<Pack>,
    place: usize,
    index: usize,
}

impl Source {
    fn entry(&self) -> &Entry {
        &self.pack.entries[self.index]
    }
}

/// Why a version failed, for the rules that decide what a mount retries.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Cause {
    /// No mounted pack held the version: neither of the version nor of the source.
    Absent,
    /// The same content would fail the same way from any pack.
    Version,
    /// Another pack that holds the version might load it.
    Source,
    /// A declared dependency failed: this one, the lowest that did.
    Dependency(AssetId),
    /// A budget refused the load, when it was accepted, while it waited for the window or
    /// when it would have read again.
    Refused,
}

/// Steps 2 to 4 of a load, as far as they have gone.
pub(crate) enum Own {
    /// Accepted, and waiting for the window: no task, no read.
    Waiting,
    /// In the window: its task reads, checks and loads.
    Running,
    Done(std::result::Result<UntypedHandle, (Error, Cause)>),
}

impl Own {
    fn done(&self) -> bool {
        matches!(self, Self::Done(_))
    }
}

/// A load in flight that another was found to wait for, directly or through others.
#[derive(Clone, Copy)]
struct Behind {
    target: Key,
    /// The target's `seq` and the rename count when it was found: the finding holds while
    /// that load's steps 3 and 4 still run and nothing has been renamed since.
    seq: u64,
    renames: u64,
}

struct Load {
    id: AssetId,
    version: AssetVersion,
    /// The entry it reads, and the place of the pack that holds it.
    entry: Entry,
    place: usize,
    /// The pack, until the load is started: its task holds the file until its read ends.
    pack: Option<Arc<Pack>>,
    own: Own,
    /// The order of acceptance, for [`Settled`](crate::Settled) and among equal priorities.
    seq: u64,
    /// Which run of steps 3 and 4 is the load's: a load that reads again from a newer
    /// source (rule 2) runs them again, and the earlier run's task and result are stale.
    run: u64,
    task: Option<Task<()>>,
    trace: Arc<LoadTrace>,
    /// Lets a cycle search that reaches this load jump to a load that still runs instead
    /// of walking the same path again, while the finding holds.
    behind: Option<Behind>,
    /// What it charges and holds in the window: the entry's decoded length, or zero for a
    /// kind with no loader.
    size: u64,
    /// The priority a renaming asked for it again at, beside its wanters'.
    asked: LoadPriority,
    /// The priority it waits at: the higher of its reach's and `asked`.
    priority: LoadPriority,
}

impl Load {
    fn dependencies(&self) -> &[AssetId] {
        self.entry.header.dependencies()
    }
}

/// A waiting load's place in the order loads start in.
type Queued = (Reverse<LoadPriority>, u64, Key);

struct Hold {
    on: Held,
    priority: LoadPriority,
    /// The loads in flight that are the hold's own (`lactose-asset-api`'s `README.md`,
    /// "Residency", *A hold's own loads* and *A hold on a table*).
    own: BTreeSet<Key>,
    /// What the set reaches through current versions, and of that what it lacks, as of
    /// the last change to a current version a step has followed (`Step::follow_currents`).
    /// Both empty for good for a hold on a table, which has no set.
    reached: BTreeSet<AssetId>,
    lacked: BTreeSet<AssetId>,
}

/// A dependency to ask for as by `request_newest`, at its dependant's priority, with a
/// claim if the dependant's load carries one.
struct Ask {
    id: AssetId,
    priority: LoadPriority,
    claim: bool,
}

/// What a declared dependency is to a load that waits for it.
enum DepState {
    Current,
    Failed(ErrorKind),
    /// No current version; the load of the named version is in flight.
    Waiting(Key),
}

enum Ending {
    /// Steps 3 and 4 decide: published, or failed for itself.
    Own,
    /// Failed for `dependency`, with `kind`.
    Dependency { dependency: AssetId, kind: ErrorKind, message: Cow<'static, str> },
}

/// A run of steps 3 and 4 to spawn once the lock is released.
pub(crate) struct Spawn {
    pub(crate) id: AssetId,
    pub(crate) version: AssetVersion,
    pub(crate) seq: u64,
    pub(crate) run: u64,
    pub(crate) file: File,
    pub(crate) entry: Entry,
    pub(crate) trace: Arc<LoadTrace>,
}

/// What a step leaves for after the lock, carried out in this order: what to tell the
/// subscriber, waits to wake, values to drop, tasks of cancelled loads to drop, task
/// handles of ended loads to let go, and loads to spawn.
#[derive(Default)]
pub(crate) struct Effects {
    pub(crate) traces: Vec<Trace>,
    pub(crate) wakers: Vec<Waker>,
    /// What the step let go of whose drop may run code that is not the store's: an
    /// asset, an error's source, a span, a pack's file, a published value.
    pub(crate) dropped: Vec<Box<dyn Send>>,
    /// Dropping a cancelled load's task cancels it: a read the pool has not started never
    /// starts.
    pub(crate) cancelled: Vec<Task<()>>,
    pub(crate) tasks: Vec<Task<()>>,
    pub(crate) spawns: Vec<Spawn>,
}

/// The budgets, which a store starts without.
#[derive(Clone, Copy)]
struct Limits(Budgets);

impl Default for Limits {
    fn default() -> Self {
        Self(Budgets::UNBOUNDED)
    }
}

/// What reaches a load, a resident version or an asset from the claims and holds: the
/// highest priority among what wants it, and whether a hold on a set reaches it, which is
/// what follows it. A hold on a table follows nothing, so what only one of those reaches is
/// reached and not held.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Reach {
    priority: LoadPriority,
    held: bool,
}

impl Reach {
    fn join(one: Option<Self>, other: Option<Self>) -> Option<Self> {
        match (one, other) {
            (Some(one), Some(other)) => Some(Self {
                priority: one.priority.max(other.priority),
                held: one.held || other.held,
            }),
            (one, other) => one.or(other),
        }
    }
}

/// The reaches an asset's dependants pass on to it, counted: so that what reaches it from
/// outside a region is what is counted less what the region passes, read without a walk
/// of its dependants.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
struct Incoming {
    /// Each priority passed on, ascending, with how many pass it; no count is zero.
    priorities: Vec<(LoadPriority, u32)>,
    /// How many of them a hold on a set reaches.
    held: u32,
}

impl Incoming {
    fn add(&mut self, reach: Reach) {
        match self.priorities.binary_search_by_key(&reach.priority, |&(priority, _)| priority) {
            Ok(at) => self.priorities[at].1 += 1,
            Err(at) => self.priorities.insert(at, (reach.priority, 1)),
        }
        self.held += u32::from(reach.held);
    }

    /// Takes away one `reach` that `add` counted; whether nothing is left.
    fn take(&mut self, reach: Reach) -> bool {
        let at = self
            .priorities
            .binary_search_by_key(&reach.priority, |&(priority, _)| priority)
            .expect("a reach taken away was counted");
        self.priorities[at].1 -= 1;
        if self.priorities[at].1 == 0 {
            self.priorities.remove(at);
        }
        self.held -= u32::from(reach.held);
        self.priorities.is_empty()
    }

    fn count(&self, priority: LoadPriority) -> u32 {
        self.priorities
            .binary_search_by_key(&priority, |&(priority, _)| priority)
            .map_or(0, |at| self.priorities[at].1)
    }

    /// The join of what is counted less `taken`, which it counted: a look at no more
    /// priorities than `taken` holds, and one.
    fn join_less(&self, taken: Option<&Incoming>) -> Option<Reach> {
        let Some(taken) = taken else {
            let &(priority, _) = self.priorities.last()?;
            return Some(Reach { priority, held: self.held > 0 });
        };
        let &(priority, _) = self
            .priorities
            .iter()
            .rev()
            .find(|&&(priority, count)| count > taken.count(priority))?;
        Some(Reach { priority, held: self.held > taken.held })
    }
}

/// The dependencies `key` reaches if something reaches it: a load's, and a current
/// version's; a version that is not current reaches none.
fn reaches<'s>(
    loads: &'s BTreeMap<Key, Load>,
    published: &'s Published,
    key: Key,
) -> Option<&'s [AssetId]> {
    match loads.get(&key) {
        Some(load) => Some(load.dependencies()),
        None if published.current(key.0).map(AssetVersion::to_bits) == Some(key.1) => {
            published.resident(key).map(|(dependencies, _)| &**dependencies)
        }
        None => None,
    }
}

/// `hold` reaches `id` no more.
fn forget_reach(reached_by: &mut BTreeMap<AssetId, BTreeSet<HoldId>>, id: AssetId, hold: HoldId) {
    let holds = reached_by.get_mut(&id).expect("a reached asset has its holds");
    holds.remove(&hold);
    if holds.is_empty() {
        reached_by.remove(&id);
    }
}

/// `hold` names `at` no more, whether an asset or a version.
fn forget_hold<T: Ord>(
    held: &mut BTreeMap<T, BTreeSet<(LoadPriority, HoldId)>>,
    at: T,
    hold: (LoadPriority, HoldId),
) {
    let holds = held.get_mut(&at).expect("what a live hold names has its holds");
    holds.remove(&hold);
    if holds.is_empty() {
        held.remove(&at);
    }
}

/// The dependencies the current version of `id` declares, if it has one.
fn current_dependencies(published: &Published, id: AssetId) -> Option<&[AssetId]> {
    let version = published.current(id)?;
    Some(published.resident(key(id, version)).expect("a current version is resident").0)
}

/// What `key`, reached by `reach`, passes on to its dependencies: a load its reach at its
/// own priority, which counts what a renaming asked; a current version its reach.
fn passed(loads: &BTreeMap<Key, Load>, key: Key, reach: Reach) -> Reach {
    match loads.get(&key) {
        Some(load) => Reach { priority: reach.priority.max(load.asked), ..reach },
        None => reach,
    }
}

/// What `key`, reached by `reach`, passes on and to which assets, if it reaches any: what
/// [`Incoming`] counts for it.
fn contribution<'s>(
    loads: &'s BTreeMap<Key, Load>,
    published: &'s Published,
    key: Key,
    reach: Reach,
) -> Option<(Reach, &'s [AssetId])> {
    let dependencies = reaches(loads, published, key)?;
    Some((passed(loads, key, reach), dependencies))
}

/// Where the keeping looks again from: an asset, which reaches its current version and
/// the load of its named version, or a load or a resident version.
#[derive(Clone, Copy, Debug)]
enum Seed {
    Asset(AssetId),
    Node(Key),
}

/// What a sweep from the claims and holds alone has reached: the check of the
/// incremental keeping that the feature `test-hooks` builds.
#[cfg(feature = "test-hooks")]
#[derive(Default)]
struct Reached {
    kept: BTreeSet<Key>,
    wanted: BTreeSet<Key>,
    /// Reached, and its dependencies not yet looked at.
    stack: Vec<Key>,
    /// The assets reached, each once.
    assets: BTreeSet<AssetId>,
}

#[cfg(feature = "test-hooks")]
impl Reached {
    fn reach(&mut self, state: &State, key: Key) {
        let fresh = if state.loads.contains_key(&key) {
            self.wanted.insert(key)
        } else {
            state.published.resident(key).is_some() && self.kept.insert(key)
        };
        if fresh {
            self.stack.push(key);
        }
    }

    /// The current version of `id` and the load of the version the index names.
    fn reach_asset(&mut self, state: &State, id: AssetId) {
        if !self.assets.insert(id) {
            return;
        }
        if let Some(version) = state.published.current(id) {
            self.reach(state, key(id, version));
        }
        if let Some(load) = state.named_load(id) {
            self.reach(state, load);
        }
    }

    /// A wanted load, and a kept version that is current, reach each dependency.
    fn walk(&mut self, state: &State) {
        while let Some(key) = self.stack.pop() {
            let dependencies = match state.loads.get(&key) {
                Some(load) => load.dependencies(),
                None if state.is_current(key) => state.published.resident(key).expect("kept").0,
                None => continue,
            };
            for &dependency in dependencies {
                self.reach_asset(state, dependency);
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    /// One per call of `Store::mount`, in call order.
    places: Vec<Place>,
    /// For each asset a mounted pack holds, where its named entry is: the latest place
    /// that holds it, and the entry's index there.
    named: BTreeMap<AssetId, (usize, usize)>,
    /// Mounts and retirements so far: the only steps that rename.
    renames: u64,
    /// The store's own copy of what lookups read, and whether this step changed it.
    published: Published,
    changed: bool,
    /// The resident versions, and for each asset the assets whose current version is
    /// resident and declares it.
    resident: BTreeSet<Key>,
    declarers: BTreeMap<AssetId, BTreeSet<AssetId>>,
    /// Assets a request follows, for the store's life. A hold on a set follows what it
    /// reaches (`asset_reach`).
    claim_followed: BTreeSet<AssetId>,
    loads: BTreeMap<Key, Load>,
    /// The loads that wait for the window, in the order they start in.
    waiting: BTreeSet<Queued>,
    /// For each asset, the loads in flight that declare it.
    waiters: BTreeMap<AssetId, BTreeSet<Key>>,
    /// For each asset, the versions whose last load failed for it (rule 3). Entries go
    /// stale when a version is retried and are checked against the answers when read.
    failed_for: BTreeMap<AssetId, BTreeSet<Key>>,
    next_seq: u64,
    next_run: u64,
    /// The `seq` of every load in flight.
    in_flight: BTreeSet<u64>,
    /// The `seq` and run of every spawned task that has not ended, a cancelled load's
    /// included.
    runs: BTreeSet<(u64, u64)>,
    /// Each `Settled` waiting: its mark (the loads accepted before its first poll) and its
    /// waker, by a number of its own.
    settling: BTreeMap<u64, (u64, Waker)>,
    next_settling: u64,
    /// The standing claims, each at the highest priority a request placed it with.
    claims: BTreeMap<Key, LoadPriority>,
    holds: BTreeMap<HoldId, Hold>,
    /// For each asset a live hold's set names, those holds, by priority; and for each
    /// version a live hold's table names, those holds.
    held: BTreeMap<AssetId, BTreeSet<(LoadPriority, HoldId)>>,
    held_versions: BTreeMap<Key, BTreeSet<(LoadPriority, HoldId)>>,
    /// For each asset a live hold's set reaches, those holds; and for each load in flight
    /// that is a hold's own, those holds.
    reached_by: BTreeMap<AssetId, BTreeSet<HoldId>>,
    owners: BTreeMap<Key, BTreeSet<HoldId>>,
    /// What reaches each wanted load and each kept version: its claim, the holds whose
    /// tables name it, and its asset's reach where it is the asset's current version or the
    /// load of its named version.
    /// Changed only through `put_reach`, which keeps `incoming`.
    reach: BTreeMap<Key, Reach>,
    /// For each asset, what the reached loads and current versions that declare it pass
    /// on (`contribution`), counted. Kept wherever a reach, a load, what a renaming asked
    /// of a load, or a current version changes, through `tally`.
    incoming: BTreeMap<AssetId, Incoming>,
    /// What reaches each asset a live hold's set names or a reached load or current version
    /// declares: the holds whose sets name it, and what those dependants pass on.
    asset_reach: BTreeMap<AssetId, Reach>,
    last_hold: u64,
    limits: Limits,
    /// Set once the last handle is gone: nothing is published, and no loader is called
    /// by a load that has not passed its check, from then on.
    closed: bool,
    /// Whether every step checks the keeping against a full sweep (`hooks`).
    #[cfg(feature = "test-hooks")]
    pub(crate) check: bool,
    /// The items the keeping has visited, in every step so far (`hooks`).
    #[cfg(feature = "test-hooks")]
    pub(crate) work: u64,
}

impl State {
    /// Takes the next place in the mount order, for a mount of `path`.
    pub(crate) fn take_place(&mut self, path: PathBuf) -> usize {
        self.places.push(Place { path, pack: None });
        self.places.len() - 1
    }

    /// The last handle is gone: marks the store closed and hands back every load's task,
    /// to be dropped, which cancels it, once the lock is released.
    pub(crate) fn close(&mut self) -> Vec<Task<()>> {
        self.closed = true;
        self.loads.values_mut().filter_map(|load| load.task.take()).collect()
    }

    /// The next value for lookups, if the step changed it.
    pub(crate) fn publish(&mut self) -> Option<Arc<Published>> {
        std::mem::take(&mut self.changed).then(|| Arc::new(self.published.clone()))
    }

    /// Whether run `run` of the load `key` is still wanted: the store is open and the
    /// load is the one started for that run.
    pub(crate) fn wanted(&self, key: Key, run: u64) -> bool {
        !self.closed && self.running(key, run)
    }

    /// Whether the load `key` is in flight and in the window for its run `run`.
    fn running(&self, key: Key, run: u64) -> bool {
        self.loads.get(&key).is_some_and(|load| load.run == run && matches!(load.own, Own::Running))
    }

    fn pack_at(&self, place: usize) -> &Arc<Pack> {
        self.places[place].pack.as_ref().expect("a place in the index is mounted")
    }

    /// The asset's named entry: in the mounted pack with the latest place that holds it.
    fn named(&self, id: AssetId) -> Option<Source> {
        let &(place, index) = self.named.get(&id)?;
        Some(Source { pack: Arc::clone(self.pack_at(place)), place, index })
    }

    fn named_version(&self, id: AssetId) -> Option<AssetVersion> {
        let &(place, index) = self.named.get(&id)?;
        Some(self.pack_at(place).entries[index].version)
    }

    /// The load of the version the index names for `id`, if it is in flight.
    fn named_load(&self, id: AssetId) -> Option<Key> {
        let key = key(id, self.named_version(id)?);
        self.loads.contains_key(&key).then_some(key)
    }

    /// The mounted pack with the latest place that holds exactly `version` of `id`, for an
    /// exact request, a hold on a table and a load that failed for its source: one map
    /// search for the named version, and for another one search of each mounted pack's
    /// index.
    ///
    /// The named entry is the one the search would find first: `named` holds the latest
    /// place that has the asset at any version, so no later pack has it at this one, and
    /// both steps that change the mount order bring `named` to it before they ask for
    /// anything.
    fn source(&self, id: AssetId, version: AssetVersion) -> Option<Source> {
        let named = self.named(id).filter(|named| named.entry().version == version);
        named.or_else(|| self.search(id, version))
    }

    /// `source` by the packs' indexes alone, latest place first.
    fn search(&self, id: AssetId, version: AssetVersion) -> Option<Source> {
        self.places.iter().enumerate().rev().find_map(|(place, at)| {
            let pack = at.pack.as_ref()?;
            let index = pack.find(id).filter(|&index| pack.entries[index].version == version)?;
            Some(Source { pack: Arc::clone(pack), place, index })
        })
    }

    fn is_current(&self, key: Key) -> bool {
        self.published.current(key.0).map(AssetVersion::to_bits) == Some(key.1)
    }

    /// What `set` reaches through current versions, and of that what it lacks
    /// (`lactose-asset-api`'s `README.md`, "Residency", *What a set reaches*).
    fn reach_of(&self, set: &AssetSet) -> (BTreeSet<AssetId>, BTreeSet<AssetId>) {
        let mut reached: BTreeSet<AssetId> = set.iter().collect();
        let mut walk: Vec<AssetId> = set.iter().collect();
        let mut lacked = BTreeSet::new();
        while let Some(id) = walk.pop() {
            let Some(dependencies) = current_dependencies(&self.published, id) else {
                lacked.insert(id);
                continue;
            };
            walk.extend(dependencies.iter().copied().filter(|&at| reached.insert(at)));
        }
        (reached, lacked)
    }

    /// The highest priority among the live holds whose sets lack `id`, if any does.
    fn lacking(&self, id: AssetId) -> Option<LoadPriority> {
        let holds = self.reached_by.get(&id)?.iter().map(|hold| &self.holds[hold]);
        holds.filter(|held| held.lacked.contains(&id)).map(|held| held.priority).max()
    }

    /// Whether a request follows `id`, or a live hold's set names or reaches it.
    fn followed(&self, id: AssetId) -> bool {
        self.claim_followed.contains(&id) || self.asset_reach.get(&id).is_some_and(|r| r.held)
    }

    /// What the live holds whose sets name `id` give it.
    fn held_reach(&self, id: AssetId) -> Option<Reach> {
        let &(priority, _) = self.held.get(&id)?.last()?;
        Some(Reach { priority, held: true })
    }

    /// What names the version `key` itself gives it: its claim, and the live holds whose
    /// tables name it.
    fn named_reach(&self, key: Key) -> Option<Reach> {
        let claimed = self.claims.get(&key).copied();
        let held = self.held_versions.get(&key).and_then(|holds| holds.last());
        let priority = claimed.max(held.map(|&(priority, _)| priority))?;
        Some(Reach { priority, held: false })
    }

    /// Whether `key` is a load in flight or a resident version.
    fn is_node(&self, key: Key) -> bool {
        self.loads.contains_key(&key) || self.resident.contains(&key)
    }

    /// Whether `key` is what its asset reaches: its current version, or the load of its
    /// named version.
    fn attached(&self, key: Key) -> bool {
        self.is_current(key) || self.named_load(key.0) == Some(key)
    }

    /// What `id` reaches: its current version and the load of its named version.
    fn nodes_of(&self, id: AssetId) -> [Option<Key>; 2] {
        [self.published.current(id).map(|version| key(id, version)), self.named_load(id)]
    }

    fn reaches(&self, key: Key) -> Option<&[AssetId]> {
        reaches(&self.loads, &self.published, key)
    }

    fn passed(&self, key: Key, reach: Reach) -> Reach {
        passed(&self.loads, key, reach)
    }

    /// What `key` passes on and to which assets, as `incoming` counts it.
    fn contribution(&self, key: Key) -> Option<(Reach, &[AssetId])> {
        contribution(&self.loads, &self.published, key, *self.reach.get(&key)?)
    }

    /// Counts what `key` passes on into `incoming`, or takes it away. A change to what
    /// `contribution` gives for `key` takes it away before and counts it after.
    fn tally(&mut self, key: Key, counted: bool) {
        let Some(&reach) = self.reach.get(&key) else { return };
        let Some((passed, dependencies)) = contribution(&self.loads, &self.published, key, reach)
        else {
            return;
        };
        for &dependency in dependencies {
            if counted {
                self.incoming.entry(dependency).or_default().add(passed);
            } else {
                let incoming = self.incoming.get_mut(&dependency).expect("counted");
                if incoming.take(passed) {
                    self.incoming.remove(&dependency);
                }
            }
        }
    }

    /// Records what reaches `key`, or that nothing does.
    fn put_reach(&mut self, key: Key, reach: Option<Reach>) {
        if self.reach.get(&key).copied() == reach {
            return;
        }
        self.tally(key, false);
        match reach {
            Some(reach) => self.reach.insert(key, reach),
            None => self.reach.remove(&key),
        };
        self.tally(key, true);
    }

    /// Adds to the count of the keeping's work, which only the feature `test-hooks` keeps.
    fn count(&mut self, work: u64) {
        #[cfg(feature = "test-hooks")]
        {
            self.work += work;
        }
        #[cfg(not(feature = "test-hooks"))]
        let _ = work;
    }

    /// The loads and current versions that declare `id`: the check's alone, since the
    /// keeping reads what they pass on from `incoming`.
    #[cfg(feature = "test-hooks")]
    fn dependants(&self, id: AssetId) -> impl Iterator<Item = Key> + '_ {
        let loads = self.waiters.get(&id).into_iter().flatten().copied();
        let versions = self.declarers.get(&id).into_iter().flatten().map(|&declarer| {
            key(declarer, self.published.current(declarer).expect("a declarer is current"))
        });
        loads.chain(versions)
    }

    /// The lowest `seq` a wait may still be waiting for: of a load in flight, or of a
    /// spawned task that has not ended.
    fn floor(&self) -> u64 {
        let load = self.in_flight.first().copied().unwrap_or(u64::MAX);
        let run = self.runs.first().map_or(u64::MAX, |&(seq, _)| seq);
        load.min(run)
    }

    /// For a `Settled` at its poll, with a clone of its waker made before the lock: whether
    /// it is done, else the waker registered. Hands back the wakers it no longer keeps, to
    /// be dropped after the lock. `slot` and `mark` are taken at the first poll.
    pub(crate) fn poll_settled(
        &mut self,
        slot: &mut Option<(u64, u64)>,
        waker: Waker,
    ) -> (bool, [Option<Waker>; 2]) {
        let (number, mark) = *slot.get_or_insert_with(|| {
            self.next_settling += 1;
            (self.next_settling, self.next_seq)
        });
        if self.floor() >= mark {
            let old = self.settling.remove(&number).map(|(_, old)| old);
            return (true, [old, Some(waker)]);
        }
        if let Some((_, old)) = self.settling.get(&number)
            && old.will_wake(&waker)
        {
            return (false, [Some(waker), None]);
        }
        let old = self.settling.insert(number, (mark, waker)).map(|(_, old)| old);
        (false, [old, None])
    }

    /// A `Settled` dropped before it resolved: its waker, to be dropped after the lock.
    pub(crate) fn forget_settled(&mut self, number: u64) -> Option<Waker> {
        self.settling.remove(&number).map(|(_, waker)| waker)
    }

    /// Hands a spawned run its load's task slot, unless the load is no longer the one
    /// spawned or the store is closed; then the task comes back, to be dropped after the
    /// lock. A run whose load has ended has made its last step, and one whose load was
    /// cancelled is cancelled by that drop.
    pub(crate) fn give_task(&mut self, key: Key, run: u64, task: Task<()>) -> Option<Task<()>> {
        if self.closed {
            return Some(task);
        }
        match self.loads.get_mut(&key) {
            Some(load) if load.run == run && matches!(load.own, Own::Running) => {
                load.task.replace(task)
            }
            _ => Some(task),
        }
    }
}

/// One critical section that may change something.
pub(crate) struct Step<'a> {
    pub(crate) state: &'a mut State,
    pub(crate) loaders: &'a Loaders,
    pub(crate) effects: Effects,
    /// Loads whose end may have become decidable.
    work: Vec<Key>,
    asks: Vec<Ask>,
    /// Where the step added to what reaches something, and where it may have taken from it.
    raised: Vec<Seed>,
    lowered: Vec<Seed>,
    /// Cycle searches this step made, and the loads they visited.
    searches: u64,
    visits: Cell<u64>,
    /// The assets whose current version the step changed and the holds' reaches have
    /// not yet followed: replaced or withdrawn in a way that may take from a reach, or
    /// made current where there was none.
    currents: Vec<AssetId>,
    /// The assets whose current version the step replaced with one that declares what it
    /// declared and more, with what it adds, which the holds' reaches have not yet followed.
    extended: Vec<(AssetId, Vec<AssetId>)>,
    /// The lowest asset a live hold's set came to lack since a hold's step last looked at
    /// its own: below it, that look's asks still stand.
    lacked_low: Option<AssetId>,
    /// For each live hold and asset whose lacking the step changed, whether the set lacked
    /// the asset at the step's start: what a set comes to lack is read from these alone.
    lacks: BTreeMap<(HoldId, AssetId), bool>,
    /// What the step asked for as `request_newest` asks, and of that what its end did.
    asked: BTreeSet<AssetId>,
    asked_at_end: BTreeSet<AssetId>,
    /// The failures the step recorded where `newest` answers them: of the version the
    /// index names, or of the asset where the index names none.
    failed: BTreeSet<(AssetId, Option<u64>)>,
    /// The hold on a table the step took, until its end makes the loads in flight of what
    /// the table names the hold's own.
    taken: Option<(HoldId, Arc<VersionTable>)>,
}

impl<'a> Step<'a> {
    pub(crate) fn new(state: &'a mut State, loaders: &'a Loaders) -> Self {
        Self {
            state,
            loaders,
            effects: Effects::default(),
            work: Vec::new(),
            asks: Vec::new(),
            raised: Vec::new(),
            lowered: Vec::new(),
            searches: 0,
            visits: Cell::new(0),
            currents: Vec::new(),
            extended: Vec::new(),
            lacked_low: None,
            lacks: BTreeMap::new(),
            asked: BTreeSet::new(),
            asked_at_end: BTreeSet::new(),
            failed: BTreeSet::new(),
            taken: None,
        }
    }

    /// The step's effects, `silo.search` among them if it searched.
    pub(crate) fn finish(mut self) -> Effects {
        if self.searches > 0 {
            let (searches, visits) = (self.searches, self.visits.get());
            self.effects.traces.push(Trace::Search { searches, visits });
        }
        self.effects
    }

    // ---- The published value ----

    fn out(&mut self) -> &mut Published {
        self.state.changed = true;
        &mut self.state.published
    }

    /// The asset's entry, to change: copied first where a published value shares it.
    fn entry_mut(&mut self, id: AssetId) -> &mut AssetEntry {
        let assets = &mut self.out().assets;
        let bits = id.to_bits();
        if assets.get(bits).is_none() {
            assets.insert(bits, Arc::default());
        }
        Arc::make_mut(assets.get_mut(bits).expect("the entry was put there"))
    }

    fn move_generation(&mut self) -> u64 {
        let out = self.out();
        out.generation += 1;
        out.generation
    }

    /// Records `answer` for `key`; an answer it replaces is dropped after the lock.
    fn record(&mut self, key: Key, answer: Answer) {
        if let Some(old) = self.entry_mut(key.0).versions.insert(key.1, answer) {
            self.effects.dropped.push(Box::new(old));
        }
    }

    /// Makes `version` the asset's current version, or leaves it without one, keeping the
    /// count of what each resident current version declares.
    fn set_current(&mut self, id: AssetId, version: Option<AssetVersion>) {
        let old = self.state.published.current(id);
        if old == version {
            return;
        }
        // A version replaced by one that declares the same dependencies changes no hold's
        // reach, nor what its set lacks: there is nothing for the holds to follow. One
        // replaced by a version that declares more only adds to the reaches through it.
        // A version's dependencies are its header's, which `CookedHeader::new` keeps sorted
        // and without duplicates, so each list is searched rather than scanned.
        let declared = |at| self.state.published.resident(key(id, at)).map(|(d, _)| d);
        let added = old.zip(version).and_then(|(old, new)| {
            let (before, now) = declared(old).zip(declared(new))?;
            let kept = before.iter().all(|dependency| now.binary_search(dependency).is_ok());
            let more = now.iter().filter(|d| before.binary_search(d).is_err());
            kept.then(|| more.copied().collect::<Vec<_>>())
        });
        match added {
            Some(added) if added.is_empty() => {}
            Some(added) => self.extended.push((id, added)),
            None => self.currents.push(id),
        }
        // The version that stops being current stops passing on its reach, and the one
        // that becomes current starts.
        let keys = [old, version].map(|at| at.map(|at| key(id, at)));
        for &at in keys.iter().flatten() {
            self.state.tally(at, false);
        }
        if let Some(old) = old {
            let (dependencies, _) = self.state.published.resident(key(id, old)).expect("current");
            for dependency in dependencies.iter() {
                let declarers = self.state.declarers.get_mut(dependency).expect("declared");
                declarers.remove(&id);
                if declarers.is_empty() {
                    self.state.declarers.remove(dependency);
                }
            }
        }
        if let Some(new) = version {
            let (dependencies, _) = self.state.published.resident(key(id, new)).expect("resident");
            for &dependency in dependencies.iter() {
                self.state.declarers.entry(dependency).or_default().insert(id);
            }
        }
        let entry = self.entry_mut(id);
        entry.current = version;
        if version.is_some() {
            entry.newest_failure = None;
        }
        for &at in keys.iter().flatten() {
            self.state.tally(at, true);
        }
    }

    /// Makes `version` of `id` current in a step that is not the keeping's own: the
    /// version it replaces no longer reaches its dependencies, and the new one does.
    fn make_current(&mut self, id: AssetId, version: AssetVersion) {
        if let Some(old) = self.state.published.current(id) {
            let old = key(id, old);
            let dependencies = self.state.reaches(old).expect("a current version").to_vec();
            self.lowered.push(Seed::Node(old));
            self.lowered.extend(dependencies.into_iter().map(Seed::Asset));
        }
        self.set_current(id, Some(version));
        self.raised.push(Seed::Node(key(id, version)));
    }

    // ---- Requests ----

    /// Queues the loads that wait for `id` for another look.
    fn touch(&mut self, id: AssetId) {
        if let Some(waiting) = self.state.waiters.get(&id) {
            self.work.extend(waiting.iter().copied());
        }
    }

    fn claim(&mut self, key: Key, priority: LoadPriority) {
        match self.state.claims.entry(key) {
            MapEntry::Vacant(vacant) => {
                vacant.insert(priority);
            }
            MapEntry::Occupied(mut occupied) if *occupied.get() < priority => {
                occupied.insert(priority);
            }
            MapEntry::Occupied(_) => return,
        }
        self.raised.push(Seed::Node(key));
    }

    /// `PublishedAssets::request` (with a claim on the version), and what a hold on a table
    /// asks for each entry (without one): a load of the version unless it is resident or
    /// loading.
    pub(crate) fn exact(
        &mut self,
        id: AssetId,
        version: AssetVersion,
        priority: LoadPriority,
        cause: &'static str,
        claim: bool,
    ) {
        let key = key(id, version);
        if claim {
            self.claim(key, priority);
        }
        if self.state.published.resident(key).is_some() || self.state.loads.contains_key(&key) {
            return;
        }
        match self.state.source(id, version) {
            Some(source) => {
                self.accept(&source, priority, cause, None, claim);
                self.ask_dependencies();
            }
            None => {
                let load = LoadTrace::new(id, Some(version), None, priority, cause);
                let failure =
                    AssetFailure { id, version: Some(version), kind: ErrorKind::NotFound };
                self.forget_failed_for(key);
                self.record(key, Answer::Failed { failure, cause: Cause::Absent });
                self.move_generation();
                let message = "no mounted pack holds the version".into();
                self.effects.traces.push(Trace::Failure {
                    load,
                    failure,
                    dependency: None,
                    message,
                });
            }
        }
    }

    /// `AssetCatalog::request_newest` (with a claim), and every request that is "as by"
    /// it: a hold's, a mount's and a renaming's (with one only for what a request follows).
    pub(crate) fn newest(
        &mut self,
        id: AssetId,
        priority: LoadPriority,
        cause: &'static str,
        claim: bool,
    ) {
        self.newest_once(id, priority, cause, claim);
        self.ask_dependencies();
    }

    fn ask_dependencies(&mut self) {
        while let Some(Ask { id, priority, claim }) = self.asks.pop() {
            self.newest_once(id, priority, "dependency", claim);
        }
    }

    fn newest_once(
        &mut self,
        id: AssetId,
        priority: LoadPriority,
        cause: &'static str,
        claim: bool,
    ) {
        self.asked.insert(id);
        if claim {
            self.state.claim_followed.insert(id);
        }
        let Some(source) = self.state.named(id) else {
            let load = LoadTrace::new(id, None, None, priority, cause);
            let failure = AssetFailure { id, version: None, kind: ErrorKind::NotFound };
            self.entry_mut(id).newest_failure = Some(failure);
            self.failed.insert((id, None));
            self.move_generation();
            let message = "no mounted pack holds the asset".into();
            self.effects.traces.push(Trace::Failure { load, failure, dependency: None, message });
            self.touch(id);
            return;
        };
        let version = source.entry().version;
        let key = key(id, version);
        if claim {
            self.claim(key, priority);
        }
        if let Some((dependencies, _)) = self.state.published.resident(key) {
            if self.state.published.current(id) == Some(version) {
                return;
            }
            // A version made current again may declare one whose current version was
            // unloaded meanwhile: that one is asked for again, the lowest first off the
            // stack.
            let missing: Vec<AssetId> = dependencies
                .iter()
                .rev()
                .copied()
                .filter(|&dependency| self.state.published.current(dependency).is_none())
                .collect();
            self.asks.extend(missing.into_iter().map(|id| Ask { id, priority, claim }));
            self.make_current(id, version);
            let generation = self.move_generation();
            self.effects.traces.push(Trace::Current { id, version, generation });
            self.touch(id);
        } else if !self.state.loads.contains_key(&key) {
            self.accept(&source, priority, cause, None, claim);
        }
    }

    /// Accepts a load of `source`'s entry: charged and queued for the window, or refused
    /// by a budget, the memory budget first. A kind with no loader is never in the window
    /// and is published from the index once its dependencies have ended well. `carried`
    /// is the sequence number of the load this one replaces (rule 2 onto another header),
    /// kept so that a wait that covered that load covers this one; otherwise the next
    /// number is taken.
    fn accept(
        &mut self,
        source: &Source,
        priority: LoadPriority,
        cause: &'static str,
        carried: Option<u64>,
        claim: bool,
    ) {
        let entry = source.entry();
        let (id, version, kind) = (entry.id, entry.version, entry.header.kind());
        let key = key(id, version);
        let trace = LoadTrace::new(id, Some(version), Some(kind), priority, cause);
        self.effects.traces.push(Trace::Open(Arc::clone(&trace)));
        let loaded = self.loaders.contains_key(&kind);
        let size = if loaded { entry.decoded_len } else { 0 };

        let Limits(budgets) = self.state.limits;
        let stats = &mut self.state.published.stats;
        let refusal = if stats.charged_bytes.saturating_add(size) > budgets.memory.resident_bytes {
            stats.refused_resident += 1;
            Some("the memory budget refused the load")
        } else if size > budgets.io.in_flight_bytes {
            stats.refused_in_flight += 1;
            Some("the load is larger than the whole window")
        } else {
            None
        };
        if let Some(message) = refusal {
            if let Some(seq) = carried {
                self.state.in_flight.remove(&seq);
                self.wake_settled();
            }
            let failure =
                AssetFailure { id, version: Some(version), kind: ErrorKind::ResourceExhausted };
            self.forget_failed_for(key);
            self.record(key, Answer::Failed { failure, cause: Cause::Refused });
            if self.state.named_version(id) == Some(version) {
                self.entry_mut(id).newest_failure = Some(failure);
                self.failed.insert((id, Some(key.1)));
            }
            self.move_generation();
            let message = message.into();
            self.effects.traces.push(Trace::Failure {
                load: trace,
                failure,
                dependency: None,
                message,
            });
            self.touch(id);
            return;
        }

        self.charge(size);
        let seq = carried.unwrap_or_else(|| {
            self.state.next_seq += 1;
            self.state.next_seq - 1
        });
        self.state.in_flight.insert(seq);
        // A retried failure stays the answer until the retry ends; only rule 3's index
        // forgets it now.
        self.forget_failed_for(key);
        // Pushed highest first, so that the lowest is asked for first, and whole.
        for &dependency in entry.header.dependencies().iter().rev() {
            self.state.waiters.entry(dependency).or_default().insert(key);
            let current = self.state.published.current(dependency).is_some();
            if !current || claim && !self.state.claim_followed.contains(&dependency) {
                self.asks.push(Ask { id: dependency, priority, claim });
            }
        }
        let (own, pack) = if loaded {
            self.state.waiting.insert((Reverse(priority), seq, key));
            (Own::Waiting, Some(Arc::clone(&source.pack)))
        } else {
            self.work.push(key);
            (Own::Done(Ok(UntypedHandle::from_index(id, version, kind))), None)
        };
        if claim {
            self.claim(key, priority);
        }
        let load = Load {
            id,
            version,
            entry: entry.clone(),
            place: source.place,
            pack,
            own,
            seq,
            run: 0,
            task: None,
            trace,
            behind: None,
            size,
            asked: LoadPriority::default(),
            priority,
        };
        self.state.tally(key, false);
        self.state.loads.insert(key, load);
        self.state.tally(key, true);
        self.raised.push(Seed::Node(key));
    }

    fn charge(&mut self, size: u64) {
        let stats = &mut self.out().stats;
        stats.charged_bytes += size;
        stats.charged_peak = stats.charged_peak.max(stats.charged_bytes);
    }

    fn forget_failed_for(&mut self, key: Key) {
        if let Some(Answer::Failed { cause: Cause::Dependency(dependency), .. }) =
            self.state.published.answer(key)
            && let Some(dependants) = self.state.failed_for.get_mut(dependency)
        {
            dependants.remove(&key);
        }
    }

    /// Starts the waiting loads the window admits, in their order, and none past the
    /// first it does not: each is spawned after the lock.
    fn start(&mut self) {
        if self.state.closed {
            return;
        }
        let window = self.state.limits.0.io.in_flight_bytes;
        while let Some(&(_, _, key)) = self.state.waiting.first() {
            let size = self.state.loads[&key].size;
            if self.state.published.stats.in_flight_bytes.saturating_add(size) > window {
                break;
            }
            self.state.waiting.pop_first();
            let run = self.state.next_run;
            self.state.next_run += 1;
            let load = self.state.loads.get_mut(&key).expect("a waiting load is in flight");
            load.own = Own::Running;
            load.run = run;
            let pack = load.pack.take().expect("a waiting load holds its pack");
            let spawn = Spawn {
                id: load.id,
                version: load.version,
                seq: load.seq,
                run,
                file: pack.file.clone(),
                entry: load.entry.clone(),
                trace: Arc::clone(&load.trace),
            };
            self.state.runs.insert((load.seq, run));
            self.effects.dropped.push(Box::new(pack));
            self.effects.spawns.push(spawn);
            let stats = &mut self.out().stats;
            stats.in_flight_bytes += size;
            stats.in_flight_peak = stats.in_flight_peak.max(stats.in_flight_bytes);
            stats.started += 1;
        }
    }

    /// Run `run` of steps 3 and 4 of the load `key`, accepted as `seq`, ended with
    /// `result`, and its task makes no other step. A stale run's result, a cancelled one's,
    /// or any once the store is closed, is dropped after the lock unrecorded.
    pub(crate) fn run_ended(
        &mut self,
        key: Key,
        seq: u64,
        run: u64,
        result: std::result::Result<UntypedHandle, (Error, Cause)>,
    ) {
        let spawned = self.state.runs.remove(&(seq, run));
        if spawned && !self.state.running(key, run) {
            // `remove_load` counted it when it took the load from under this run.
            self.out().stats.left_running -= 1;
        }
        if !self.state.closed
            && let Some(load) = self.state.loads.get_mut(&key)
            && load.run == run
            && matches!(load.own, Own::Running)
        {
            load.own = Own::Done(result);
            let size = load.size;
            self.out().stats.in_flight_bytes -= size;
            self.work.push(key);
        } else {
            self.effects.dropped.push(Box::new(result));
        }
        self.wake_settled();
    }

    // ---- Mounting and retiring ----

    /// The pack at `place` is mounted: one step that names its versions and asks again
    /// for what the three rules of `README.md`, "Mounting", and the renaming rule of
    /// "Residency" say. Returns the number of loads accepted.
    pub(crate) fn mounted(&mut self, place: usize, pack: &Arc<Pack>) -> u64 {
        let before = self.state.next_seq;
        self.state.places[place].pack = Some(Arc::clone(pack));
        self.state.renames += 1;
        let mut renamed = Vec::new();
        let mut retried = Vec::new();
        for (index, entry) in pack.entries.iter().enumerate() {
            let id = entry.id;
            let previous = self.state.named.get(&id).copied();
            if previous.is_some_and(|(at, _)| at > place) {
                // A pack with a later place names the asset: nothing is renamed.
                continue;
            }
            let earlier = previous.map(|(at, index)| self.state.pack_at(at).entries[index].version);
            self.state.named.insert(id, (place, index));
            let key = key(id, entry.version);
            if earlier != Some(entry.version) {
                renamed.push((id, earlier));
            } else if self.state.followed(id)
                && !self.state.loads.contains_key(&key)
                && matches!(
                    self.state.published.answer(key),
                    Some(Answer::Failed { cause: Cause::Source, .. })
                )
            {
                // Rule 2: this pack is now where the version is read from.
                retried.push(id);
            }
        }
        self.after_renaming(&renamed, retried, "mount");
        self.state.next_seq - before
    }

    /// `Store::retire`: every pack mounted from `path` leaves the mount order.
    pub(crate) fn retire(&mut self, path: &Path) -> Result<()> {
        let retired: Vec<usize> = (0..self.state.places.len())
            .filter(|&place| {
                let at = &self.state.places[place];
                at.pack.is_some() && at.path == path
            })
            .collect();
        if retired.is_empty() {
            return Err(Error::new(ErrorKind::NotFound, "no pack is mounted from the path"));
        }
        self.state.renames += 1;
        let mut renamed = Vec::new();
        for place in retired {
            let pack = self.state.places[place].pack.take().expect("a mounted place");
            for entry in &pack.entries {
                let id = entry.id;
                if self.state.named.get(&id).map(|&(at, _)| at) != Some(place) {
                    continue;
                }
                // The latest remaining pack that holds the asset, if one does.
                let now = self.state.places.iter().enumerate().rev().find_map(|(at, held)| {
                    let index = held.pack.as_ref()?.find(id)?;
                    Some((at, index))
                });
                let later = match now {
                    Some(now) => {
                        self.state.named.insert(id, now);
                        Some(self.state.pack_at(now.0).entries[now.1].version)
                    }
                    None => {
                        self.state.named.remove(&id);
                        None
                    }
                };
                if later != Some(entry.version) {
                    renamed.push((id, Some(entry.version)));
                }
            }
            self.effects.dropped.push(Box::new(pack));
        }
        self.after_renaming(&renamed, Vec::new(), "retire");
        Ok(())
    }

    /// What a mount or a retirement asks for once it has renamed `renamed` (each with the
    /// version it named before): the renaming rule first, then rule 1 for every followed
    /// asset named at another version that is not current, rule 2 for `retried`, and rule
    /// 3, transitively, in the order the dependants are found.
    fn after_renaming(
        &mut self,
        renamed: &[(AssetId, Option<AssetVersion>)],
        retried: Vec<AssetId>,
        cause: &'static str,
    ) {
        for &(id, earlier) in renamed {
            self.renamed(id, earlier);
            self.touch(id);
        }
        let mut frontier = Vec::new();
        let mut seen = BTreeSet::new();
        for &(id, _) in renamed {
            let Some(named) = self.state.named_version(id) else { continue };
            if self.state.followed(id) && self.state.published.current(id) != Some(named) {
                frontier.push(id);
                seen.insert(id);
            }
        }
        for id in retried {
            if seen.insert(id) {
                frontier.push(id);
            }
        }
        let mut next = 0;
        while let Some(&dependency) = frontier.get(next) {
            next += 1;
            let Some(dependants) = self.state.failed_for.get(&dependency) else { continue };
            for &key in dependants {
                let id = key.0;
                let failed_for_it = matches!(
                    self.state.published.answer(key),
                    Some(Answer::Failed { cause: Cause::Dependency(of), .. }) if *of == dependency
                );
                if failed_for_it
                    && !seen.contains(&id)
                    && self.state.followed(id)
                    && self.state.named_version(id).is_some_and(|named| key.1 == named.to_bits())
                    && !self.state.loads.contains_key(&key)
                {
                    frontier.push(id);
                    seen.insert(id);
                }
            }
        }
        for id in frontier {
            let claim = self.state.claim_followed.contains(&id);
            self.newest(id, LoadPriority::default(), cause, claim);
        }
    }

    /// The index names another version of `id`, or none, where it named `earlier`: the
    /// renaming rule for a load of `earlier` that a hold on a set or a dependant wanted,
    /// which is asked for again at its priority, with no claim. The keeping cancels the old
    /// load unless a claim or a hold on a table wants it.
    fn renamed(&mut self, id: AssetId, earlier: Option<AssetVersion>) {
        // The asset reaches the load of the version named now, and no longer the earlier.
        if let Some(load) = self.state.named_load(id) {
            self.raised.push(Seed::Node(load));
        }
        let Some(old) = earlier.map(|earlier| key(id, earlier)) else { return };
        if !self.state.loads.contains_key(&old) {
            return;
        }
        // The renamed load is the own load of no hold on a set from here, whatever keeps it
        // going; the load the renaming accepts or finds in flight in its place is, for each
        // hold it was. A hold on a table names its versions itself: the load stays its own.
        let (tables, sets): (Vec<HoldId>, Vec<HoldId>) = self
            .disown(old)
            .into_iter()
            .partition(|hold| matches!(self.state.holds[hold].on, Held::Table(_)));
        for hold in tables {
            self.own(hold, old);
        }
        self.ask_renamed(id, old);
        if let Some(replacement) = self.state.named_load(id) {
            for hold in sets {
                self.own(hold, replacement);
            }
        }
    }

    /// What the renaming of the load `old` of `id` asks for in its place.
    fn ask_renamed(&mut self, id: AssetId, old: Key) {
        let priority = self.state.loads[&old].priority;
        self.lowered.push(Seed::Node(old));
        let Some(version) = self.state.named_version(id) else {
            // Named by no pack, with no current version: `newest` answers the failure a
            // request would record, whatever wanted the load. One a claim or a hold on a
            // table wants goes on.
            if self.state.published.current(id).is_none() {
                self.newest_once(id, priority, "rename", false);
            }
            return;
        };
        let held = self.state.held.contains_key(&id);
        let declared = self.state.waiters.get(&id).is_some_and(|waiting| !waiting.is_empty())
            || self.state.declarers.contains_key(&id);
        if !held && !declared {
            return;
        }
        self.newest(id, priority, "rename", false);
        let key = key(id, version);
        if self.state.loads.contains_key(&key) {
            self.state.tally(key, false);
            let load = self.state.loads.get_mut(&key).expect("in flight");
            load.asked = load.asked.max(priority);
            self.state.tally(key, true);
            self.raised.push(Seed::Node(key));
        }
    }

    // ---- Ending loads ----

    /// Ends what can end, deciding cycles once nothing else can, and while the step has
    /// added to or taken from what reaches something, finds the keeping again below it;
    /// then asks for what a live hold's set came to lack in the step, the lowest first,
    /// looking again after each ask has ended what it can (`lactose-asset-api`'s
    /// `README.md`, "Residency", *The ask at a step's end*); then starts what the window
    /// admits.
    pub(crate) fn settle(&mut self) {
        loop {
            self.progress();
            if !self.raised.is_empty() || !self.lowered.is_empty() {
                self.raise();
                self.lower();
                continue;
            }
            self.follow_currents();
            let Some((id, priority)) = self.next_end_ask() else { break };
            // An ask accepts a load of the named version, makes a version current or
            // records a failure of the version the index names (or of the asset where it
            // names none), and each of the three takes the asset out of the next look.
            assert!(self.asked_at_end.insert(id), "the step's end asks for {id:?} once");
            self.newest(id, priority, "lacked", false);
        }
        self.own_what_came_to_lack();
        self.own_what_the_table_names();
        #[cfg(feature = "test-hooks")]
        if self.state.check {
            self.check_keeping();
        }
        self.start();
    }

    /// Ends every load that can end, deciding cycles once nothing else can, until
    /// nothing changes.
    fn progress(&mut self) {
        let mut blocked = Vec::new();
        loop {
            while let Some(key) = self.work.pop() {
                match self.evaluate(key) {
                    None => {}
                    Some(None) => blocked.push(key),
                    Some(Some(ending)) => self.end(key, ending),
                }
            }
            let mut progress = false;
            while let Some(root) = blocked.pop() {
                if self.cycles_from(root) {
                    progress = true;
                    break;
                }
            }
            if !progress {
                break;
            }
        }
    }

    /// `None` if `key` is not in flight or its steps 3 and 4 have not ended; `Some(None)`
    /// if it waits for a dependency; otherwise how it ends (step 5).
    #[expect(clippy::option_option, reason = "three answers, each used once")]
    fn evaluate(&self, key: Key) -> Option<Option<Ending>> {
        let load = self.state.loads.get(&key)?;
        if !load.own.done() {
            return None;
        }
        let mut failed = None;
        for &dependency in load.dependencies() {
            match self.dep_state(dependency) {
                DepState::Current => {}
                DepState::Failed(kind) => {
                    failed.get_or_insert((dependency, kind));
                }
                DepState::Waiting(_) => return Some(None),
            }
        }
        Some(Some(match failed {
            Some((dependency, kind)) => Ending::Dependency {
                dependency,
                kind,
                message: format!("its dependency {} failed", Hex(dependency.to_bits())).into(),
            },
            None => Ending::Own,
        }))
    }

    /// Rule 2 for a load in flight: the pack with the latest place that holds the load's
    /// version, if its own steps failed for their source and a mount since its acceptance
    /// made that another pack.
    fn newer_source(&self, key: Key, ending: &Ending) -> Option<Source> {
        let load = &self.state.loads[&key];
        if !matches!(ending, Ending::Own) || !matches!(load.own, Own::Done(Err((_, Cause::Source))))
        {
            return None;
        }
        let source = self.state.source(load.id, load.version)?;
        (source.place != load.place).then_some(source)
    }

    /// Rule 2 onto an entry with the same header: the load waits for the window again, as
    /// the same load, to read from `source`. Its dependencies, and so its waits, stay as
    /// they are. Returns false, with the load refused in place of its own failure, where
    /// the budgets have no room for what it would read: they may have narrowed since it was
    /// accepted, while it waited for a dependency outside the queue `set_budgets` looks
    /// through, and a load larger than the window would wait at the head of the queue for
    /// ever.
    fn read_again(&mut self, key: Key, source: Source) -> bool {
        let Limits(budgets) = self.state.limits;
        // The entry may state another length than the one that failed, under one version.
        let (old, size) = (self.state.loads[&key].size, source.entry().decoded_len);
        let stats = &mut self.out().stats;
        let charged = (stats.charged_bytes - old).saturating_add(size);
        if size > old && charged > budgets.memory.resident_bytes {
            stats.refused_resident += 1;
            self.refuse(key, "the memory budget refused the load");
            return false;
        }
        if size > budgets.io.in_flight_bytes {
            stats.refused_in_flight += 1;
            self.refuse(key, "the load is larger than the whole window");
            return false;
        }
        stats.charged_bytes = charged;
        stats.charged_peak = stats.charged_peak.max(charged);
        let load = self.state.loads.get_mut(&key).expect("a load reading again is in flight");
        load.size = size;
        let own = std::mem::replace(&mut load.own, Own::Waiting);
        load.entry = source.entry().clone();
        load.place = source.place;
        load.pack = Some(source.pack);
        let queued = (Reverse(load.priority), load.seq, key);
        self.effects.tasks.extend(load.task.take());
        self.effects.dropped.push(Box::new(own));
        self.state.waiting.insert(queued);
        true
    }

    /// A budget refuses the accepted load `key`, which is not in the window: its steps 3
    /// and 4 end with that failure.
    fn refuse(&mut self, key: Key, message: &'static str) {
        let error = Error::new(ErrorKind::ResourceExhausted, message);
        let load = self.state.loads.get_mut(&key).expect("a refused load is in flight");
        let own = std::mem::replace(&mut load.own, Own::Done(Err((error, Cause::Refused))));
        self.effects.dropped.push(Box::new(own));
    }

    fn dep_state(&self, dependency: AssetId) -> DepState {
        if self.state.published.current(dependency).is_some() {
            return DepState::Current;
        }
        if let Some(load) = self.state.named_load(dependency) {
            return DepState::Waiting(load);
        }
        // Every dependency was asked for when its dependant was accepted, and every
        // renaming since asked again for those a dependant wanted, so one that has neither
        // a current version nor a load of its named version has a newest failure.
        let failure = self.state.published.entry(dependency).and_then(|entry| entry.newest_failure);
        debug_assert!(failure.is_some(), "a settled dependency without a failure");
        DepState::Failed(failure.map_or(ErrorKind::NotFound, |failure| failure.kind))
    }

    /// The loads in flight `key` waits for. Empty if it waits for none, and so could end.
    fn waits(&self, key: Key) -> Vec<Key> {
        let Some(load) = self.state.loads.get(&key) else { return Vec::new() };
        let mut waits = Vec::new();
        for &dependency in load.dependencies() {
            if let DepState::Waiting(target) = self.dep_state(dependency) {
                waits.push(target);
            }
        }
        waits
    }

    /// Whether the load `key` is in flight and its steps 3 and 4 have not ended: it waits
    /// for the window or runs.
    fn running(&self, key: Key) -> bool {
        self.state.loads.get(&key).is_some_and(|load| !load.own.done())
    }

    /// Step 6 for the waits reachable from `root`: decides every cycle that waits for
    /// nothing outside it, if every load `root` reaches has ended its steps 3 and 4.
    /// Returns whether anything changed.
    fn cycles_from(&mut self, root: Key) -> bool {
        if !self.state.loads.contains_key(&root) {
            return false;
        }
        self.searches += 1;
        match self.find_running(root) {
            Some(running) => {
                if !self.running(running) {
                    // A load that waits for nothing and has not ended yet: end it first.
                    self.work.push(running);
                    return true;
                }
                false
            }
            None => {
                let cycles = self.sink_cycles(root);
                let changed = !cycles.is_empty();
                for cycle in cycles {
                    self.decide(&cycle);
                }
                changed
            }
        }
    }

    /// A load reachable from `root` through waits whose steps 3 and 4 have not ended, or
    /// one that waits for nothing; `None` if there is none. Jumps along `Load::behind`
    /// where the finding still holds, and records it for the path it walked.
    ///
    /// A finding holds while its target has not ended its steps 3 and 4, since no load on
    /// a path to such a load can end (step 5 needs every dependency settled, and step 6
    /// decides only cycles that reach no such load), a load on the path is cancelled only
    /// with every load that waits for it, and only a mount or a retirement renames, so the
    /// path stays a path.
    fn find_running(&mut self, root: Key) -> Option<Key> {
        let mut visited = BTreeSet::from([root]);
        let mut path: Vec<(Key, Vec<Key>)> = Vec::new();
        let mut found = None;
        let mut node = root;
        loop {
            match self.successors(node) {
                Err(running) => {
                    found = Some(running);
                    path.push((node, Vec::new()));
                    break;
                }
                Ok(next) => path.push((node, next)),
            }
            let mut advanced = false;
            while let Some((_, next)) = path.last_mut() {
                match next.pop() {
                    Some(candidate) if visited.insert(candidate) => {
                        node = candidate;
                        advanced = true;
                        break;
                    }
                    Some(_) => {}
                    None => {
                        path.pop();
                    }
                }
            }
            if !advanced {
                break;
            }
        }
        let running = found?;
        // Only a load whose steps 3 and 4 have not ended is worth remembering; one that
        // waits for nothing is about to end.
        if let Some(target) = self.state.loads.get(&running)
            && !target.own.done()
        {
            let behind = Behind { target: running, seq: target.seq, renames: self.state.renames };
            for (node, _) in path {
                if node == running {
                    continue;
                }
                if let Some(load) = self.state.loads.get_mut(&node) {
                    load.behind = Some(behind);
                }
            }
        }
        Some(running)
    }

    /// The loads `node` waits for; `Err` with a load whose steps 3 and 4 have not ended
    /// (`node` itself, the one it is known to be behind, or one it waits for directly), or
    /// with `node` if it waits for nothing.
    fn successors(&self, node: Key) -> std::result::Result<Vec<Key>, Key> {
        self.visits.set(self.visits.get() + 1);
        let load = &self.state.loads[&node];
        if !load.own.done() {
            return Err(node);
        }
        if let Some(behind) = load.behind
            && behind.renames == self.state.renames
            && self
                .state
                .loads
                .get(&behind.target)
                .is_some_and(|target| target.seq == behind.seq && !target.own.done())
        {
            return Err(behind.target);
        }
        let waits = self.waits(node);
        if waits.is_empty() {
            return Err(node);
        }
        match waits.iter().find(|&&target| self.running(target)) {
            Some(&running) => Err(running),
            None => Ok(waits),
        }
    }

    /// The strongly connected sets of waits reachable from `root` that wait for nothing
    /// outside themselves, once every load reachable has ended its steps 3 and 4 (an
    /// iterative Tarjan over the waits). Empty if one has not after all.
    fn sink_cycles(&self, root: Key) -> Vec<Vec<Key>> {
        struct Visit {
            index: usize,
            low: usize,
            on_stack: bool,
        }
        let mut visits: BTreeMap<Key, Visit> = BTreeMap::new();
        let mut stack: Vec<Key> = Vec::new();
        let mut frames: Vec<(Key, Vec<Key>, usize)> = Vec::new();
        let mut components: Vec<Vec<Key>> = Vec::new();

        let open = |key: Key, visits: &mut BTreeMap<Key, Visit>, stack: &mut Vec<Key>| {
            let index = visits.len();
            visits.insert(key, Visit { index, low: index, on_stack: true });
            stack.push(key);
        };
        let waits_of = |key: Key| -> Option<Vec<Key>> {
            self.visits.set(self.visits.get() + 1);
            let load = &self.state.loads[&key];
            if !load.own.done() {
                return None;
            }
            let waits = self.waits(key);
            (!waits.is_empty()).then_some(waits)
        };

        open(root, &mut visits, &mut stack);
        let Some(waits) = waits_of(root) else { return Vec::new() };
        frames.push((root, waits, 0));
        while let Some((node, waits, next)) = frames.last_mut() {
            let node = *node;
            if let Some(&target) = waits.get(*next) {
                *next += 1;
                match visits.get(&target) {
                    None => {
                        open(target, &mut visits, &mut stack);
                        let Some(waits) = waits_of(target) else { return Vec::new() };
                        frames.push((target, waits, 0));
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

        // A component that waits only for its own members is decided now; one that waits
        // for another component is decided once that one has ended.
        let mut component_of = BTreeMap::new();
        for (number, component) in components.iter().enumerate() {
            for &member in component {
                component_of.insert(member, number);
            }
        }
        let mut sinks = Vec::new();
        for (number, component) in components.into_iter().enumerate() {
            let sink = component.iter().all(|&member| {
                self.waits(member).iter().all(|target| component_of[target] == number)
            });
            if sink {
                sinks.push(component);
            }
        }
        sinks
    }

    /// Decides one cycle that waits for nothing outside it: each member fails for its
    /// lowest failed dependency, the other members counting as failed, with that
    /// dependency's kind, a member's decided kind, or `InvalidData` where following lowest
    /// failed dependencies from member to member comes back round.
    fn decide(&mut self, cycle: &[Key]) {
        enum First {
            Outside(AssetId, ErrorKind),
            Member(AssetId, Key),
        }
        let members: BTreeSet<Key> = cycle.iter().copied().collect();
        let mut first = BTreeMap::new();
        for &member in &members {
            let load = &self.state.loads[&member];
            let lowest = load.dependencies().iter().find_map(|&dependency| {
                match self.dep_state(dependency) {
                    DepState::Current => None,
                    DepState::Failed(kind) => Some(First::Outside(dependency, kind)),
                    DepState::Waiting(target) => {
                        debug_assert!(members.contains(&target), "a cycle waits for no other");
                        Some(First::Member(dependency, target))
                    }
                }
            });
            first.insert(member, lowest.expect("a member waits for a member"));
        }

        let mut kinds: BTreeMap<Key, ErrorKind> = BTreeMap::new();
        for &member in &members {
            let mut path = Vec::new();
            let mut on_path = BTreeSet::new();
            let mut node = member;
            let kind = loop {
                if let Some(&kind) = kinds.get(&node) {
                    break kind;
                }
                if !on_path.insert(node) {
                    break ErrorKind::InvalidData;
                }
                path.push(node);
                match first[&node] {
                    First::Outside(_, kind) => break kind,
                    First::Member(_, target) => node = target,
                }
            };
            for node in path {
                kinds.insert(node, kind);
            }
        }

        for &member in &members {
            let (dependency, message): (AssetId, Cow<'static, str>) = match first[&member] {
                First::Outside(dependency, _) => (
                    dependency,
                    format!("its dependency {} failed", Hex(dependency.to_bits())).into(),
                ),
                First::Member(dependency, _) => (
                    dependency,
                    format!("it is in a dependency cycle, through {}", Hex(dependency.to_bits()))
                        .into(),
                ),
            };
            let kind = kinds[&member];
            self.end(member, Ending::Dependency { dependency, kind, message });
        }
    }

    /// Takes the load `key` out of the loads, the queue, the window and the waits.
    fn remove_load(&mut self, key: Key) -> Load {
        self.disown(key);
        self.state.tally(key, false);
        let load = self.state.loads.remove(&key).expect("an ending load is in flight");
        self.state.tally(key, true);
        match load.own {
            Own::Waiting => {
                self.state.waiting.remove(&(Reverse(load.priority), load.seq, key));
            }
            Own::Running => {
                let stats = &mut self.out().stats;
                stats.in_flight_bytes -= load.size;
                // Its run is still to end, with no load to end with it.
                stats.left_running += 1;
                stats.left_running_peak = stats.left_running_peak.max(stats.left_running);
            }
            Own::Done(_) => {}
        }
        for dependency in load.dependencies() {
            if let Some(waiting) = self.state.waiters.get_mut(dependency) {
                waiting.remove(&key);
                if waiting.is_empty() {
                    self.state.waiters.remove(dependency);
                }
            }
        }
        load
    }

    /// Ends the load `key`: publishes it or records its failure, in one step with the move
    /// of the generation, and queues what waited for it. A load that reads again from a
    /// newer source with the same header does not end, unless a budget refuses it there.
    /// One whose newer source has another header (another kind or dependency list: damage
    /// the version's hash caught) ends, and is renewed at once, as rule 2 asks: a load of
    /// the newer entry at the ended load's priority, keeping its place for `Settled`,
    /// accepted before what waited for it looks again.
    fn end(&mut self, key: Key, ending: Ending) {
        let renewed = match self.newer_source(key, &ending) {
            None => None,
            Some(source) if source.entry().header == self.state.loads[&key].entry.header => {
                if self.read_again(key, source) {
                    return;
                }
                None
            }
            Some(source) => Some((source, self.state.loads[&key].priority)),
        };
        // The holds whose own the load was, which its renewal takes over.
        let owners = if renewed.is_some() { self.disown(key) } else { BTreeSet::new() };
        let load = self.remove_load(key);
        let Load { id, version, entry, pack, own, seq, task, trace, size, asked, .. } = load;
        if renewed.is_none() {
            self.state.in_flight.remove(&seq);
        }
        self.effects.tasks.extend(task);
        if let Some(pack) = pack {
            self.effects.dropped.push(Box::new(pack));
        }
        let named = self.state.named_version(id) == Some(version);
        let generation = self.move_generation();

        let (kind, cause, dependency, message) = match (ending, own) {
            (Ending::Dependency { dependency, kind, message }, own) => {
                self.effects.dropped.push(Box::new(own));
                (kind, Cause::Dependency(dependency), Some(dependency), message)
            }
            (Ending::Own, Own::Done(Ok(handle))) => {
                self.out().stats.resident_bytes += size;
                let dependencies: Arc<[AssetId]> = Arc::from(entry.header.dependencies());
                // Resident and not current, it keeps nothing of what it declares; current,
                // it passes its reach on without what a renaming asked for its load.
                let asked_more = self.state.reach.get(&key).is_some_and(|r| asked > r.priority);
                if !named || asked_more {
                    self.lowered.extend(dependencies.iter().copied().map(Seed::Asset));
                }
                if !named {
                    self.lowered.push(Seed::Node(key));
                }
                self.record(key, Answer::Published { handle, dependencies, size });
                self.state.resident.insert(key);
                if named {
                    self.make_current(id, version);
                }
                let current = named;
                let load = trace;
                self.effects.traces.push(Trace::Publish { load, id, version, current, generation });
                self.touch(id);
                self.wake_settled();
                return;
            }
            (Ending::Own, Own::Done(Err((error, cause)))) => {
                let (kind, message) = (error.kind(), error.message().to_owned());
                self.effects.dropped.push(Box::new(error));
                (kind, cause, None, Cow::Owned(message))
            }
            (Ending::Own, Own::Waiting | Own::Running) => {
                unreachable!("a load ends after its steps 3 and 4")
            }
        };
        let stats = &mut self.out().stats;
        stats.charged_bytes -= size;
        self.state.put_reach(key, None);
        self.lowered.extend(entry.header.dependencies().iter().copied().map(Seed::Asset));
        let failure = AssetFailure { id, version: Some(version), kind };
        self.record(key, Answer::Failed { failure, cause });
        if let Some(dependency) = dependency {
            self.state.failed_for.entry(dependency).or_default().insert(key);
        }
        if named {
            self.entry_mut(id).newest_failure = Some(failure);
            self.failed.insert((id, Some(key.1)));
        }
        self.effects.traces.push(Trace::Failure { load: trace, failure, dependency, message });
        if let Some((source, priority)) = renewed {
            self.accept(&source, priority, "renew", Some(seq), false);
            self.ask_dependencies();
            // A renewal the budgets refused has no place to take.
            if self.state.loads.contains_key(&key) {
                for hold in owners {
                    self.own(hold, key);
                }
            }
        }
        self.touch(id);
        self.wake_settled();
    }

    /// Cancels the load `key`: it ends with nothing published or recorded, and gives back
    /// its charge and its place in the window in this step. Its task is dropped after the
    /// lock; a wait counts it until it has ended.
    fn cancel(&mut self, key: Key) {
        let load = self.remove_load(key);
        let Load { id, pack, own, seq, task, trace, size, .. } = load;
        self.state.in_flight.remove(&seq);
        let stats = &mut self.out().stats;
        stats.charged_bytes -= size;
        stats.cancelled += 1;
        self.effects.cancelled.extend(task);
        self.effects.dropped.push(Box::new((pack, own, trace)));
        self.touch(id);
        self.wake_settled();
    }

    /// Hands the wakers of the waits that are done to the effects, without cloning one.
    fn wake_settled(&mut self) {
        let floor = self.state.floor();
        let ready = self.state.settling.extract_if(.., |_, (mark, _)| *mark <= floor);
        self.effects.wakers.extend(ready.map(|(_, (_, waker))| waker));
    }

    // ---- Residency ----

    /// Joins `reach` into what reaches the load or version `key`; whether that changed it.
    fn reach_node(&mut self, key: Key, reach: Reach) -> bool {
        let old = self.state.reach.get(&key).copied();
        let new = Reach::join(old, Some(reach)).expect("joined with one");
        if old == Some(new) {
            return false;
        }
        self.set_reach(key, new);
        true
    }

    /// Joins `reach` into what reaches the asset `id`; whether that changed it.
    fn reach_asset(&mut self, id: AssetId, reach: Reach) -> bool {
        let old = self.state.asset_reach.get(&id).copied();
        let new = Reach::join(old, Some(reach)).expect("joined with one");
        if old == Some(new) {
            return false;
        }
        self.state.asset_reach.insert(id, new);
        true
    }

    /// Records what reaches `key`; a load waits at its new priority.
    fn set_reach(&mut self, key: Key, reach: Reach) {
        self.state.put_reach(key, Some(reach));
        self.reprioritise(key);
    }

    /// Moves a waiting load to the place its reach and `asked` give it.
    fn reprioritise(&mut self, key: Key) {
        let Some(&reach) = self.state.reach.get(&key) else { return };
        let Some(load) = self.state.loads.get_mut(&key) else { return };
        let priority = reach.priority.max(load.asked);
        if load.priority == priority {
            return;
        }
        if matches!(load.own, Own::Waiting) {
            self.state.waiting.remove(&(Reverse(load.priority), load.seq, key));
            self.state.waiting.insert((Reverse(priority), load.seq, key));
        }
        load.priority = priority;
    }

    /// Passes on what the step added: each seed joins what reaches it now and passes that
    /// down its dependencies, and each load, version or asset below passes it on further
    /// only while it raises something. A seed that nothing reaches is left to
    /// [`Step::lower`], which cancels or unloads it unless it is reached from elsewhere.
    fn raise(&mut self) {
        let seeds = std::mem::take(&mut self.raised);
        for &seed in &seeds {
            match seed {
                Seed::Asset(id) => {
                    if let Some(held) = self.state.held_reach(id) {
                        self.reach_asset(id, held);
                    }
                }
                Seed::Node(key) => {
                    if !self.state.is_node(key) {
                        continue;
                    }
                    let mut reach = self.state.named_reach(key);
                    if self.state.attached(key) {
                        reach = Reach::join(reach, self.state.asset_reach.get(&key.0).copied());
                    }
                    if let Some(reach) = reach {
                        self.reach_node(key, reach);
                    }
                    // A renaming may have asked more of it.
                    self.reprioritise(key);
                }
            }
        }
        // A seed passes on what reaches it even when that did not change: what it reaches
        // may be new.
        let mut stack = seeds.clone();
        let mut work = 0_u64;
        while let Some(seed) = stack.pop() {
            work += 1;
            match seed {
                Seed::Asset(id) => {
                    let Some(&reach) = self.state.asset_reach.get(&id) else { continue };
                    for node in self.state.nodes_of(id).into_iter().flatten() {
                        if self.reach_node(node, reach) {
                            stack.push(Seed::Node(node));
                        }
                    }
                }
                Seed::Node(key) => {
                    let Some(&reach) = self.state.reach.get(&key) else { continue };
                    let Some(dependencies) = self.state.reaches(key) else { continue };
                    let dependencies = dependencies.to_vec();
                    let passed = self.state.passed(key, reach);
                    for dependency in dependencies {
                        if self.reach_asset(dependency, passed) {
                            stack.push(Seed::Asset(dependency));
                        }
                    }
                }
            }
        }
        self.state.count(work);
        let unreached = seeds.into_iter().filter(|seed| match *seed {
            Seed::Node(key) => self.state.is_node(key) && !self.state.reach.contains_key(&key),
            Seed::Asset(_) => false,
        });
        let unreached: Vec<Seed> = unreached.collect();
        self.lowered.extend(unreached);
    }

    /// Finds again what reaches everything below what the step may have taken a reach
    /// from: the region below the seeds is walked once; what reaches it from outside is
    /// what its assets' dependants pass on, counted, less what the region's own loads and
    /// versions pass, with its loads' and versions' claims and the holds that name its
    /// assets, and is passed down inside it. Each load nothing reaches now is cancelled and
    /// each version nothing reaches is unloaded, and the generation moves once if anything
    /// was. The work follows the region alone, however many dependants an asset in it has.
    fn lower(&mut self) {
        let mut stack = std::mem::take(&mut self.lowered);
        if stack.is_empty() {
            return;
        }
        let mut work = 0_u64;
        let (mut assets, mut nodes) = (BTreeSet::new(), BTreeSet::new());
        while let Some(seed) = stack.pop() {
            work += 1;
            match seed {
                Seed::Asset(id) => {
                    if assets.insert(id) {
                        stack.extend(self.state.nodes_of(id).into_iter().flatten().map(Seed::Node));
                    }
                }
                Seed::Node(key) => {
                    if self.state.is_node(key) && nodes.insert(key) {
                        let dependencies = self.state.reaches(key).unwrap_or_default();
                        stack.extend(dependencies.iter().copied().map(Seed::Asset));
                    }
                }
            }
        }

        let state = &*self.state;
        // What the region passes on, to take away from what is counted; every asset it
        // passes to is in the region.
        let mut taken: BTreeMap<AssetId, Incoming> = BTreeMap::new();
        for &key in &nodes {
            let Some((passed, dependencies)) = state.contribution(key) else { continue };
            for &dependency in dependencies {
                work += 1;
                taken.entry(dependency).or_default().add(passed);
            }
        }
        let mut found_assets: BTreeMap<AssetId, Reach> = BTreeMap::new();
        let mut found: BTreeMap<Key, Reach> = BTreeMap::new();
        for &id in &assets {
            let outside =
                state.incoming.get(&id).and_then(|counted| counted.join_less(taken.get(&id)));
            if let Some(reach) = Reach::join(state.held_reach(id), outside) {
                found_assets.insert(id, reach);
            }
        }
        for &key in &nodes {
            let mut reach = state.named_reach(key);
            if !assets.contains(&key.0) && state.attached(key) {
                reach = Reach::join(reach, state.asset_reach.get(&key.0).copied());
            }
            if let Some(reach) = reach {
                found.insert(key, reach);
            }
        }
        fn join<T: Ord + Copy>(found: &mut BTreeMap<T, Reach>, at: T, reach: Reach) -> bool {
            let old = found.get(&at).copied();
            let new = Reach::join(old, Some(reach)).expect("joined with one");
            found.insert(at, new);
            old != Some(new)
        }
        let mut stack: Vec<Seed> = found_assets.keys().copied().map(Seed::Asset).collect();
        stack.extend(found.keys().copied().map(Seed::Node));
        while let Some(seed) = stack.pop() {
            work += 1;
            match seed {
                Seed::Asset(id) => {
                    let reach = found_assets[&id];
                    for node in state.nodes_of(id).into_iter().flatten() {
                        if join(&mut found, node, reach) {
                            stack.push(Seed::Node(node));
                        }
                    }
                }
                Seed::Node(key) => {
                    let passed = state.passed(key, found[&key]);
                    for &dependency in state.reaches(key).unwrap_or_default() {
                        if join(&mut found_assets, dependency, passed) {
                            stack.push(Seed::Asset(dependency));
                        }
                    }
                }
            }
        }

        self.state.count(work);
        for id in assets {
            match found_assets.get(&id) {
                Some(&reach) => self.state.asset_reach.insert(id, reach),
                None => self.state.asset_reach.remove(&id),
            };
        }
        let (mut unwanted, mut unkept) = (Vec::new(), Vec::new());
        for key in nodes {
            match found.get(&key) {
                Some(&reach) => self.set_reach(key, reach),
                None => {
                    self.state.put_reach(key, None);
                    if self.state.loads.contains_key(&key) {
                        unwanted.push(key);
                    } else {
                        unkept.push(key);
                    }
                }
            }
        }
        for key in unwanted {
            self.cancel(key);
        }
        for &key in &unkept {
            self.unload_resident(key);
        }
        if !unkept.is_empty() {
            self.move_generation();
        }
    }

    // ---- What the holds' sets lack ----

    /// Follows into each live hold's reach the changes the step made to current versions.
    /// A hold whose set lacked an asset that is now current reaches what the version
    /// declares as well, and loses nothing, and so does one that reached a version replaced
    /// by one that declares more; one that reached an asset's earlier version otherwise is
    /// walked again whole. So the work follows the holds whose reach a change touched, and
    /// what it added, unless it may have taken away.
    fn follow_currents(&mut self) {
        if self.currents.is_empty() && self.extended.is_empty() {
            return;
        }
        let extended = std::mem::take(&mut self.extended);
        let changed: BTreeSet<AssetId> = self.currents.drain(..).collect();
        let mut whole = BTreeSet::new();
        let mut gained = Vec::new();
        for id in changed {
            let Some(holds) = self.state.reached_by.get(&id) else { continue };
            for &hold in holds {
                if !self.state.holds[&hold].lacked.contains(&id) {
                    whole.insert(hold);
                } else if self.state.published.current(id).is_some() {
                    gained.push((hold, id));
                }
            }
        }
        for (hold, id) in gained {
            if !whole.contains(&hold) {
                self.gain(hold, id);
            }
        }
        for &hold in &whole {
            self.walk_hold(hold);
        }
        // A walk whole, and the reach of a hold that a gain reached the version through,
        // already hold what a version adds: the extension finds nothing new there.
        for (id, added) in extended {
            let Some(holds) = self.state.reached_by.get(&id) else { continue };
            let holds: Vec<HoldId> = holds.difference(&whole).copied().collect();
            for hold in holds {
                self.extend(hold, &added);
            }
        }
    }

    /// `id`, which the set of `hold` lacked, is current: the set reaches what its version
    /// declares, and lacks what of that has no current version.
    fn gain(&mut self, hold: HoldId, id: AssetId) {
        let held = self.state.holds.get_mut(&hold).expect("a hold the step follows is live");
        if !held.lacked.remove(&id) {
            return;
        }
        self.lacks.entry((hold, id)).or_insert(true);
        self.reach_on(hold, vec![id]);
    }

    /// The current version of an asset the set of `hold` reaches now declares `added` as
    /// well: the set reaches what of that it did not, and what those reach.
    fn extend(&mut self, hold: HoldId, added: &[AssetId]) {
        let State { holds, reached_by, .. } = &mut *self.state;
        let held = holds.get_mut(&hold).expect("a hold the step follows is live");
        let mut walk = Vec::new();
        for &dependency in added {
            if held.reached.insert(dependency) {
                reached_by.entry(dependency).or_default().insert(hold);
                walk.push(dependency);
            }
        }
        self.reach_on(hold, walk);
    }

    /// Walks on from `walk`, assets the set of `hold` reaches and whose own reach it has not
    /// followed: through each current version to what it declares, and where an asset has
    /// none, into what the set lacks.
    fn reach_on(&mut self, hold: HoldId, mut walk: Vec<AssetId>) {
        let State { holds, reached_by, published, .. } = &mut *self.state;
        let held = holds.get_mut(&hold).expect("a hold the step follows is live");
        while let Some(at) = walk.pop() {
            let Some(dependencies) = current_dependencies(published, at) else {
                if held.lacked.insert(at) {
                    self.lacked_low = Some(self.lacked_low.map_or(at, |low| low.min(at)));
                }
                self.lacks.entry((hold, at)).or_insert(false);
                continue;
            };
            for &dependency in dependencies {
                if held.reached.insert(dependency) {
                    reached_by.entry(dependency).or_default().insert(hold);
                    walk.push(dependency);
                }
            }
        }
    }

    /// Walks the reach of the set of `hold` again whole.
    fn walk_hold(&mut self, hold: HoldId) {
        let Held::Set(set) = &self.state.holds[&hold].on else {
            unreachable!("only a hold on a set reaches an asset")
        };
        let (reached, lacked) = self.state.reach_of(set);
        let State { holds, reached_by, .. } = &mut *self.state;
        let held = holds.get_mut(&hold).expect("a hold the step follows is live");
        for id in held.reached.difference(&reached) {
            forget_reach(reached_by, *id, hold);
        }
        for &id in reached.difference(&held.reached) {
            reached_by.entry(id).or_default().insert(hold);
        }
        for &id in held.lacked.symmetric_difference(&lacked) {
            self.lacks.entry((hold, id)).or_insert(held.lacked.contains(&id));
        }
        if let Some(&low) = lacked.difference(&held.lacked).next() {
            self.lacked_low = Some(self.lacked_low.map_or(low, |at| at.min(low)));
        }
        held.reached = reached;
        held.lacked = lacked;
    }

    /// What a live hold's set came to lack in the step: what it lacks now and did not at
    /// the step's start. A hold the step took lacked nothing at its start, its walk being
    /// recorded against an empty reach.
    fn came_to_lack(&self) -> impl Iterator<Item = (HoldId, AssetId)> + '_ {
        let changed = self.lacks.iter().filter(|&(&(hold, id), &before)| {
            !before && self.state.holds.get(&hold).is_some_and(|held| held.lacked.contains(&id))
        });
        changed.map(|(&at, _)| at)
    }

    /// The next ask at the step's end: of the assets a live hold's set came to lack in the
    /// step that have neither the load of the version the index names in flight nor a
    /// failure the step recorded where `newest` answers it, the lowest, at the highest
    /// priority among the live holds whose sets lack it.
    fn next_end_ask(&self) -> Option<(AssetId, LoadPriority)> {
        let candidates: BTreeSet<AssetId> = self.came_to_lack().map(|(_, id)| id).collect();
        let id = candidates.into_iter().find(|&id| {
            let named = self.state.named_version(id).map(AssetVersion::to_bits);
            self.state.named_load(id).is_none() && !self.failed.contains(&(id, named))
        })?;
        Some((id, self.state.lacking(id).expect("a set lacks it")))
    }

    /// At the step's end, the load in flight for each asset a live hold's set came to lack
    /// in the step is the hold's own, whoever's step it is.
    fn own_what_came_to_lack(&mut self) {
        let came: Vec<(HoldId, AssetId)> = self.came_to_lack().collect();
        for (hold, id) in came {
            if let Some(load) = self.state.named_load(id) {
                self.own(hold, load);
            }
        }
    }

    /// At the end of the step that takes a hold on a table, the loads in flight of the
    /// versions the table names are the hold's own, whether the step accepted or found them.
    fn own_what_the_table_names(&mut self) {
        let Some((hold, table)) = self.taken.take() else { return };
        for (id, version) in table.iter() {
            let key = key(id, version);
            if self.state.loads.contains_key(&key) {
                self.own(hold, key);
            }
        }
    }

    /// Makes the load `load` an own load of `hold`, in the published hold as well.
    fn own(&mut self, hold: HoldId, load: Key) {
        let held = self.state.holds.get_mut(&hold).expect("an owner is live");
        if held.own.insert(load) {
            self.state.owners.entry(load).or_default().insert(hold);
            let published = self.published_hold(hold);
            let replaced = published.own.insert(load.0.to_bits(), load.1);
            assert!(replaced.is_none(), "a hold owns at most one load of an asset");
            published.owns += 1;
        }
    }

    /// The load `load` is no hold's own: it ends, or the index renames it, and then the
    /// caller gives it back to the holds on tables. Returns the holds whose it was.
    fn disown(&mut self, load: Key) -> BTreeSet<HoldId> {
        let owners = self.state.owners.remove(&load).unwrap_or_default();
        for &hold in &owners {
            let held = self.state.holds.get_mut(&hold).expect("an owner is live");
            held.own.remove(&load);
            let published = self.published_hold(hold);
            published.own.remove(load.0.to_bits()).expect("an own load is published");
            published.owns -= 1;
        }
        owners
    }

    /// The live hold's published value, to change: copied first where a published value
    /// shares it, which copies two pointers and a count.
    fn published_hold(&mut self, hold: HoldId) -> &mut LiveHold {
        let held = self.out().holds.get_mut(hold.to_bits()).expect("a live hold is published");
        Arc::make_mut(held)
    }

    /// The check the feature `test-hooks` builds: a sweep from the claims and holds alone,
    /// which must find what the incremental keeping found.
    #[cfg(feature = "test-hooks")]
    fn check_keeping(&self) {
        let state = &*self.state;
        let mut reached = Reached::default();
        for &member in state.held.keys() {
            reached.reach_asset(state, member);
        }
        reached.walk(state);
        let hold_assets = std::mem::take(&mut reached.assets);
        let hold_nodes: BTreeSet<Key> = reached.kept.union(&reached.wanted).copied().collect();
        // A hold on a table reaches the versions it names as a claim does.
        for &key in state.claims.keys().chain(state.held_versions.keys()) {
            reached.reach(state, key);
        }
        reached.walk(state);
        let Reached { kept, wanted, assets: claim_assets, .. } = reached;

        // Priorities: a reached load's own, from its claim and a renaming, and a kept
        // version's claim; the holds' on what their members reach and on the versions their
        // tables name; then the dependants', highest first so that each is final once.
        let mut best: BTreeMap<Key, LoadPriority> = BTreeMap::new();
        for &key in wanted.iter().chain(&kept) {
            let mut priority = state.claims.get(&key).copied().unwrap_or_default();
            if let Some(load) = state.loads.get(&key) {
                priority = priority.max(load.asked);
            }
            best.insert(key, priority);
        }
        for (&member, holds) in &state.held {
            let &(held, _) = holds.last().expect("a held asset has a hold");
            for node in state.nodes_of(member).into_iter().flatten() {
                let priority = best.get_mut(&node).expect("a held asset's version is reached");
                *priority = (*priority).max(held);
            }
        }
        for (key, holds) in &state.held_versions {
            // A version a live hold names may have failed, and is then no node.
            let Some(priority) = best.get_mut(key) else { continue };
            *priority = holds.iter().map(|&(held, _)| held).fold(*priority, LoadPriority::max);
        }
        let mut buckets: Vec<Vec<Key>> = vec![Vec::new(); 256];
        for (&key, priority) in &best {
            buckets[usize::from(priority.0)].push(key);
        }
        let mut done = BTreeSet::new();
        for level in (0..=u8::MAX).rev() {
            while let Some(key) = buckets[usize::from(level)].pop() {
                if best[&key].0 != level || !done.insert(key) {
                    continue;
                }
                for &dependency in state.reaches(key).unwrap_or_default() {
                    for node in state.nodes_of(dependency).into_iter().flatten() {
                        let priority = best.get_mut(&node).expect("a dependency is reached");
                        if priority.0 < level {
                            *priority = LoadPriority(level);
                            buckets[usize::from(level)].push(node);
                        }
                    }
                }
            }
        }

        let loads: BTreeSet<Key> = state.loads.keys().copied().collect();
        assert_eq!(wanted, loads, "the loads in flight are those the claims and holds want");
        assert_eq!(kept, state.resident, "the resident versions are those they keep");
        let running = state.loads.values().filter(|load| matches!(load.own, Own::Running));
        let runs: BTreeSet<(u64, u64)> = running.clone().map(|load| (load.seq, load.run)).collect();
        let left = state.runs.difference(&runs).count() as u64;
        let stats = &state.published.stats;
        assert_eq!(stats.left_running, left, "the tasks that run for no load");
        let bytes: u64 = running.map(|load| load.size).sum();
        assert_eq!(stats.in_flight_bytes, bytes, "the window holds the loads that run");
        let found: BTreeMap<Key, (LoadPriority, bool)> = state
            .reach
            .iter()
            .map(|(&key, &reach)| (key, (state.passed(key, reach).priority, reach.held)))
            .collect();
        let swept: BTreeMap<Key, (LoadPriority, bool)> = best
            .iter()
            .map(|(&key, &priority)| (key, (priority, hold_nodes.contains(&key))))
            .collect();
        assert_eq!(found, swept, "what reaches each load and version, and whether a hold does");
        for (&key, load) in &state.loads {
            assert_eq!(load.priority, best[&key], "the priority {key:?} waits at");
            if matches!(load.own, Own::Waiting) {
                assert!(state.waiting.contains(&(Reverse(load.priority), load.seq, key)));
            }
            let loaded = self.loaders.contains_key(&load.entry.header.kind());
            assert_eq!(load.size, if loaded { load.entry.decoded_len } else { 0 }, "{key:?}");
            if matches!(load.own, Own::Waiting) {
                let window = state.limits.0.io.in_flight_bytes;
                assert!(load.size <= window, "{key:?} waits for a window it can never enter");
            }
            let place = |found: Option<Source>| found.map(|found| (found.place, found.index));
            let (id, version) = (load.id, load.version);
            let (found, searched) = (state.source(id, version), state.search(id, version));
            assert_eq!(place(found), place(searched), "where {key:?} is read from");
        }
        let mut assets: BTreeMap<AssetId, (LoadPriority, bool)> = BTreeMap::new();
        for &id in hold_assets.iter().chain(&claim_assets) {
            let mut priority = state.held_reach(id).map(|held| held.priority).unwrap_or_default();
            for dependant in state.dependants(id) {
                if let Some(&dependant) = best.get(&dependant) {
                    priority = priority.max(dependant);
                }
            }
            assets.insert(id, (priority, hold_assets.contains(&id)));
        }
        let found: BTreeMap<AssetId, (LoadPriority, bool)> = state
            .asset_reach
            .iter()
            .map(|(&id, reach)| (id, (reach.priority, reach.held)))
            .collect();
        assert_eq!(found, assets, "what reaches each asset, and whether a hold does");

        let mut counted: BTreeMap<AssetId, Incoming> = BTreeMap::new();
        for &key in state.reach.keys() {
            if let Some((passed, dependencies)) = state.contribution(key) {
                for &dependency in dependencies {
                    counted.entry(dependency).or_default().add(passed);
                }
            }
        }
        assert_eq!(state.incoming, counted, "what each asset's dependants pass on, counted");

        // What each hold's set reaches and lacks, walked whole, and its own loads; and the
        // versions each hold's table names, which are resident, in flight or failed.
        let mut held: BTreeMap<AssetId, BTreeSet<(LoadPriority, HoldId)>> = BTreeMap::new();
        let mut held_versions: BTreeMap<Key, BTreeSet<(LoadPriority, HoldId)>> = BTreeMap::new();
        let mut reached_by: BTreeMap<AssetId, BTreeSet<HoldId>> = BTreeMap::new();
        let mut owners: BTreeMap<Key, BTreeSet<HoldId>> = BTreeMap::new();
        for (&hold, live) in &state.holds {
            let published = state.published.holds.get(hold.to_bits()).expect("published");
            let (reached, lacked) = match (&live.on, &published.on) {
                (Held::Set(set), Held::Set(shown)) => {
                    assert!(Arc::ptr_eq(shown, set));
                    for id in set.iter() {
                        held.entry(id).or_default().insert((live.priority, hold));
                    }
                    state.reach_of(set)
                }
                (Held::Table(table), Held::Table(shown)) => {
                    assert!(Arc::ptr_eq(shown, table));
                    for (id, version) in table.iter() {
                        let key = key(id, version);
                        held_versions.entry(key).or_default().insert((live.priority, hold));
                        let known = state.is_node(key) || state.published.answer(key).is_some();
                        assert!(known, "{hold:?} waits for {key:?}, which nothing loads");
                    }
                    let own =
                        |&(id, at): &Key| table.get(id).map(AssetVersion::to_bits) == Some(at);
                    assert!(live.own.iter().all(own), "{hold:?} owns what its table names");
                    (BTreeSet::new(), BTreeSet::new())
                }
                _ => panic!("{hold:?} is published as a hold of the other kind"),
            };
            assert_eq!(live.reached, reached, "what the set of {hold:?} reaches");
            assert_eq!(live.lacked, lacked, "what the set of {hold:?} lacks");
            for &id in &reached {
                reached_by.entry(id).or_default().insert(hold);
            }
            for &load in &live.own {
                assert!(state.loads.contains_key(&load), "an own load is in flight");
                owners.entry(load).or_default().insert(hold);
            }
            let own = |&(id, at): &Key| published.own.get(id.to_bits()) == Some(&at);
            let message = format!("the own loads of {hold:?}, published");
            assert!(live.own.iter().all(own) && published.owns == live.own.len(), "{message}");
        }
        assert_eq!(state.held, held, "the holds whose sets name each asset");
        assert_eq!(state.held_versions, held_versions, "the holds whose tables name each version");
        assert_eq!(state.reached_by, reached_by, "the holds that reach each asset");
        assert_eq!(state.owners, owners, "the holds whose own each load is");
    }

    /// Takes a resident version out of the answers; its content is dropped after the lock
    /// unless a handle outside the store holds it.
    fn unload_resident(&mut self, key: Key) {
        if self.state.is_current(key) {
            self.set_current(key.0, None);
        }
        let answer = self.entry_mut(key.0).versions.remove(&key.1);
        let Some(Answer::Published { size, .. }) = answer else {
            unreachable!("an unloaded version is resident")
        };
        self.effects.dropped.push(Box::new(answer));
        self.state.resident.remove(&key);
        let stats = &mut self.out().stats;
        stats.resident_bytes -= size;
        stats.charged_bytes -= size;
        stats.unloaded += 1;
    }

    /// A live hold on `on`, named and published, with nothing registered or asked for yet.
    fn take(&mut self, on: Held, priority: LoadPriority) -> HoldId {
        self.state.last_hold += 1;
        let hold = HoldId::from_bits(self.state.last_hold).expect("a count from one");
        let taken = Hold {
            on: on.clone(),
            priority,
            own: BTreeSet::new(),
            reached: BTreeSet::new(),
            lacked: BTreeSet::new(),
        };
        self.state.holds.insert(hold, taken);
        let out = self.out();
        let published = LiveHold { on, own: SharedMap::default(), owns: 0 };
        out.holds.insert(hold.to_bits(), Arc::new(published));
        out.stats.holds += 1;
        hold
    }

    /// `AssetResidency::hold`: the members, then each dependency the set lacks, the
    /// lowest first and each ask whole, until it lacks none the step has not asked for.
    pub(crate) fn hold(&mut self, set: &AssetSet, priority: LoadPriority) -> HoldId {
        let set = Arc::new(set.clone());
        let hold = self.take(Held::Set(Arc::clone(&set)), priority);
        for member in set.iter() {
            self.state.held.entry(member).or_default().insert((priority, hold));
            self.raised.push(Seed::Asset(member));
        }
        for member in set.iter() {
            self.newest(member, priority, "hold", false);
        }
        // A member the step found current, or made current, may be current without a
        // dependency. The hold's reach is walked once, and each ask's changes are followed
        // into it, so that an ask costs what it changes and not the whole reach.
        self.follow_currents();
        self.walk_hold(hold);
        // Each look resumes after the asset the last one asked for, since what lies before
        // it was asked for, unless the set came to lack something lower since.
        self.lacked_low = None;
        let mut from = Bound::Unbounded;
        loop {
            let lacked = &self.state.holds[&hold].lacked;
            let mut unasked = lacked.range((from, Bound::Unbounded));
            let Some(&lowest) = unasked.find(|id| !self.asked.contains(id)) else {
                break;
            };
            self.newest(lowest, priority, "hold", false);
            self.follow_currents();
            from = match self.lacked_low.take() {
                Some(low) if low <= lowest => Bound::Included(low),
                _ => Bound::Excluded(lowest),
            };
        }
        hold
    }

    /// `AssetResidency::hold_table`: each entry asked for as `request` asks, without a claim.
    /// The hold is registered first, for every entry, so that what an entry's asks change
    /// in the step finds the others' versions kept.
    pub(crate) fn hold_table(
        &mut self,
        table: Arc<VersionTable>,
        priority: LoadPriority,
    ) -> HoldId {
        let hold = self.take(Held::Table(Arc::clone(&table)), priority);
        for (id, version) in table.iter() {
            let key = key(id, version);
            self.state.held_versions.entry(key).or_default().insert((priority, hold));
            self.raised.push(Seed::Node(key));
        }
        for (id, version) in table.iter() {
            self.exact(id, version, priority, "hold", false);
        }
        self.taken = Some((hold, table));
        hold
    }

    /// `AssetResidency::release`.
    pub(crate) fn release(&mut self, hold: HoldId) -> Result<()> {
        let Some(Hold { on, priority, own, reached, .. }) = self.state.holds.remove(&hold) else {
            return Err(Error::new(
                ErrorKind::NotFound,
                "no live hold of this store has that name",
            ));
        };
        for id in reached {
            forget_reach(&mut self.state.reached_by, id, hold);
        }
        for load in own {
            let owners = self.state.owners.get_mut(&load).expect("an own load has its owners");
            owners.remove(&hold);
            if owners.is_empty() {
                self.state.owners.remove(&load);
            }
        }
        match &on {
            Held::Set(set) => {
                for member in set.iter() {
                    forget_hold(&mut self.state.held, member, (priority, hold));
                    self.lowered.push(Seed::Asset(member));
                }
            }
            Held::Table(table) => {
                for (id, version) in table.iter() {
                    let key = key(id, version);
                    forget_hold(&mut self.state.held_versions, key, (priority, hold));
                    self.lowered.push(Seed::Node(key));
                }
            }
        }
        let out = self.out();
        let published = out.holds.remove(hold.to_bits());
        out.stats.holds -= 1;
        self.effects.dropped.push(Box::new((on, published)));
        Ok(())
    }

    /// `AssetResidency::unload`: the claim on the version withdrawn.
    pub(crate) fn unload(&mut self, key: Key) {
        if self.state.claims.remove(&key).is_some() {
            self.lowered.push(Seed::Node(key));
        }
    }

    /// `AssetResidency::set_budgets`: the new limits, and the refusal of every waiting load
    /// larger than the whole new window.
    pub(crate) fn set_budgets(&mut self, budgets: Budgets) {
        self.state.limits = Limits(budgets);
        let too_large: Vec<Key> = self
            .state
            .waiting
            .iter()
            .map(|&(_, _, key)| key)
            .filter(|key| self.state.loads[key].size > budgets.io.in_flight_bytes)
            .collect();
        for key in too_large {
            self.out().stats.refused_in_flight += 1;
            let load = &self.state.loads[&key];
            self.state.waiting.remove(&(Reverse(load.priority), load.seq, key));
            self.refuse(key, "the load is larger than the whole window");
            self.end(key, Ending::Own);
        }
    }
}
