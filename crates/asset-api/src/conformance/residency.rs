//! The residency part of the suite: holds, unloading, cancelling, the two budgets, the
//! publication of a kind with no loader, and a version withdrawn from the store's source
//! (D173).
//!
//! The checks are written against the contract: the
//! [`ReferenceStore`](super::ReferenceStore) passes them, and `tests/conformance.rs` runs
//! them against stores that break one rule each, to show each check notices its rule.
//!
//! Loads end when they please in a store that loads on workers, so a check that needs a
//! load to stay in flight closes the suite's [`Gate`]: the loaders the suite hands the
//! store wait inside their calls while the gate is closed. With the window set to one
//! load's size, the load that entered first then holds every later one back, in any
//! store, until the check opens the gate; a store that starts nothing before
//! [`Harness::settle`] passes through an open gate and gives the same answers. Every wait
//! of the suite is bounded by [`LIMIT`]: a store that waits for a loader held at the gate
//! fails the check that closed it, and a load that never comes fails the check that
//! waits for it.

mod table;

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use lactose_core::{ErrorKind, Result};

use super::{
    A, B, C, D, Harness, MISSING, PRIORITY, Text, TextLoader, failed, failure_of, newest_text,
    offer, ready_text, text, text_at, text_with,
};
use crate::budget::{Budgets, IoBudget, LoadPriority, MemoryBudget};
use crate::handle::PinnedTable;
use crate::id::{Asset, AssetId, AssetKind, AssetRef, SimulationAsset};
use crate::pipeline::{CookedAsset, CookedHeader, ErasedLoader, Loader};
use crate::residency::{AssetResidency, HoldId, ResidencyStats};
use crate::store::Readiness;
use crate::version::{AssetSet, AssetVersion, VersionTable};

/// The longest the suite waits for anything: a loader's call held at the gate, a load to
/// enter its loader's call, a cancelled load's result to be dropped. Long enough for a
/// loaded machine; a correct store never takes it.
const LIMIT: Duration = Duration::from_secs(30);

/// What the residency checks need around a store under test, beyond [`Harness`].
///
/// Under these checks [`Harness::settle`] also waits until the task of every load accepted
/// before the call, a cancelled one's included, has ended: a cancelled load's task may
/// still be in its loader's call when the load ends at its cancellation. Except as
/// "Settling" in `crates/asset/README.md` says, it waits for no task of a load accepted
/// later, so it returns while a driver goes on accepting loads. A check that settles after
/// a cancellation then sees every step a late result of the cancelled load could make, so
/// a store that moves the generation for that result is caught every time and not when
/// the task happens to be quick.
pub trait ResidencyHarness: Harness {
    /// The store under test: the store [`Harness::catalog`] gives, as its residency view.
    fn residency(&self) -> &dyn AssetResidency;

    /// Takes `version` of `id` out of the store's source, as the retirement of the pack
    /// that brought it would. The index then names for `id` the version provided last
    /// among those still in the source, or none. By itself this changes no answer and
    /// unloads nothing; a store that reloads by itself may, for an asset somebody has
    /// asked the newest version of, start loading the version the index names now. The
    /// suite withdraws only what it provided. A load a standing claim wants that is in
    /// flight when its version is withdrawn reads on from a retired source in one store
    /// and finds nothing to read in another, which no check may tell apart: a check that
    /// withdraws one looks at nothing its end decides. Otherwise a check renames a load,
    /// claimed or not, by offering a newer version of its asset, which leaves the old one
    /// in the source to be read, and a load only a hold wants by withdrawing its version.
    fn withdraw(&self, id: AssetId, version: AssetVersion);

    /// Whether the store runs its loads on workers of its own, so that a load can be in
    /// its loader's call while the check's thread makes a step: `true` for a store that
    /// starts a load in the step that admits it to the window, `false` for one that runs
    /// loads only inside [`Harness::settle`], as [`ReferenceStore`](super::ReferenceStore)
    /// does. A check that needs a loader's call under way at a step waits for one only
    /// when this is `true`.
    fn loads_on_workers(&self) -> bool;
}

/// Runs the residency checks. `make` builds a fresh, empty harness whose store loads with
/// the given loaders and starts with [`Budgets::UNBOUNDED`]; it is called once per check.
///
/// # Panics
///
/// Panics on the first violated requirement.
pub fn run_residency<H: ResidencyHarness>(make: impl Fn(Vec<ErasedLoader>) -> H) {
    let checks: [fn(&H, &Gate); 41] = [
        a_hold_publishes_its_set,
        a_release_unloads_what_only_it_kept,
        unloaded_content_is_dropped_with_its_last_handle,
        a_standing_request_outlives_a_hold,
        two_holds_share_one_version,
        a_dependant_keeps_its_dependencies,
        a_wanted_load_keeps_its_dependencies,
        versions_that_keep_only_each_other_are_unloaded,
        a_hold_follows_the_current_version,
        a_load_the_index_renames_is_replaced,
        a_claimed_load_the_index_renames_goes_on_and_is_asked_again,
        a_release_keeps_recorded_failures,
        a_released_hold_cancels_what_only_it_wanted,
        a_release_cancels_what_only_its_dependants_wanted,
        a_cancelled_load_that_had_started_publishes_nothing,
        an_unload_cancels_a_standing_load,
        the_window_starts_the_highest_priority_first,
        a_waiting_load_takes_its_highest_priority,
        a_released_hold_lowers_what_it_raised,
        a_dependency_waits_at_its_dependants_priority,
        a_held_dependencys_reload_waits_at_the_holds_priority,
        a_waiting_load_is_not_overtaken,
        the_resident_budget_refuses_a_load,
        an_accepted_load_is_charged_before_it_ends,
        a_hold_accepts_its_members_in_ascending_order,
        a_load_larger_than_the_window_is_refused,
        a_smaller_window_refuses_what_can_no_longer_start,
        a_kind_without_a_loader_is_published_from_the_index,
        a_withdrawn_version_stays_while_kept,
        a_withdrawn_load_a_hold_wanted_is_asked_for_again,
        a_withdrawn_load_only_a_claim_wanted_runs_on_unnamed,
        a_version_current_again_asks_for_its_dependencies,
        a_hold_is_pending_while_a_load_of_its_own_is_in_flight,
        table::a_hold_on_a_table_requests_each_entry_and_claims_none,
        table::a_hold_on_a_table_answers_as_its_tables_pin,
        table::a_hold_on_a_table_keeps_the_versions_it_names,
        table::a_hold_on_a_table_follows_nothing,
        table::a_table_holds_load_waits_at_the_versions_the_index_names,
        table::a_table_holds_own_loads_are_those_of_its_entries,
        table::a_table_holds_answer_stands_while_the_generation_does,
        table::holds_share_the_versions_their_tables_name,
    ];
    for check in checks {
        let gate = Arc::new(Gate::default());
        let loaders = vec![
            ErasedLoader::new(GatedTextLoader { gate: Arc::clone(&gate) }),
            ErasedLoader::new(CountedLoader { gate: Arc::clone(&gate) }),
        ];
        check(&make(loaders), &gate);
    }
}

/// What the suite's loaders pass through: a record of every call, in the order the calls
/// began, a count of the [`Counted`] assets alive, and a gate that holds each call while
/// it is closed.
#[derive(Default)]
struct Gate {
    state: Mutex<GateState>,
    /// Notified at every change of the state: a call's entry, the gate's opening, a
    /// counted asset's drop.
    changed: Condvar,
}

#[derive(Default)]
struct GateState {
    closed: bool,
    /// A loader's call waited past [`LIMIT`] at the closed gate and went on.
    overstayed: bool,
    /// The text of every load whose loader's call began, in the order they began.
    entered: Vec<String>,
    /// The [`Counted`] assets loaded and not yet dropped.
    alive: usize,
}

impl Gate {
    fn state(&self) -> MutexGuard<'_, GateState> {
        // Nothing panics with the lock held; a check that fails elsewhere must still be
        // able to open the gate as it unwinds.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Closes the gate until the guard is dropped, a check's failure included.
    fn close(&self) -> Closed<'_> {
        self.state().closed = true;
        Closed(self)
    }

    /// The texts loaded so far, in the order their loaders' calls began.
    fn entered(&self) -> Vec<String> {
        self.state().entered.clone()
    }

    /// The [`Counted`] assets loaded and not yet dropped.
    fn alive(&self) -> usize {
        self.state().alive
    }

    /// Waits until `ready` holds of the state, for at most [`LIMIT`]; whether it does.
    fn wait_until(&self, ready: impl Fn(&GateState) -> bool) -> bool {
        let deadline = Instant::now() + LIMIT;
        let mut state = self.state();
        while !ready(&state) {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return false;
            };
            state =
                self.changed.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        true
    }

    /// A loader's call: recorded, then held while the gate is closed, for at most
    /// [`LIMIT`]. A call held that long is let go and marked, and the check that closed
    /// the gate fails when it opens it: the store waited for a loader it held there.
    fn pass(&self, content: &str) {
        let deadline = Instant::now() + LIMIT;
        let mut state = self.state();
        state.entered.push(content.to_owned());
        self.changed.notify_all();
        while state.closed {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                state.overstayed = true;
                return;
            };
            state =
                self.changed.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

struct Closed<'a>(&'a Gate);

impl Drop for Closed<'_> {
    fn drop(&mut self) {
        let overstayed = {
            let mut state = self.0.state();
            state.closed = false;
            state.overstayed
        };
        self.0.changed.notify_all();
        if !std::thread::panicking() {
            assert!(!overstayed, "a call waited for a loader held at the gate");
        }
    }
}

/// The suite's text loader, recording each call and waiting at the gate.
struct GatedTextLoader {
    gate: Arc<Gate>,
}

impl Loader for GatedTextLoader {
    type Asset = Text;

    fn load(&self, bytes: &[u8], dependencies: &[AssetId]) -> Result<Text> {
        let text = TextLoader.load(bytes, dependencies)?;
        self.gate.pass(&text.0);
        Ok(text)
    }
}

/// A kind whose loaded assets the gate counts, each from its loader's call until it is
/// dropped, whoever keeps it; a drop notifies, so a check can wait for one. Its cooked
/// bytes are text, and its loader records and waits at the gate as the text loader does.
struct Counted {
    gate: Arc<Gate>,
}

impl Asset for Counted {
    const KIND: AssetKind = AssetKind::from_name("conformance.counted");
    const FORMAT_VERSION: u32 = 1;
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.gate.state().alive -= 1;
        self.gate.changed.notify_all();
    }
}

struct CountedLoader {
    gate: Arc<Gate>,
}

impl Loader for CountedLoader {
    type Asset = Counted;

    fn load(&self, bytes: &[u8], dependencies: &[AssetId]) -> Result<Counted> {
        let text = TextLoader.load(bytes, dependencies)?;
        self.gate.state().alive += 1;
        let counted = Counted { gate: Arc::clone(&self.gate) };
        self.gate.pass(&text.0);
        Ok(counted)
    }
}

fn counted(content: &str) -> CookedAsset {
    CookedAsset::new::<Counted>(content.as_bytes().to_vec(), [])
}

/// A kind the suite registers no loader for.
struct Art;

impl Asset for Art {
    const KIND: AssetKind = AssetKind::from_name("conformance.art");
    const FORMAT_VERSION: u32 = 7;
}

impl SimulationAsset for Art {}

fn set_of(ids: impl IntoIterator<Item = AssetId>) -> AssetSet {
    ids.into_iter().collect()
}

fn table_of(entries: impl IntoIterator<Item = (AssetId, AssetVersion)>) -> VersionTable {
    let mut table = VersionTable::new();
    for (id, version) in entries {
        table.set(id, version);
    }
    table
}

fn hold<H: ResidencyHarness>(
    harness: &H,
    ids: impl IntoIterator<Item = AssetId>,
    priority: u8,
) -> HoldId {
    harness.residency().hold(&set_of(ids), LoadPriority(priority))
}

/// The answer for a hold the check knows to be live.
fn pinned<H: ResidencyHarness>(harness: &H, hold: HoldId) -> Readiness<PinnedTable> {
    harness.residency().pinned(hold).expect("a live hold answers")
}

fn release<H: ResidencyHarness>(harness: &H, hold: HoldId) {
    harness.residency().release(hold).expect("a live hold is released");
}

/// A name that is not `hold`'s: no hold of a store that has taken no other.
fn another(hold: HoldId) -> HoldId {
    let flipped = HoldId::from_bits(hold.to_bits() ^ 1);
    flipped.or(HoldId::from_bits(2)).expect("two is not zero")
}

fn stats<H: ResidencyHarness>(harness: &H) -> ResidencyStats {
    harness.residency().stats()
}

fn generation<H: ResidencyHarness>(harness: &H) -> u64 {
    harness.catalog().generation()
}

fn is_pending<T>(readiness: &Readiness<T>) -> bool {
    matches!(readiness, Readiness::Pending)
}

/// Sets the window to `bytes` and leaves the memory budget unbounded.
fn window<H: ResidencyHarness>(harness: &H, bytes: u64) {
    let io = IoBudget { in_flight_bytes: bytes };
    harness.residency().set_budgets(Budgets { memory: MemoryBudget::UNBOUNDED, io });
}

/// Sets the memory budget to `bytes` and leaves the window unbounded.
fn resident<H: ResidencyHarness>(harness: &H, bytes: u64) {
    let memory = MemoryBudget { resident_bytes: bytes };
    harness.residency().set_budgets(Budgets { memory, io: IoBudget::UNBOUNDED });
}

fn exhausted(id: AssetId, version: AssetVersion) -> Option<crate::AssetFailure> {
    Some(failed(id, Some(version), ErrorKind::ResourceExhausted))
}

fn a_hold_publishes_its_set<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let a = offer(harness, A, text("alpha"));
    let c = offer(harness, C, text("gamma"));
    let b = offer(harness, B, text_with("beta", [C]));
    offer(harness, D, text("delta"));
    assert_eq!(stats(harness), ResidencyStats::default(), "a store starts with nothing");

    let held = hold(harness, [A, B], 0);
    harness.settle();

    let table = pinned(harness, held).ready().expect("the set is published");
    let expected = table_of([(A, a), (B, b), (C, c)]);
    assert_eq!(table.table(), &expected, "the set and what it reaches, at current versions");
    assert_eq!(harness.catalog().resolve(&set_of([A, B])), Readiness::Ready(expected.clone()));
    let handles: Vec<_> = table.handles().iter().map(|held| (held.id(), held.version())).collect();
    assert_eq!(handles, expected.iter().collect::<Vec<_>>(), "one handle per entry, in order");
    assert_eq!(table.get(AssetRef::<Text>::new(C)).map(|text| text.0.as_str()), Ok("gamma"));
    assert_eq!(newest_text(harness, A), ready_text(a, "alpha"), "a hold asks as a request does");
    assert!(is_pending(&harness.catalog().newest(D)), "outside the set and what it reaches");

    let mut loaded = gate.entered();
    loaded.sort();
    assert_eq!(loaded, ["alpha", "beta", "gamma"]);
    let now = stats(harness);
    assert_eq!((now.holds, now.resident_bytes, now.charged_bytes), (1, 14, 14));
    assert_eq!((now.charged_peak, now.in_flight_bytes), (14, 0));
    assert_eq!((now.unloaded, now.cancelled), (0, 0));

    let unknown = another(held);
    assert!(harness.residency().pinned(unknown).is_none(), "no such hold");
    let refused = harness.residency().release(unknown).expect_err("no such hold");
    assert_eq!(refused.kind(), ErrorKind::NotFound);

    let empty = hold(harness, [], 0);
    assert_ne!(empty, held, "a store never gives a name twice");
    let nothing = pinned(harness, empty).ready().expect("an empty set is ready");
    assert!(nothing.table().is_empty() && nothing.handles().is_empty());
}

/// The milestone 3 plan's "a version unloaded while a handle is held".
fn a_release_unloads_what_only_it_kept<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let a = offer(harness, A, text("alpha"));
    let held = hold(harness, [A], 0);
    harness.settle();
    let handle = harness.catalog().newest_typed(AssetRef::<Text>::new(A)).ready();
    let handle = handle.expect("a held asset is published");
    let table = pinned(harness, held).ready().expect("a held set is pinned");
    assert_eq!(gate.entered(), ["alpha"]);

    let before = generation(harness);
    release(harness, held);
    let after = generation(harness);
    assert!(after > before, "an unloading moves the generation");
    assert!(is_pending(&harness.catalog().get(A, a)), "unloaded: as if never requested");
    assert!(is_pending(&harness.catalog().newest(A)), "no current version any more");
    assert!(is_pending(&harness.catalog().resolve(&set_of([A]))));
    assert!(harness.residency().pinned(held).is_none(), "a released hold answers nothing");
    let refused = harness.residency().release(held).expect_err("released already");
    assert_eq!(refused.kind(), ErrorKind::NotFound);

    assert_eq!(handle.0, "alpha", "a handle keeps its content whatever the store unloads");
    assert_eq!((handle.id(), handle.version()), (A, a));
    assert_eq!(table.get(AssetRef::<Text>::new(A)).map(|text| text.0.as_str()), Ok("alpha"));

    let now = stats(harness);
    assert_eq!((now.holds, now.unloaded, now.cancelled), (0, 1, 0));
    assert_eq!((now.resident_bytes, now.charged_bytes, now.charged_peak), (0, 0, 5));
    harness.settle();
    assert_eq!(generation(harness), after, "nothing follows a release");

    let again = hold(harness, [A], 0);
    assert_ne!(again, held, "a store never gives a name twice");
    harness.settle();
    assert_eq!(newest_text(harness, A), ready_text(a, "alpha"));
    assert_eq!(gate.entered(), ["alpha", "alpha"], "unloaded content is loaded again");
}

fn unloaded_content_is_dropped_with_its_last_handle<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let a = offer(harness, A, counted("one"));
    let held = hold(harness, [A], 0);
    harness.settle();
    assert_eq!(gate.alive(), 1, "loaded once");
    let handle = harness.catalog().get(A, a).ready().expect("a held version is published");
    let table = pinned(harness, held).ready().expect("a held set is pinned");

    release(harness, held);
    assert!(is_pending(&harness.catalog().get(A, a)));
    assert_eq!(gate.alive(), 1, "a handle keeps the content");
    drop(handle);
    assert_eq!(gate.alive(), 1, "and so does a pinned table");
    drop(table);
    assert_eq!(gate.alive(), 0, "the store kept nothing of what it unloaded");
}

fn a_standing_request_outlives_a_hold<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let a = offer(harness, A, text("alpha"));
    let held = hold(harness, [A], 0);
    harness.settle();
    // A request of a version that is published for a hold alone makes it stay.
    harness.catalog().request(A, a, PRIORITY);
    harness.settle();

    let before = generation(harness);
    release(harness, held);
    assert_eq!(generation(harness), before, "nothing was unloaded");
    assert_eq!(text_at(harness, A, a), Readiness::Ready("alpha".into()));
    assert_eq!(newest_text(harness, A), ready_text(a, "alpha"), "and it is still current");
    assert_eq!(stats(harness).unloaded, 0);

    harness.residency().unload(A, a);
    assert!(generation(harness) > before, "an unloading moves the generation");
    assert!(is_pending(&harness.catalog().get(A, a)));
    assert!(is_pending(&harness.catalog().newest(A)));
    assert_eq!(stats(harness).unloaded, 1);

    let unloaded = generation(harness);
    harness.residency().unload(A, a);
    harness.residency().unload(AssetId::NONE, a);
    harness.residency().unload(MISSING, a);
    assert_eq!(generation(harness), unloaded, "nothing left to withdraw");
    assert_eq!(stats(harness).unloaded, 1);
    assert_eq!(gate.entered(), ["alpha"]);
}

fn two_holds_share_one_version<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let a = offer(harness, A, text("alpha"));
    let first = hold(harness, [A], 0);
    let second = hold(harness, [A], 3);
    assert_ne!(first, second);
    harness.settle();
    assert_eq!(gate.entered(), ["alpha"], "one load for both");
    let now = stats(harness);
    assert_eq!((now.holds, now.resident_bytes), (2, 5), "a version is charged once");

    let before = generation(harness);
    release(harness, first);
    assert_eq!(generation(harness), before, "the other hold keeps it");
    assert_eq!(text_at(harness, A, a), Readiness::Ready("alpha".into()));
    assert!(pinned(harness, second).ready().is_some());

    release(harness, second);
    assert!(is_pending(&harness.catalog().get(A, a)));
    let now = stats(harness);
    assert_eq!((now.holds, now.unloaded, now.resident_bytes), (0, 1, 0));
}

fn a_dependant_keeps_its_dependencies<H: ResidencyHarness>(harness: &H, _gate: &Gate) {
    let c = offer(harness, C, text("gamma"));
    let b = offer(harness, B, text_with("beta", [C]));
    harness.catalog().request_newest(C, PRIORITY);
    harness.settle();
    let held = hold(harness, [B], 0);
    harness.settle();

    // C loses its standing claim and stays: B is resident and current, and declares it.
    let before = generation(harness);
    harness.residency().unload(C, c);
    assert_eq!(generation(harness), before, "a dependant keeps its dependency");
    assert_eq!(text_at(harness, C, c), Readiness::Ready("gamma".into()));
    let table = pinned(harness, held).ready().expect("the hold's table still pins");
    assert_eq!(table.table(), &table_of([(B, b), (C, c)]));
    assert_eq!(stats(harness).unloaded, 0);

    release(harness, held);
    assert!(is_pending(&harness.catalog().get(B, b)));
    assert!(is_pending(&harness.catalog().get(C, c)), "nothing keeps the dependency now");
    assert_eq!(stats(harness).unloaded, 2);
}

fn a_wanted_load_keeps_its_dependencies<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let c = offer(harness, C, text("gamma"));
    harness.catalog().request_newest(C, PRIORITY);
    harness.settle();
    offer(harness, A, text("alpha"));
    let b = offer(harness, B, text_with("bravo", [C]));
    window(harness, 5);
    let held;
    {
        let _closed = gate.close();
        // B's load waits behind A's, which cannot end, and is wanted: so C stays kept
        // when it loses its claim, though nothing resident declares it.
        harness.catalog().request_newest(A, LoadPriority(9));
        held = hold(harness, [B], 0);
        let before = generation(harness);
        harness.residency().unload(C, c);
        assert_eq!(generation(harness), before, "a wanted load keeps its dependency");
        assert_eq!(text_at(harness, C, c), Readiness::Ready("gamma".into()));
        assert_eq!(stats(harness).unloaded, 0);
    }
    harness.settle();
    let table = pinned(harness, held).ready().expect("the set is published");
    assert_eq!(table.table(), &table_of([(B, b), (C, c)]));
    assert_eq!(gate.entered(), ["gamma", "alpha", "bravo"], "C was not loaded again");

    release(harness, held);
    assert!(is_pending(&harness.catalog().get(C, c)), "nothing keeps the dependency now");
    assert_eq!(stats(harness).unloaded, 2);
}

fn versions_that_keep_only_each_other_are_unloaded<H: ResidencyHarness>(harness: &H, _gate: &Gate) {
    let b_one = offer(harness, B, text("b one"));
    let a = offer(harness, A, text_with("a needs b", [B]));
    let first = hold(harness, [A], 0);
    harness.settle();
    // A later version of B declares A. It is published, since A has a current version,
    // and from then on each of the two is the other's dependant.
    let b_two = offer(harness, B, text_with("b needs a", [A]));
    let second = hold(harness, [B], 0);
    harness.settle();
    assert_eq!(newest_text(harness, B), ready_text(b_two, "b needs a"));
    assert!(is_pending(&harness.catalog().get(B, b_one)), "superseded, and kept by nothing");
    let table = pinned(harness, first).ready().expect("the pair is published");
    assert_eq!(table.table(), &table_of([(A, a), (B, b_two)]));

    release(harness, first);
    assert_eq!(text_at(harness, A, a), Readiness::Ready("a needs b".into()), "B's dependency");
    release(harness, second);
    assert!(is_pending(&harness.catalog().get(A, a)), "a dependant is no keeper by itself");
    assert!(is_pending(&harness.catalog().get(B, b_two)));
    let now = stats(harness);
    assert_eq!((now.unloaded, now.resident_bytes, now.charged_bytes), (3, 0, 0));
}

fn a_hold_follows_the_current_version<H: ResidencyHarness>(harness: &H, _gate: &Gate) {
    let one = offer(harness, A, text("one"));
    let first = hold(harness, [A], 0);
    harness.settle();
    let old = harness.catalog().newest_typed(AssetRef::<Text>::new(A)).ready();
    let old = old.expect("the first version is published");

    let two = offer(harness, A, text("two"));
    // Whether the store began the reload by itself is its own; a second hold asks.
    let second = hold(harness, [A], 0);
    harness.settle();
    assert_eq!(newest_text(harness, A), ready_text(two, "two"));
    assert!(is_pending(&harness.catalog().get(A, one)), "a hold keeps the current version only");
    assert_eq!(old.0, "one", "and a handle keeps what it has");
    for held in [first, second] {
        let table = pinned(harness, held).ready().expect("both holds follow the asset");
        assert_eq!(table.table(), &table_of([(A, two)]));
    }
    let now = stats(harness);
    assert_eq!((now.unloaded, now.resident_bytes), (1, 3));

    let before = generation(harness);
    release(harness, first);
    assert_eq!(generation(harness), before, "the second hold keeps the new version");
    release(harness, second);
    assert!(is_pending(&harness.catalog().get(A, two)));
    assert_eq!(stats(harness).unloaded, 2);
}

fn a_load_the_index_renames_is_replaced<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    offer(harness, A, text("alpha"));
    let one = offer(harness, B, text("b one"));
    window(harness, 5);
    let start = generation(harness);
    let (held, two);
    {
        let _closed = gate.close();
        // B's load waits behind A's, which cannot end. The index then names another
        // version of B: the waiting load is cancelled, and the hold's load of the newly
        // named version is accepted in its place, in the step that renamed it.
        harness.catalog().request_newest(A, LoadPriority(9));
        held = hold(harness, [B], 0);
        two = offer(harness, B, text("b two"));
    }
    harness.settle();
    let table = pinned(harness, held).ready().expect("the replacement is published");
    assert_eq!(table.table(), &table_of([(B, two)]));
    assert!(generation(harness) > start);
    assert!(is_pending(&harness.catalog().get(B, one)), "the cancelled load records nothing");
    assert_eq!(gate.entered(), ["alpha", "b two"]);
    let now = stats(harness);
    assert_eq!((now.cancelled, now.resident_bytes, now.charged_bytes), (1, 10, 10));
    release(harness, held);
}

fn a_claimed_load_the_index_renames_goes_on_and_is_asked_again<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    offer(harness, A, text("alpha"));
    let one = offer(harness, B, text("b one"));
    window(harness, 5);
    let start = generation(harness);
    let (held, two);
    {
        let _closed = gate.close();
        // B's load waits behind A's, claimed by the request and wanted by the hold. The
        // index then names another version of B: the claim keeps the old load going, and
        // the hold, which follows the version the index names, is asked for again.
        harness.catalog().request_newest(A, LoadPriority(9));
        harness.catalog().request(B, one, PRIORITY);
        held = hold(harness, [B], 0);
        two = offer(harness, B, text("b two"));
    }
    harness.settle();
    let table = pinned(harness, held).ready().expect("the hold's replacement is published");
    assert_eq!(table.table(), &table_of([(B, two)]));
    assert!(generation(harness) > start);
    assert_eq!(
        harness
            .catalog()
            .get_typed(AssetRef::<Text>::new(B), one)
            .ready()
            .map(|text| text.0.clone()),
        Some("b one".to_owned()),
        "the claimed load went on",
    );
    assert_eq!(gate.entered(), ["alpha", "b one", "b two"]);
    let now = stats(harness);
    assert_eq!((now.cancelled, now.resident_bytes, now.charged_bytes), (0, 15, 15));
    release(harness, held);
}

fn a_release_keeps_recorded_failures<H: ResidencyHarness>(harness: &H, _gate: &Gate) {
    let a = offer(harness, A, text_with("alpha", [MISSING]));
    let held = hold(harness, [A, MISSING], 0);
    harness.settle();
    let of_a = failed(A, Some(a), ErrorKind::NotFound);
    let of_missing = failed(MISSING, None, ErrorKind::NotFound);
    assert_eq!(failure_of(harness.catalog().newest(A)), Some(of_a));
    assert_eq!(failure_of(harness.catalog().newest(MISSING)), Some(of_missing));
    let lowest = if A < MISSING { of_a } else { of_missing };
    assert_eq!(failure_of(pinned(harness, held)), Some(lowest), "as `resolve` answers");

    let before = generation(harness);
    release(harness, held);
    assert_eq!(generation(harness), before, "nothing was resident");
    assert_eq!(failure_of(harness.catalog().newest(A)), Some(of_a), "a failure stays recorded");
    assert_eq!(failure_of(harness.catalog().get(A, a)), Some(of_a));
    assert_eq!(failure_of(harness.catalog().newest(MISSING)), Some(of_missing));
    let now = stats(harness);
    assert_eq!((now.unloaded, now.cancelled, now.charged_bytes), (0, 0, 0));
}

/// The milestone 3 plan's "a load cancelled".
fn a_released_hold_cancels_what_only_it_wanted<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    offer(harness, A, text("alpha"));
    let b = offer(harness, B, text("bravo"));
    window(harness, 5);
    let start = generation(harness);
    {
        let _closed = gate.close();
        // The window holds one load of five bytes: A's, which cannot end.
        harness.catalog().request_newest(A, LoadPriority(9));
        let held = hold(harness, [B], 0);
        release(harness, held);
        assert_eq!(generation(harness), start, "a cancelled load moves nothing");
        assert_eq!(stats(harness).cancelled, 1, "cancelled in the step of the release");
    }
    harness.settle();
    assert_eq!(gate.entered(), ["alpha"], "a cancelled load that had not started never runs");
    assert!(is_pending(&harness.catalog().get(B, b)), "and records nothing");
    assert!(is_pending(&harness.catalog().newest(B)));
    let now = stats(harness);
    assert_eq!((now.cancelled, now.unloaded, now.holds), (1, 0, 0));
    assert_eq!((now.charged_bytes, now.in_flight_bytes), (5, 0), "what it charged is given back");

    let settled = generation(harness);
    harness.settle();
    assert_eq!(generation(harness), settled);
    let again = hold(harness, [B], 0);
    harness.settle();
    assert_eq!(
        newest_text(harness, B),
        ready_text(b, "bravo"),
        "a cancelled load can be asked again"
    );
    assert_eq!(gate.entered(), ["alpha", "bravo"]);
    release(harness, again);
}

fn a_release_cancels_what_only_its_dependants_wanted<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    offer(harness, A, text("alpha"));
    let c = offer(harness, C, text("gamma"));
    let b = offer(harness, B, text_with("bravo", [C]));
    window(harness, 5);
    let start = generation(harness);
    {
        let _closed = gate.close();
        // B's load waits for C's, and C's waits behind A's, which cannot end. Nothing but
        // B's load wants C's, and nothing but the hold wants B's.
        harness.catalog().request_newest(A, LoadPriority(9));
        let held = hold(harness, [B], 0);
        release(harness, held);
        assert_eq!(generation(harness), start, "a cancelled load moves nothing");
        assert_eq!(stats(harness).cancelled, 2, "the dependant's load and its dependency's");
    }
    harness.settle();
    assert_eq!(gate.entered(), ["alpha"], "neither ever runs");
    assert!(is_pending(&harness.catalog().get(B, b)));
    assert!(is_pending(&harness.catalog().get(C, c)));
    assert!(is_pending(&harness.catalog().newest(C)));
    let now = stats(harness);
    assert_eq!((now.cancelled, now.charged_bytes, now.in_flight_bytes), (2, 5, 0));
}

fn a_cancelled_load_that_had_started_publishes_nothing<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    let a = offer(harness, A, counted("alpha"));
    let start = generation(harness);
    let workers = harness.loads_on_workers();
    {
        let _closed = gate.close();
        // Nothing holds the load back, so a store that loads on workers starts it, and
        // the check waits until it is inside its loader's call, which cannot end.
        let held = hold(harness, [A], 0);
        if workers {
            let entered = gate.wait_until(|state| state.entered == ["alpha"]);
            assert!(entered, "an accepted load that fits the window starts");
        } else {
            assert!(gate.entered().is_empty(), "a store that says it loads in `settle` did not");
        }
        release(harness, held);
        let now = stats(harness);
        assert_eq!((now.cancelled, now.holds), (1, 0));
        assert_eq!((now.charged_bytes, now.in_flight_bytes), (0, 0), "given back in the step");
        let started = u64::from(workers);
        assert_eq!((now.started, now.left_running), (started, started), "its call is held");
    }
    if workers {
        // The call returns now. The load's task ends by dropping what the call made,
        // which the gate sees; a store that published it would keep it alive.
        let dropped = gate.wait_until(|state| state.alive == 0);
        assert!(dropped, "the cancelled call's result is dropped, not published");
    }
    harness.settle();
    if !workers {
        assert!(gate.entered().is_empty(), "a load cancelled before `settle` never starts");
    }
    assert_eq!(generation(harness), start, "its result is dropped: nothing moves");
    assert!(is_pending(&harness.catalog().get(A, a)));
    assert!(is_pending(&harness.catalog().newest(A)));
    let now = stats(harness);
    assert_eq!((now.cancelled, now.unloaded, now.resident_bytes), (1, 0, 0));
    assert_eq!((now.charged_bytes, now.in_flight_bytes), (0, 0), "nothing is charged at its end");
    let peak = u64::from(workers);
    assert_eq!((now.left_running, now.left_running_peak), (0, peak), "the call returned");
    assert_eq!(gate.alive(), 0);

    let again = hold(harness, [A], 0);
    harness.settle();
    let published = harness.catalog().newest(A).ready().map(|handle| handle.version());
    assert_eq!(published, Some(a), "a cancelled load can be asked again");
    assert_eq!(stats(harness).started, u64::from(workers) + 1, "and starts again");
    assert_eq!(gate.alive(), 1);
    release(harness, again);
}

fn an_unload_cancels_a_standing_load<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    offer(harness, A, text("alpha"));
    let b = offer(harness, B, text("bravo"));
    let c = offer(harness, C, text("gamma"));
    window(harness, 5);
    {
        let _closed = gate.close();
        harness.catalog().request_newest(A, LoadPriority(9));
        harness.catalog().request(B, b, PRIORITY);
        harness.catalog().request_newest(C, PRIORITY);
        // B's request is withdrawn. C's is too, but a hold wants C's load, which stays.
        let held = hold(harness, [C], 0);
        harness.residency().unload(B, b);
        harness.residency().unload(C, c);
        assert_eq!(stats(harness).cancelled, 1, "a load a hold wants stays");
        release(harness, held);
        assert_eq!(stats(harness).cancelled, 2, "now nothing wants C's load");
    }
    harness.settle();
    assert_eq!(gate.entered(), ["alpha"]);
    assert!(is_pending(&harness.catalog().get(B, b)));
    assert!(is_pending(&harness.catalog().get(C, c)));
    assert_eq!(stats(harness).unloaded, 0);
}

fn the_window_starts_the_highest_priority_first<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    for (id, content) in [(A, "alpha"), (B, "bravo"), (C, "gamma"), (D, "delta")] {
        offer(harness, id, text(content));
    }
    window(harness, 5);
    {
        let _closed = gate.close();
        harness.catalog().request_newest(A, LoadPriority(9));
        hold(harness, [B], 1);
        hold(harness, [C], 3);
        hold(harness, [D], 2);
    }
    harness.settle();
    assert_eq!(gate.entered(), ["alpha", "gamma", "delta", "bravo"], "highest priority first");
    let now = stats(harness);
    assert_eq!((now.in_flight_peak, now.in_flight_bytes), (5, 0), "one load in the window");
    assert_eq!(
        (now.resident_bytes, now.refused_in_flight),
        (20, 0),
        "a waiting load is not refused"
    );
}

fn a_waiting_load_takes_its_highest_priority<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    for (id, content) in [(A, "alpha"), (B, "bravo"), (C, "gamma"), (D, "delta")] {
        offer(harness, id, text(content));
    }
    window(harness, 5);
    {
        let _closed = gate.close();
        harness.catalog().request_newest(A, LoadPriority(9));
        hold(harness, [B], 1);
        hold(harness, [C], 1);
        hold(harness, [D], 1);
        // A second hold raises D's load; B and C stay equal and keep their order.
        hold(harness, [D], 2);
    }
    harness.settle();
    let order = ["alpha", "delta", "bravo", "gamma"];
    assert_eq!(gate.entered(), order, "a second hold raises a waiting load");
}

fn a_released_hold_lowers_what_it_raised<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    offer(harness, A, text("alpha"));
    offer(harness, B, text("bravo"));
    offer(harness, D, text("delta"));
    window(harness, 5);
    {
        let _closed = gate.close();
        harness.catalog().request_newest(A, LoadPriority(9));
        hold(harness, [B], 2);
        let _low = hold(harness, [D], 1);
        let high = hold(harness, [D], 3);
        // The raise goes with the hold that made it: D is wanted at one again, behind B.
        release(harness, high);
        assert_eq!(stats(harness).cancelled, 0, "the other hold still wants it");
    }
    harness.settle();
    assert_eq!(gate.entered(), ["alpha", "bravo", "delta"], "the raise went with its hold");
}

fn a_dependency_waits_at_its_dependants_priority<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    offer(harness, A, text("alpha"));
    offer(harness, B, text("bravo"));
    offer(harness, C, text("gamma"));
    offer(harness, D, text_with("delta", [C]));
    window(harness, 5);
    {
        let _closed = gate.close();
        harness.catalog().request_newest(A, LoadPriority(9));
        hold(harness, [B], 2);
        hold(harness, [C], 1);
        // D's hold raises its dependency, which was accepted before D and so goes first.
        hold(harness, [D], 3);
    }
    harness.settle();
    let order = ["alpha", "gamma", "delta", "bravo"];
    assert_eq!(gate.entered(), order, "a dependency waits at its dependant's priority");
}

/// A hold's priority passes through a resident current version to what it declares: the
/// load of a held asset's dependency that a mount renamed, asked for at the lowest
/// priority, waits at the hold's, ahead of a lower one that waited first.
fn a_held_dependencys_reload_waits_at_the_holds_priority<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    offer(harness, C, text("gamm1"));
    offer(harness, A, text_with("alpha", [C]));
    offer(harness, B, text("bravo"));
    offer(harness, D, text("delta"));
    hold(harness, [A], 9);
    harness.settle();
    let loaded = gate.entered().len();
    window(harness, 5);
    {
        let _closed = gate.close();
        // B takes the window first in any store; D then waits at five.
        harness.catalog().request_newest(B, LoadPriority(10));
        hold(harness, [D], 5);
        // C is named at another version, which is asked for at nought; the hold reaches it
        // through A's current version.
        offer(harness, C, text("gamm2"));
        harness.catalog().request_newest(C, LoadPriority(0));
    }
    harness.settle();
    let order = ["bravo", "gamm2", "delta"];
    assert_eq!(gate.entered()[loaded..], order, "the reload waits at the hold's priority");
}

fn a_waiting_load_is_not_overtaken<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    offer(harness, A, text("alpha"));
    offer(harness, B, text("bravobravo"));
    offer(harness, C, text("gamma"));
    window(harness, 10);
    {
        let _closed = gate.close();
        harness.catalog().request_newest(A, LoadPriority(9));
        // Ten bytes do not fit beside A's five. C's five would, and C is behind B.
        hold(harness, [B], 3);
        hold(harness, [C], 1);
    }
    harness.settle();
    let order = ["alpha", "bravobravo", "gamma"];
    assert_eq!(gate.entered(), order, "none starts ahead of one before it in the order");
    let now = stats(harness);
    assert_eq!((now.in_flight_peak, now.refused_in_flight), (10, 0));
}

/// The milestone 3 plan's "a budget refused".
fn the_resident_budget_refuses_a_load<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let a = offer(harness, A, text("alpha"));
    let b = offer(harness, B, text("bravo bravo"));
    let c = offer(harness, C, text_with("gamma", [B]));
    resident(harness, 12);

    let first = hold(harness, [A], 0);
    harness.settle();
    assert_eq!(newest_text(harness, A), ready_text(a, "alpha"));

    // Five bytes are resident and B is eleven: past twelve.
    let before = generation(harness);
    let second = hold(harness, [B], 0);
    assert!(generation(harness) > before, "a refusal is recorded in the step that asked");
    harness.settle();
    assert_eq!(failure_of(harness.catalog().newest(B)), exhausted(B, b), "a refusal is a value");
    assert_eq!(failure_of(harness.catalog().get(B, b)), exhausted(B, b));
    assert_eq!(failure_of(pinned(harness, second)), exhausted(B, b));
    assert_eq!(gate.entered(), ["alpha"], "a refused load's loader never runs");
    let now = stats(harness);
    assert_eq!((now.refused_resident, now.refused_in_flight), (1, 0));
    assert_eq!((now.charged_bytes, now.resident_bytes), (5, 5), "a refused load charges nothing");

    // A dependant fails with its dependency's kind, as for any failed dependency.
    let third = hold(harness, [C], 0);
    harness.settle();
    assert_eq!(failure_of(harness.catalog().newest(C)), exhausted(C, c));
    assert_eq!(
        stats(harness).refused_resident,
        2,
        "the dependency was asked for and refused again"
    );
    assert_eq!(stats(harness).charged_bytes, 5, "a failed load gives back what it charged");

    // Room appears. Nothing is retried by itself, and the failure stays the answer.
    release(harness, first);
    harness.settle();
    assert!(is_pending(&harness.catalog().get(A, a)));
    assert_eq!(failure_of(harness.catalog().newest(B)), exhausted(B, b));
    let ran = gate.entered().iter().any(|text| text == "bravo bravo");
    assert!(!ran, "no refusal ran the loader");

    // Asking again retries it, and it fits.
    let fourth = hold(harness, [B], 0);
    harness.settle();
    assert_eq!(newest_text(harness, B), ready_text(b, "bravo bravo"));
    assert_eq!(stats(harness).charged_bytes, 11);

    // A budget set below the charge unloads nothing and refuses what comes next.
    let before = generation(harness);
    resident(harness, 1);
    assert_eq!(generation(harness), before, "a budget changes no answer");
    assert_eq!(text_at(harness, B, b), Readiness::Ready("bravo bravo".into()));
    let fifth = hold(harness, [A], 0);
    harness.settle();
    assert_eq!(failure_of(harness.catalog().newest(A)), exhausted(A, a));
    assert_eq!(stats(harness).unloaded, 1, "only the release unloaded anything");
    for held in [second, third, fourth, fifth] {
        release(harness, held);
    }
}

/// D173 as amended with D175, "A hold's own loads": `pinned(hold)` is `Pending` where
/// `resolve` of the hold's set then `pin` would answer `Failed` and a load of the hold's
/// own is in flight for an asset the set lacks.
///
/// The check holds the rule for a member's load first, then for a dependency's in ten
/// cases, and then three more cases of the rules beside it. Each case has assets of its
/// own, named here by their roles: where a case says which of two is the lower, its roles
/// are given its assets in ascending order. In the first four and the sixth, A's first
/// version declares C, is resident by a claim and is not current, A's later version being
/// the current one, and C is unloaded; the fifth and the last four say what differs.
///
/// 1. *A failure recorded before.* C is given a recorded failure and no current version:
///    the memory budget refuses a request for it, and the budget is lifted. With the gate
///    closed, A's later version is withdrawn and a hold is taken on A, whose step makes
///    the first version current and accepts C's load. The set lacks C alone, so `resolve`
///    is `Failed` with C's refusal, by the amended rule for a dependency a set lacks, and
///    `pinned` of the hold must be `Pending`. With the gate open both are `Ready`, with
///    both versions. A store that counts the loads of members alone breaks it.
/// 2. *The retry's own failure.* The memory budget has no room for C. A's later version is
///    withdrawn and a hold is taken on A: its step makes the first version current, and
///    the budget refuses C's load there. `resolve` and `pinned` are both `Failed` with
///    that refusal, where both were `Pending` for good before the amendment. The budget is
///    lifted and, with the gate closed, a second hold is taken on A. Its step asks for C
///    again, though A is current, so the second hold is `Pending` while the first still
///    answers the refusal; with the gate open both are `Ready`. A `resolve` that leaves a
///    lacked dependency `Pending` breaks the first half. A hold that asks for its members
///    alone does not break the second: the ask at its step's end asks for C in the same
///    step, and the eleventh case is the one that tells the two apart.
/// 3. *A dependency lacked later.* C is given a recorded failure as in the first case. A
///    hold is taken on A while A's later version is current, and answers `Ready`. With the
///    gate closed, A's later version is withdrawn and another call's `request_newest` of A
///    makes the first version current and accepts C's load. The hold's set came to lack C
///    in that step, so the load is the hold's own: `resolve` is `Failed` with C's refusal
///    and `pinned` of the hold must be `Pending`, an answer that changed from `Ready` in
///    a step that moved the generation. With the gate open both are `Ready`. A store that
///    gives a hold no load of its own after its step but at a renaming breaks it.
/// 4. *The order of a hold's step.* Here A's first version declares C and D, C the lower,
///    and C's version declares E; all three are unloaded. A's later version is withdrawn,
///    and a hold on A under a memory budget with no room makes the first version current:
///    C's load and D's are refused. The budget is then given room for any two of the three
///    loads and not for all and, with the gate closed, a second hold is taken on A. Its
///    step asks for C whole, E with it, before it asks for D: C's load and E's are
///    accepted and D's is refused. With the gate open C and E are current, and `pinned`
///    of the second hold is `Failed` with D's refusal. A step that asks for every
///    dependency the set lacks before any of theirs accepts C's and D's and refuses E's,
///    so that D is current and the hold fails for C: it breaks the case.
/// 5. *An asset behind a dependency that is current.* Here it is C whose first version,
///    which declares D, is resident by a claim and is not current, C's later version being
///    the current one, and D is unloaded; A has one version, of the kind the suite
///    registers no loader for, which declares C. Under a memory budget with no room, C's
///    later version is withdrawn and `request_newest` of C makes the first version current:
///    D's load is refused, and nothing is in flight for D. The budget is lifted and, with
///    the gate closed, a hold is taken on A. Its set reaches A alone, so its step asks for
///    A and for nothing else, and publishes A, C being current: that step is the one in
///    which the set comes to lack D, and the store asks for D at its end. D's load is held
///    at the gate, and it is the hold's own: `newest` of A is `Ready`, `resolve` of A is
///    `Failed` with D's refusal, and `pinned` must be `Pending`. With the gate open, after
///    `settle`, `pinned` is `Ready` with A, C and D. *Its retry.* The same, with A's one
///    version of a kind the suite loads, and the budget given room for A's load and not for
///    D's before the hold is taken. The step that publishes A, the step of its load's end,
///    asks for D and is refused, `refused_resident` counts the refusal, and `pinned` is
///    `Failed` with it. The hold is released, the budget is lifted, and a second hold on A
///    is `Ready` after `settle`, D having been asked for in the same way. A store that asks
///    for nothing at a step's end breaks both halves: every hold on A answers `Failed` with
///    the refusal recorded before it was taken, for good. A store that does not make the
///    load the step's end accepts the hold's own breaks the first: `pinned` answers D's
///    refusal while its retry is in flight.
/// 6. *Room for one.* Here A's first version declares C and D, C the lower; each has one
///    version, of one size, which declares nothing, and both are unloaded. The memory
///    budget is given room for one of the two loads and not for both. A's later version is
///    withdrawn and a hold is taken on A: its step makes the first version current and asks
///    for C before D, so C's load is accepted and D's is refused. After `settle` C is
///    current and `pinned` is `Failed` with D's refusal. The lane writes it a second time
///    for a version whose load the step accepts: neither version of A's is resident, the
///    budget has room for A's load and one more, and the refusal is recorded for D and none
///    for C; `pinned` is there `Failed` with A's own failure, which carries A's id and the
///    kind `ResourceExhausted`, and not with D's refusal. A call that asks for a version's
///    dependencies from the highest `AssetId` down accepts D's load and refuses C's in
///    both, and breaks the case.
/// 7. *One order over the holds.* Here C's first version, which declares D, is made current
///    again without D as in the fifth case, and so is the first version of another asset,
///    F, which declares E. D is the higher of D and E; the two are unloaded and of one
///    size, and each has a refusal recorded and nothing in flight. G is unloaded, of that
///    size, and declares nothing. A has one version, which declares C and G, and B one,
///    which declares F and G; both are of the kind the suite registers no loader for, so
///    one step, the one that publishes G, publishes both. The memory budget is given room
///    for two loads of that size and not for three. With the gate closed, so that G is not
///    published between the two, a hold is taken on A, and then one on B. In the step that
///    publishes G the first hold's set comes to lack D and the second's E, and the store
///    asks for E first, as the lower, whichever hold lacks it: E's load is accepted and D's
///    is refused. After `settle` the first hold is `Failed` with D's refusal and the second
///    is `Ready`. A store that asks hold by hold, in the order the holds were taken, accepts
///    D's load and refuses E's, so that the first hold is `Ready` and the second fails: it
///    breaks the case.
/// 8. *A second hold.* The fifth case's retry as far as its refusal, with the hold that
///    answers `Failed` kept and not released. The budget is lifted. B has one version,
///    which declares C and is not resident, and a second hold is taken on B. The step that
///    publishes B is the one in which the second hold's set comes to lack D, though the
///    first hold's set lacked D before the second was taken, and the store asks for D at
///    that step's end: after `settle` the second hold is `Ready` with B, C and D, and the
///    first with A, C and D. A store that keeps what the holds' sets came to lack as one
///    record over all of them asks for nothing there: both holds answer `Failed` with the
///    refusal recorded before the second was taken, for good.
/// 9. *A second look.* Here C's first version, which declares D, is resident by a claim and
///    is not current, C's later version being the current one, as in the fifth case; D's
///    one version is unloaded and withdrawn, so that the index names none. C's later
///    version is withdrawn and `request_newest` of C makes the first version current:
///    `NotFound` is recorded for D, and nothing is in flight for it. B's first version,
///    which declares E, is made current again in the same way, with `NotFound` recorded for
///    E. D is then given a version of the kind the suite registers no loader for, which
///    declares B, and E a version that declares nothing; A has one version, which declares
///    C and is not resident. A hold is taken on A. The step that publishes A is the one in
///    which its set comes to lack D, and the store asks for D at that step's end. D is
///    published from the index in that same step, B being current, and the set then lacks
///    E, which only a second look finds: the store asks for E too, and after `settle`
///    `pinned` is `Ready` with all five. A store that looks once at a step's end leaves the
///    hold `Failed` with the `NotFound` recorded for E before the hold was taken, for good.
/// 10. *A failure of another version.* The fifth case's first half, with an older version
///     of D in the source, provided before the one the index names: it declares A, and its
///     loader fails its content with `InvalidData`. After the budget is lifted and before
///     the hold is taken, `request` of the older version accepts its load, and A's with it.
///     That load waits for A's, so it ends, failed, no earlier than the step that publishes
///     A, and in the reference store in that step, which is the one in which the hold's set
///     comes to lack D. The failure is not one of the version the index names for D, so the
///     store asks for D at that step's end: after `settle` `pinned` is `Ready` with A, C
///     and D. A store that passes over an asset for a failure of any of its versions leaves
///     the hold `Failed` with the refusal recorded before it was taken, for good.
///
/// The three cases beside them:
///
/// 11. *A hold's step before the step's end.* Here C's first version, which declares D,
///     and F's first version, which declares E, are each current again without that
///     dependency as in the fifth case, D's and E's loads refused; E is the lower of the
///     two, and they are of one size. B has one version, of the kind the suite registers
///     no loader for, which declares F and X; X has one version, which declares nothing. A
///     first hold is taken on B under a memory budget with no room: X's load is refused,
///     and B fails with it. The budget is lifted and `request_newest` of X makes X current;
///     nothing asks for B again, and nothing renames it. A has one version, which declares
///     B and is not resident. The memory budget is given room for A's load and one of D's
///     and E's, and a second hold is taken on A and C. Its step accepts A's load, and the
///     ask for B that load makes publishes B, F and X being current, so that the first
///     hold's set comes to lack E; then the step asks for D, which its own set lacks, and
///     D's load is accepted; and the ask at the step's end asks for E, which is refused.
///     After `settle` D is current and the first hold is `Failed` with E's refusal. A hold
///     that asks for its members alone leaves D to the ask at the step's end, which takes E
///     first as the lower: D is refused. Where no other hold comes to lack anything in the
///     hold's step, the ask at its end makes the asks the hold's own step makes, in the
///     same order, so this case is the one that tells the two apart.
/// 12. *An own load the set no longer lacks.* A hold on A and on an asset the index does
///     not name makes A's first version current, and C's load, accepted in its step, is
///     its own; `pinned` is `Pending`. With the gate closed, `request` of C's version
///     keeps C's load going, the index names A's later version again and `request_newest`
///     of A makes it current. The set lacks C no more, so `pinned` is `Failed` with the
///     other member's `NotFound`, though C's load is still in flight. A store that is
///     `Pending` while any load of the hold's own is in flight answers `Pending`, and then
///     `Failed` when `unload` of C cancels that load, which moves no generation.
/// 13. *A renamed load a claim keeps going.* A's load is refused once, and the memory
///     budget is given room for that load alone. With the gate closed, a hold on A accepts
///     the load, which is its own, and `request` of the version keeps it going. The index
///     then names a later version of A, whose load the renaming refuses. The renamed load
///     is the hold's own no more, and it has none in its place, so `pinned` is `Failed`
///     with the later version's refusal; after `settle` it still is. A store that keeps the
///     renamed load as the hold's own answers `Pending` while the gate is closed.
///
/// No case renews a load (`README.md`, "Residency", *A hold's own loads*): the harness
/// gives a version one source and the reference store renews nothing, so that sentence of
/// the rule is held by `lactose-asset`'s own tests of its mounts.
fn a_hold_is_pending_while_a_load_of_its_own_is_in_flight<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    let b = offer(harness, B, text("bravo"));
    // The memory budget refuses B's load, in the step that asked: the hold has no load in
    // flight, and the refusal is the answer.
    resident(harness, 1);
    let refused = hold(harness, [B], 0);
    harness.settle();
    assert_eq!(failure_of(pinned(harness, refused)), exhausted(B, b), "a refusal is the answer");

    // There is room now. A second hold asks again; its load is accepted and cannot end.
    harness.residency().set_budgets(Budgets::UNBOUNDED);
    let before = generation(harness);
    let (retry, found, mixed, two);
    {
        let _closed = gate.close();
        retry = hold(harness, [B], 0);
        assert_eq!(generation(harness), before, "accepting a load moves nothing");
        let recorded = failure_of(harness.catalog().newest(B));
        assert_eq!(recorded, exhausted(B, b), "a load in flight leaves `newest` its failure");
        let resolved = failure_of(harness.catalog().resolve(&set_of([B])));
        assert_eq!(resolved, exhausted(B, b), "a load in flight leaves `resolve` its failure");
        assert!(is_pending(&pinned(harness, retry)), "a hold is pending while its retry loads");

        // A hold that accepts nothing, because the load it wants is already in flight.
        found = hold(harness, [B], 0);
        let waits = is_pending(&pinned(harness, found));
        assert!(waits, "a hold that found its load in flight is pending");

        // The hold taken before the retry was accepted has no load of its own.
        let earlier = failure_of(pinned(harness, refused));
        assert_eq!(earlier, exhausted(B, b), "an earlier hold keeps its answer");
        assert_eq!(generation(harness), before, "and nothing has moved");

        // A member that has failed is not answered for while another member's load is in
        // flight, whichever of the two is the lower.
        mixed = hold(harness, [B, MISSING], 0);
        assert!(generation(harness) > before, "the missing member's failure is recorded");
        let waits = is_pending(&pinned(harness, mixed));
        assert!(waits, "a hold with a failed member is pending while another member loads");

        // The index names another version of B: the load is renamed, and its replacement
        // is the load of each hold that had the first as its own.
        two = offer(harness, B, text("bravo two"));
        let recorded = failure_of(harness.catalog().newest(B));
        assert_eq!(recorded, exhausted(B, b), "a renaming leaves `newest` its failure");
        for held in [retry, found, mixed] {
            let waits = is_pending(&pinned(harness, held));
            assert!(waits, "a hold is pending while the replacement of its load is in flight");
        }
    }
    harness.settle();

    let expected = table_of([(B, two)]);
    for held in [refused, retry, found] {
        let table = pinned(harness, held).ready().expect("the retry is published");
        assert_eq!(table.table(), &expected);
    }
    let of_missing = failed(MISSING, None, ErrorKind::NotFound);
    assert_eq!(failure_of(pinned(harness, mixed)), Some(of_missing), "then as `resolve` answers");
    assert_eq!(newest_text(harness, B), ready_text(two, "bravo two"));
    for held in [refused, retry, found, mixed] {
        release(harness, held);
    }

    let cases: [fn(&H, &Gate); 13] = [
        a_failure_recorded_before,
        the_retrys_own_failure,
        a_dependency_lacked_later,
        the_order_of_a_holds_step,
        an_asset_behind_a_dependency_that_is_current,
        room_for_one,
        one_order_over_the_holds,
        a_second_hold,
        a_second_look,
        a_failure_of_another_version,
        a_holds_step_before_the_steps_end,
        an_own_load_the_set_no_longer_lacks,
        a_renamed_load_a_claim_keeps_going,
    ];
    for case in cases {
        case(harness, gate);
        harness.residency().set_budgets(Budgets::UNBOUNDED);
    }
}

/// `N` assets of one case of a check, apart from every other case's, in ascending order.
fn assets<const N: usize>(case: &str) -> [AssetId; N] {
    let mut ids = core::array::from_fn(|n| AssetId::from_name(&format!("conformance/{case}/{n}")));
    ids.sort_unstable();
    ids
}

/// Settles until a settle moves the generation no more. The ask at a step's end accepts
/// its load in the step that made the set lack the asset, which in a store that loads on
/// workers is the step of a load's end, after the call to `settle` began and so outside
/// what that call waits for. A step that makes a set lack an asset changes a current
/// version, so a settle across which the generation stands accepted nothing of the kind.
fn settle_whole<H: ResidencyHarness>(harness: &H) {
    for _ in 0..64 {
        let before = generation(harness);
        harness.settle();
        if generation(harness) == before {
            return;
        }
    }
    panic!("the generation still moves after 64 settles");
}

/// A version of the kind the suite registers no loader for.
fn art(byte: u8, dependencies: impl IntoIterator<Item = AssetId>) -> CookedAsset {
    CookedAsset { header: CookedHeader::new(Art::KIND, 7, dependencies), bytes: vec![byte] }
}

/// Brings `id` to where its first version, which declares `dependencies`, is resident by
/// a claim and not current, its later version is current and claimed, and every
/// dependency is unloaded. Holds load each version and are released, and `request` claims
/// each once it is resident, so that no request follows `id` or a dependency: a store that
/// reloads what a request follows asks for nothing when the index changes afterwards.
/// Returns the two versions and the dependencies'.
fn later_current<H: ResidencyHarness>(
    harness: &H,
    id: AssetId,
    dependencies: &[(AssetId, CookedAsset)],
) -> (AssetVersion, AssetVersion, Vec<AssetVersion>) {
    let versions: Vec<AssetVersion> = dependencies
        .iter()
        .map(|(dependency, cooked)| offer(harness, *dependency, cooked.clone()))
        .collect();
    let declared = dependencies.iter().map(|&(dependency, _)| dependency);
    let one = offer(harness, id, text_with("one", declared));
    let first = hold(harness, [id], 0);
    settle_whole(harness);
    harness.catalog().request(id, one, PRIORITY);
    let two = offer(harness, id, text("two"));
    let second = hold(harness, [id], 0);
    settle_whole(harness);
    harness.catalog().request(id, two, PRIORITY);
    release(harness, first);
    release(harness, second);
    assert_eq!(newest_text(harness, id), ready_text(two, "two"), "the later version is current");
    for (&(dependency, _), &version) in dependencies.iter().zip(&versions) {
        let unloaded = is_pending(&harness.catalog().get(dependency, version));
        assert!(unloaded, "a version that is not current keeps nothing");
    }
    (one, two, versions)
}

/// [`later_current`], and the later version withdrawn, so that the index names the first
/// again. Whatever makes the first version current makes it current without its
/// dependencies. Returns its version and theirs.
fn named_again<H: ResidencyHarness>(
    harness: &H,
    id: AssetId,
    dependencies: &[(AssetId, CookedAsset)],
) -> (AssetVersion, Vec<AssetVersion>) {
    let (one, two, versions) = later_current(harness, id, dependencies);
    harness.withdraw(id, two);
    (one, versions)
}

/// Makes current each of `ids`, whose versions the index names are resident and not
/// current, through a hold under a memory budget with no room, so that a refusal is
/// recorded for each dependency they make current without; then releases the hold and
/// lifts the budget.
fn current_again_refused<H: ResidencyHarness>(harness: &H, ids: &[AssetId]) {
    resident(harness, stats(harness).charged_bytes);
    let held = hold(harness, ids.iter().copied(), 0);
    settle_whole(harness);
    release(harness, held);
    harness.residency().set_budgets(Budgets::UNBOUNDED);
}

/// Records a refusal for the version the index names for `id`, which has no current
/// version and no load in flight, and lifts the budget again.
fn refuse<H: ResidencyHarness>(harness: &H, id: AssetId, version: AssetVersion) {
    current_again_refused(harness, &[id]);
    assert_eq!(failure_of(harness.catalog().newest(id)), exhausted(id, version));
}

/// Sets the memory budget to the charge and `room` bytes more.
fn room<H: ResidencyHarness>(harness: &H, room: u64) {
    resident(harness, stats(harness).charged_bytes + room);
}

/// Case 1 of the check's comment.
fn a_failure_recorded_before<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let [a, c] = assets("own/1");
    let (one, versions) = named_again(harness, a, &[(c, text("gamma"))]);
    let gamma = versions[0];
    refuse(harness, c, gamma);
    let held;
    {
        let _closed = gate.close();
        held = hold(harness, [a], 0);
        assert_eq!(newest_text(harness, a), ready_text(one, "one"), "current again");
        let resolved = failure_of(harness.catalog().resolve(&set_of([a])));
        let message = "`resolve` answers the failure of a dependency the set lacks";
        assert_eq!(resolved, exhausted(c, gamma), "{message}");
        let waits = is_pending(&pinned(harness, held));
        assert!(waits, "a hold is pending while its own load of a dependency is in flight");
    }
    settle_whole(harness);
    let table = pinned(harness, held).ready().expect("the dependency is published");
    assert_eq!(table.table(), &table_of([(a, one), (c, gamma)]));
    release(harness, held);
}

/// Case 2.
fn the_retrys_own_failure<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let [a, c] = assets("own/2");
    let (one, versions) = named_again(harness, a, &[(c, text("gamma"))]);
    let gamma = versions[0];
    room(harness, 0);
    let first = hold(harness, [a], 0);
    settle_whole(harness);
    assert_eq!(newest_text(harness, a), ready_text(one, "one"), "current again");
    let resolved = failure_of(harness.catalog().resolve(&set_of([a])));
    assert_eq!(resolved, exhausted(c, gamma), "`resolve` answers the refusal of the hold's step");
    assert_eq!(failure_of(pinned(harness, first)), exhausted(c, gamma), "and so does the hold");

    harness.residency().set_budgets(Budgets::UNBOUNDED);
    let second;
    {
        let _closed = gate.close();
        second = hold(harness, [a], 0);
        let waits = is_pending(&pinned(harness, second));
        assert!(waits, "a second hold asks again for a dependency its set lacks");
        let kept = failure_of(pinned(harness, first));
        assert_eq!(kept, exhausted(c, gamma), "while the first keeps its answer");
    }
    settle_whole(harness);
    for held in [first, second] {
        let table = pinned(harness, held).ready().expect("the retry is published");
        assert_eq!(table.table(), &table_of([(a, one), (c, gamma)]));
    }
    release(harness, first);
    release(harness, second);
}

/// Case 3.
fn a_dependency_lacked_later<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let [a, c] = assets("own/3");
    let (one, two, versions) = later_current(harness, a, &[(c, text("gamma"))]);
    let gamma = versions[0];
    refuse(harness, c, gamma);
    let held = hold(harness, [a], 0);
    settle_whole(harness);
    let table = pinned(harness, held).ready().expect("the later version is current");
    assert_eq!(table.table(), &table_of([(a, two)]));
    {
        let _closed = gate.close();
        // A store that reloads what a hold follows makes the first version current at the
        // withdrawal, and one that does not at the request.
        let before = generation(harness);
        harness.withdraw(a, two);
        harness.catalog().request_newest(a, PRIORITY);
        assert!(generation(harness) > before, "the first version is current again");
        let resolved = failure_of(harness.catalog().resolve(&set_of([a])));
        assert_eq!(resolved, exhausted(c, gamma), "`resolve` answers the earlier refusal");
        let message = "a load in flight for an asset the set comes to lack is the hold's own";
        assert!(is_pending(&pinned(harness, held)), "{message}");
    }
    settle_whole(harness);
    let table = pinned(harness, held).ready().expect("the dependency is published");
    assert_eq!(table.table(), &table_of([(a, one), (c, gamma)]));
    release(harness, held);
}

/// Case 4.
fn the_order_of_a_holds_step<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let [a, c, d, e] = assets("own/4");
    let epsilon = offer(harness, e, text("ee"));
    let declared = [(c, text_with("cc", [e])), (d, text("dd"))];
    let (one, versions) = named_again(harness, a, &declared);
    let (gamma, delta) = (versions[0], versions[1]);
    harness.residency().unload(e, epsilon);
    room(harness, 0);
    let first = hold(harness, [a], 0);
    settle_whole(harness);
    assert_eq!(newest_text(harness, a), ready_text(one, "one"), "current again");
    assert_eq!(failure_of(pinned(harness, first)), exhausted(c, gamma), "both are refused");

    // Room for any two of the three loads.
    room(harness, 4);
    let second;
    {
        let _closed = gate.close();
        let refused = stats(harness).refused_resident;
        second = hold(harness, [a], 0);
        assert_eq!(stats(harness).refused_resident, refused + 1, "two of the three fit");
    }
    settle_whole(harness);
    let message = "a hold's step asks for each dependency whole before the next";
    assert_eq!(newest_text(harness, c), ready_text(gamma, "cc"), "{message}");
    assert_eq!(newest_text(harness, e), ready_text(epsilon, "ee"), "{message}");
    assert_eq!(failure_of(pinned(harness, second)), exhausted(d, delta));
    release(harness, first);
    release(harness, second);
}

/// Brings `c` to where its first version, which declares `d`, is current again without
/// it, `d`'s load refused, and nothing is in flight for `d`: the start of cases 5, 8 and
/// 10. Returns the two versions.
fn current_without<H: ResidencyHarness>(
    harness: &H,
    c: AssetId,
    d: AssetId,
) -> (AssetVersion, AssetVersion) {
    let (one, versions) = named_again(harness, c, &[(d, text("delta"))]);
    current_again_refused(harness, &[c]);
    assert_eq!(newest_text(harness, c), ready_text(one, "one"), "current again");
    assert_eq!(failure_of(harness.catalog().newest(d)), exhausted(d, versions[0]));
    (one, versions[0])
}

/// Case 5.
fn an_asset_behind_a_dependency_that_is_current<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let [a, c, d] = assets("own/5");
    let (one, delta) = current_without(harness, c, d);
    let alpha = offer(harness, a, art(5, [c]));
    let held;
    {
        let _closed = gate.close();
        let charged = stats(harness).charged_bytes;
        held = hold(harness, [a], 0);
        let published = harness.catalog().newest(a).ready().map(|handle| handle.version());
        assert_eq!(published, Some(alpha), "A is published in the hold's step");
        let asked = stats(harness).charged_bytes > charged;
        assert!(asked, "the step's end asks for what the set came to lack");
        let resolved = failure_of(harness.catalog().resolve(&set_of([a])));
        assert_eq!(resolved, exhausted(d, delta), "the set lacks D, refused before");
        let waits = is_pending(&pinned(harness, held));
        assert!(waits, "the load the step's end accepts is the hold's own");
    }
    settle_whole(harness);
    let message = "the step's end asks for what the set came to lack";
    let table = pinned(harness, held).ready().expect(message);
    assert_eq!(table.table(), &table_of([(a, alpha), (c, one), (d, delta)]));
    release(harness, held);

    // Its retry.
    let [a, c, d] = assets("own/5/retry");
    let (one, delta) = current_without(harness, c, d);
    let cooked = text_with("alpha", [c]);
    room(harness, cooked.bytes.len() as u64);
    let alpha = offer(harness, a, cooked);
    let refused = stats(harness).refused_resident;
    let first = hold(harness, [a], 0);
    settle_whole(harness);
    let now = stats(harness).refused_resident;
    assert_eq!(now, refused + 1, "the step's end asks for what the set came to lack, refused");
    assert_eq!(failure_of(pinned(harness, first)), exhausted(d, delta));
    release(harness, first);
    harness.residency().set_budgets(Budgets::UNBOUNDED);
    let second = hold(harness, [a], 0);
    settle_whole(harness);
    let table = pinned(harness, second).ready().expect("and asks again for a second hold");
    assert_eq!(table.table(), &table_of([(a, alpha), (c, one), (d, delta)]));
    release(harness, second);
}

/// Case 6.
fn room_for_one<H: ResidencyHarness>(harness: &H, _gate: &Gate) {
    let [a, c, d] = assets("own/6");
    let (one, versions) = named_again(harness, a, &[(c, text("cc")), (d, text("dd"))]);
    let (gamma, delta) = (versions[0], versions[1]);
    room(harness, 2);
    let held = hold(harness, [a], 0);
    settle_whole(harness);
    assert_eq!(newest_text(harness, a), ready_text(one, "one"), "current again");
    let message = "a call asks for a version's dependencies lowest first";
    assert_eq!(newest_text(harness, c), ready_text(gamma, "cc"), "{message}");
    assert_eq!(failure_of(pinned(harness, held)), exhausted(d, delta));
    release(harness, held);

    // A version whose load the step accepts.
    let [a, c, d] = assets("own/6/accepted");
    let gamma = offer(harness, c, text("cc"));
    let delta = offer(harness, d, text("dd"));
    let cooked = text_with("one", [c, d]);
    room(harness, cooked.bytes.len() as u64 + 2);
    let one = offer(harness, a, cooked);
    let held = hold(harness, [a], 0);
    settle_whole(harness);
    let own = Some(failed(a, Some(one), ErrorKind::ResourceExhausted));
    assert_eq!(failure_of(pinned(harness, held)), own, "the hold answers A's own failure");
    assert_eq!(failure_of(harness.catalog().get(c, gamma)), None, "{message}");
    assert_eq!(failure_of(harness.catalog().get(d, delta)), exhausted(d, delta), "{message}");
    release(harness, held);
}

/// Case 7.
fn one_order_over_the_holds<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let [a, b, c, e, d, f, g] = assets("own/7");
    let (_, delta) = named_again(harness, c, &[(d, text("dd"))]);
    let (f_one, epsilon) = named_again(harness, f, &[(e, text("ee"))]);
    let (delta, epsilon) = (delta[0], epsilon[0]);
    current_again_refused(harness, &[c, f]);
    assert_eq!(failure_of(harness.catalog().newest(d)), exhausted(d, delta));
    assert_eq!(failure_of(harness.catalog().newest(e)), exhausted(e, epsilon));
    let gee = offer(harness, g, text("gg"));
    offer(harness, a, art(1, [c, g]));
    let beta = offer(harness, b, art(2, [f, g]));
    room(harness, 4);
    let refused = stats(harness).refused_resident;
    let (first, second);
    {
        let _closed = gate.close();
        first = hold(harness, [a], 0);
        second = hold(harness, [b], 0);
    }
    settle_whole(harness);
    assert_eq!(stats(harness).refused_resident, refused + 1, "room for two of the three");
    let message = "the step's end takes the lowest first, whichever hold lacks it";
    let table = pinned(harness, second).ready().expect(message);
    assert_eq!(table.table(), &table_of([(b, beta), (e, epsilon), (f, f_one), (g, gee)]));
    assert_eq!(failure_of(pinned(harness, first)), exhausted(d, delta));
    release(harness, first);
    release(harness, second);
}

/// Case 8.
fn a_second_hold<H: ResidencyHarness>(harness: &H, _gate: &Gate) {
    let [a, b, c, d] = assets("own/8");
    let (one, delta) = current_without(harness, c, d);
    let cooked = text_with("alpha", [c]);
    room(harness, cooked.bytes.len() as u64);
    let alpha = offer(harness, a, cooked);
    let first = hold(harness, [a], 0);
    settle_whole(harness);
    assert_eq!(failure_of(pinned(harness, first)), exhausted(d, delta));
    harness.residency().set_budgets(Budgets::UNBOUNDED);
    let beta = offer(harness, b, text_with("beta", [c]));
    let second = hold(harness, [b], 0);
    settle_whole(harness);
    let message = "a hold's set comes to lack an asset whatever another hold's lacked";
    let table = pinned(harness, second).ready().expect(message);
    assert_eq!(table.table(), &table_of([(b, beta), (c, one), (d, delta)]));
    let table = pinned(harness, first).ready().expect("and the first hold has it too");
    assert_eq!(table.table(), &table_of([(a, alpha), (c, one), (d, delta)]));
    release(harness, first);
    release(harness, second);
}

/// Case 9.
fn a_second_look<H: ResidencyHarness>(harness: &H, _gate: &Gate) {
    let [a, b, c, d, e] = assets("own/9");
    let unnamed = |id| Some(failed(id, None, ErrorKind::NotFound));
    let (c_one, versions) = named_again(harness, c, &[(d, text("d one"))]);
    harness.withdraw(d, versions[0]);
    let (b_one, versions) = named_again(harness, b, &[(e, text("e one"))]);
    harness.withdraw(e, versions[0]);
    let current = hold(harness, [b, c], 0);
    settle_whole(harness);
    release(harness, current);
    assert_eq!(failure_of(harness.catalog().newest(d)), unnamed(d), "the index names no D");
    assert_eq!(failure_of(harness.catalog().newest(e)), unnamed(e), "the index names no E");
    let delta = offer(harness, d, art(7, [b]));
    let epsilon = offer(harness, e, text("ee"));
    let alpha = offer(harness, a, text_with("alpha", [c]));
    let held = hold(harness, [a], 0);
    settle_whole(harness);
    let message = "the step's end looks again after what its asks published";
    let table = pinned(harness, held).ready().expect(message);
    let expected = [(a, alpha), (b, b_one), (c, c_one), (d, delta), (e, epsilon)];
    assert_eq!(table.table(), &table_of(expected));
    release(harness, held);
}

/// Case 10.
fn a_failure_of_another_version<H: ResidencyHarness>(harness: &H, _gate: &Gate) {
    let [a, c, d] = assets("own/10");
    let other = offer(harness, d, CookedAsset::new::<Text>(vec![0xFF, 0xFE], [a]));
    let (one, delta) = current_without(harness, c, d);
    let alpha = offer(harness, a, text_with("alpha", [c]));
    harness.catalog().request(d, other, PRIORITY);
    let held = hold(harness, [a], 0);
    settle_whole(harness);
    let invalid = Some(failed(d, Some(other), ErrorKind::InvalidData));
    assert_eq!(failure_of(harness.catalog().get(d, other)), invalid, "the other version failed");
    let message = "the step's end passes over no asset for another version's failure";
    let table = pinned(harness, held).ready().expect(message);
    assert_eq!(table.table(), &table_of([(a, alpha), (c, one), (d, delta)]));
    release(harness, held);
}

/// Case 11.
fn a_holds_step_before_the_steps_end<H: ResidencyHarness>(harness: &H, _gate: &Gate) {
    let [a, b, c, e, d, f, x] = assets("own/11");
    let (_, delta) = named_again(harness, c, &[(d, text("dd"))]);
    let (_, epsilon) = named_again(harness, f, &[(e, text("ee"))]);
    let (delta, epsilon) = (delta[0], epsilon[0]);
    current_again_refused(harness, &[c, f]);

    // B's one version is published in the step that accepts its load, once F and X are
    // current; X's load is refused in the first hold's step, so B fails with it.
    let chi = offer(harness, x, text("xx"));
    let beta = offer(harness, b, art(11, [f, x]));
    room(harness, 0);
    let first = hold(harness, [b], 0);
    settle_whole(harness);
    assert!(matches!(pinned(harness, first), Readiness::Failed(_)), "B failed with X");
    harness.residency().set_budgets(Budgets::UNBOUNDED);
    harness.catalog().request_newest(x, PRIORITY);
    settle_whole(harness);
    assert_eq!(newest_text(harness, x), ready_text(chi, "xx"), "X is current");
    assert!(matches!(harness.catalog().newest(b), Readiness::Failed(_)), "B is not retried");
    assert_eq!(failure_of(harness.catalog().newest(e)), exhausted(e, epsilon));

    let cooked = text_with("alpha", [b]);
    room(harness, cooked.bytes.len() as u64 + 2);
    offer(harness, a, cooked);
    let second = hold(harness, [a, c], 0);
    let made = harness.catalog().newest(b).ready().map(|handle| handle.version());
    assert_eq!(made, Some(beta), "made current by A's ask");
    settle_whole(harness);
    let message = "a hold's step asks for what its set lacks before the step's end asks";
    assert_eq!(newest_text(harness, d), ready_text(delta, "dd"), "{message}");
    assert_eq!(failure_of(pinned(harness, first)), exhausted(e, epsilon));
    release(harness, first);
    release(harness, second);
}

/// Case 12.
fn an_own_load_the_set_no_longer_lacks<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let [a, c, missing] = assets("own/12");
    let (_, versions) = named_again(harness, a, &[(c, text("gamma"))]);
    let gamma = versions[0];
    let held;
    {
        let _closed = gate.close();
        held = hold(harness, [a, missing], 0);
        let waits = is_pending(&pinned(harness, held));
        assert!(waits, "a hold is pending while its own load of a dependency is in flight");
        harness.catalog().request(c, gamma, PRIORITY);
        let two = offer(harness, a, text("two"));
        harness.catalog().request_newest(a, PRIORITY);
        assert_eq!(newest_text(harness, a), ready_text(two, "two"), "current again");
        let answer = failure_of(pinned(harness, held));
        let unnamed = Some(failed(missing, None, ErrorKind::NotFound));
        assert_eq!(answer, unnamed, "a load of the hold's own masks only an asset the set lacks");
        harness.residency().unload(c, gamma);
    }
    settle_whole(harness);
    release(harness, held);
}

/// Case 13.
fn a_renamed_load_a_claim_keeps_going<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let [a] = assets("own/13");
    let one = offer(harness, a, text("bravo"));
    refuse(harness, a, one);
    room(harness, 5);
    let held;
    let two;
    {
        let _closed = gate.close();
        held = hold(harness, [a], 0);
        assert!(is_pending(&pinned(harness, held)), "a hold is pending while its retry loads");
        harness.catalog().request(a, one, PRIORITY);
        two = offer(harness, a, text("bravo two"));
        let answer = failure_of(pinned(harness, held));
        assert_eq!(answer, exhausted(a, two), "a renamed load is the hold's own no more");
    }
    settle_whole(harness);
    assert_eq!(failure_of(pinned(harness, held)), exhausted(a, two), "and its end changes nothing");
    release(harness, held);
}

fn an_accepted_load_is_charged_before_it_ends<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let a = offer(harness, A, text("alpha"));
    let b = offer(harness, B, text("bravo"));
    resident(harness, 5);
    {
        let _closed = gate.close();
        // A is accepted and charged, and cannot end; B would take the charge to ten. The
        // order of the calls decides which is refused, whatever their priorities.
        harness.catalog().request_newest(A, LoadPriority(0));
        let before = generation(harness);
        harness.catalog().request_newest(B, LoadPriority(9));
        assert!(generation(harness) > before, "a refusal moves the generation");
        let now = stats(harness);
        assert_eq!((now.charged_bytes, now.resident_bytes, now.refused_resident), (5, 0, 1));
        let refused = failure_of(harness.catalog().newest(B));
        assert_eq!(refused, exhausted(B, b), "refused in the step of the call that asked");
    }
    harness.settle();
    assert_eq!(newest_text(harness, A), ready_text(a, "alpha"));
    assert_eq!(failure_of(harness.catalog().newest(B)), exhausted(B, b));
    assert_eq!(gate.entered(), ["alpha"]);
    let now = stats(harness);
    assert_eq!((now.refused_resident, now.charged_bytes, now.charged_peak), (1, 5, 5));
}

fn a_hold_accepts_its_members_in_ascending_order<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let a = offer(harness, A, text("alpha"));
    let b = offer(harness, B, text("bravo"));
    resident(harness, 5);
    // Either fits alone and not both: the member accepted first is charged, the other
    // refused, so the refusal shows which the hold took first.
    let ((first, first_version), (second, second_version)) =
        if A < B { ((A, a), (B, b)) } else { ((B, b), (A, a)) };
    let held = hold(harness, [B, A], 0);
    harness.settle();
    assert!(harness.catalog().get(first, first_version).ready().is_some(), "the lower is taken");
    assert_eq!(failure_of(harness.catalog().newest(second)), exhausted(second, second_version));
    assert_eq!(failure_of(pinned(harness, held)), exhausted(second, second_version));
    let now = stats(harness);
    assert_eq!((now.refused_resident, now.charged_bytes), (1, 5));
    assert_eq!(gate.entered().len(), 1);
    release(harness, held);
}

fn a_load_larger_than_the_window_is_refused<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let a = offer(harness, A, text("alpha"));
    let b = offer(harness, B, text("bravo bravo"));
    window(harness, 5);
    let before = generation(harness);
    let held;
    {
        // A's load cannot end, so only the refusal can have moved the generation.
        let _closed = gate.close();
        held = hold(harness, [A, B], 0);
        assert!(generation(harness) > before, "refused in the step that accepted it");
    }
    harness.settle();
    assert_eq!(newest_text(harness, A), ready_text(a, "alpha"), "a load of the window's size fits");
    assert_eq!(failure_of(harness.catalog().newest(B)), exhausted(B, b), "one past it never could");
    assert_eq!(gate.entered(), ["alpha"]);
    let now = stats(harness);
    assert_eq!((now.refused_in_flight, now.refused_resident), (1, 0));
    assert_eq!((now.in_flight_peak, now.in_flight_bytes, now.charged_bytes), (5, 0, 5));

    // Past both limits the memory budget refuses, and the refusal counts once.
    let memory = MemoryBudget { resident_bytes: 12 };
    harness.residency().set_budgets(Budgets { memory, io: IoBudget { in_flight_bytes: 5 } });
    let both = hold(harness, [B], 0);
    harness.settle();
    let now = stats(harness);
    assert_eq!(
        (now.refused_resident, now.refused_in_flight),
        (1, 1),
        "the memory budget refuses, once"
    );

    harness.residency().set_budgets(Budgets::UNBOUNDED);
    let again = hold(harness, [B], 0);
    harness.settle();
    assert_eq!(newest_text(harness, B), ready_text(b, "bravo bravo"));
    for held in [held, both, again] {
        release(harness, held);
    }
}

fn a_smaller_window_refuses_what_can_no_longer_start<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    let a = offer(harness, A, text("alpha"));
    let b = offer(harness, B, text("bravo bravo"));
    window(harness, 11);
    {
        let _closed = gate.close();
        harness.catalog().request_newest(A, LoadPriority(9));
        let held = hold(harness, [B], 0);
        assert!(is_pending(&harness.catalog().newest(B)), "it fits the window, and waits");
        // Eleven bytes can never start in a window of five.
        let before = generation(harness);
        window(harness, 5);
        assert!(generation(harness) > before, "the budget's step records the refusal");
        assert_eq!(failure_of(harness.catalog().newest(B)), exhausted(B, b));
        assert_eq!(failure_of(pinned(harness, held)), exhausted(B, b));
        let now = stats(harness);
        assert_eq!((now.refused_in_flight, now.cancelled, now.charged_bytes), (1, 0, 5));
    }
    harness.settle();
    assert_eq!(newest_text(harness, A), ready_text(a, "alpha"), "what had started is not stopped");
    assert_eq!(gate.entered(), ["alpha"]);
}

/// The milestone 3 plan, decision 5.11.
fn a_kind_without_a_loader_is_published_from_the_index<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    let c = offer(harness, C, text("gamma"));
    let art = CookedAsset { header: CookedHeader::new(Art::KIND, 7, [C]), bytes: vec![1, 2, 3] };
    let b = offer(harness, B, art);
    let a = offer(harness, A, text_with("alpha", [B]));
    // Content that does not hash to its version, and a cooked format no loader would
    // read: neither is looked at, since nothing of the version is read.
    let damaged = CookedAsset { header: CookedHeader::new(Art::KIND, 99, []), bytes: vec![9; 64] };
    let claimed = text("another version").version();
    harness.provide(D, claimed, damaged);

    let held = hold(harness, [A, D], 0);
    harness.settle();
    let table = pinned(harness, held).ready().expect("a set that names art is published");
    assert_eq!(table.table(), &table_of([(A, a), (B, b), (C, c), (D, claimed)]));
    assert_eq!(harness.catalog().resolve(&set_of([A, D])).ready().as_ref(), Some(table.table()));

    let indexed = harness.catalog().get(B, b).ready().expect("published from the index");
    assert!(indexed.is_index_only());
    assert_eq!((indexed.id(), indexed.version(), indexed.kind()), (B, b, Art::KIND));
    let newest = harness.catalog().newest(D).ready().expect("current like any version");
    assert!(newest.is_index_only() && newest.version() == claimed);
    let loaded = harness.catalog().get(A, a).ready().expect("a dependant with a loader loads");
    assert!(!loaded.is_index_only());

    // A read of it fails where it is made: no loader for its own kind, the wrong kind
    // for another.
    let unread = Some(failed(B, Some(b), ErrorKind::Unsupported));
    assert_eq!(failure_of(harness.catalog().get_typed(AssetRef::<Art>::new(B), b)), unread);
    assert_eq!(failure_of(harness.catalog().newest_typed(AssetRef::<Art>::new(B))), unread);
    assert_eq!(table.get(AssetRef::<Art>::new(B)).err(), unread);
    let wrong = Some(failed(B, Some(b), ErrorKind::InvalidData));
    assert_eq!(failure_of(harness.catalog().get_typed(AssetRef::<Text>::new(B), b)), wrong);

    let mut read = gate.entered();
    read.sort();
    assert_eq!(read, ["alpha", "gamma"]);
    let now = stats(harness);
    assert_eq!(
        (now.resident_bytes, now.charged_peak),
        (10, 10),
        "index-only versions weigh nothing"
    );

    release(harness, held);
    assert!(is_pending(&harness.catalog().get(B, b)), "and are unloaded like any version");
    assert_eq!(stats(harness).unloaded, 4);
}

/// Retirement, as far as it shows through the traits.
fn a_withdrawn_version_stays_while_kept<H: ResidencyHarness>(harness: &H, gate: &Gate) {
    let one = offer(harness, A, text("one"));
    let two = offer(harness, A, text("two"));
    let held = hold(harness, [A], 0);
    harness.settle();
    assert_eq!(newest_text(harness, A), ready_text(two, "two"));

    let before = generation(harness);
    {
        // A store that reloads by itself starts on the version behind; it cannot end here.
        let _closed = gate.close();
        harness.withdraw(A, two);
        let now = generation(harness);
        assert_eq!(now, before, "a change of the index changes no answer by itself");
        assert_eq!(text_at(harness, A, two), Readiness::Ready("two".into()), "kept, so resident");
        assert!(pinned(harness, held).ready().is_some());
    }

    // The index names the version behind it now; a second hold asks for that.
    let second = hold(harness, [A], 0);
    harness.settle();
    assert_eq!(newest_text(harness, A), ready_text(one, "one"));
    assert!(is_pending(&harness.catalog().get(A, two)), "no longer current, so no longer held");

    // Unloaded and in no source: an exact request finds nothing to load.
    harness.catalog().request(A, two, PRIORITY);
    harness.settle();
    let gone = Some(failed(A, Some(two), ErrorKind::NotFound));
    assert_eq!(failure_of(harness.catalog().get(A, two)), gone);

    harness.withdraw(A, one);
    harness.settle();
    assert_eq!(newest_text(harness, A), ready_text(one, "one"), "named by nothing, and kept");
    harness.catalog().request_newest(A, PRIORITY);
    harness.settle();
    assert_eq!(newest_text(harness, A), ready_text(one, "one"), "a current version answers first");
    release(harness, held);
    release(harness, second);
    let unnamed = Some(failed(A, None, ErrorKind::NotFound));
    assert_eq!(failure_of(harness.catalog().newest(A)), unnamed, "the index names none");
}

/// A withdrawal that leaves the index naming no version of an asset renames a hold's load
/// of it, and the renaming rule decides, not the rule a store may have for a load that
/// nothing but a claim wanted: the load is cancelled, and the hold is asked for again as
/// `request_newest` asks, which records the failure of an asset the index does not name.
fn a_withdrawn_load_a_hold_wanted_is_asked_for_again<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    offer(harness, A, text("alpha"));
    let one = offer(harness, B, text("b one"));
    window(harness, 5);
    let start = generation(harness);
    let held;
    {
        let _closed = gate.close();
        // B's load waits behind A's, which cannot end, and only the hold wants it. Then
        // the index names no version of B.
        harness.catalog().request_newest(A, LoadPriority(9));
        held = hold(harness, [B], 0);
        harness.withdraw(B, one);
    }
    harness.settle();
    let unnamed = Some(failed(B, None, ErrorKind::NotFound));
    assert_eq!(failure_of(pinned(harness, held)), unnamed, "the hold was asked for again");
    assert_eq!(failure_of(harness.catalog().newest(B)), unnamed, "and its failure recorded");
    assert!(generation(harness) > start, "which moves the generation");
    assert!(is_pending(&harness.catalog().get(B, one)), "the cancelled load records nothing");
    assert_eq!(gate.entered(), ["alpha"], "and never started");
    let now = stats(harness);
    assert_eq!((now.cancelled, now.resident_bytes, now.charged_bytes), (1, 5, 5));
    release(harness, held);
}

/// A withdrawal that leaves the index naming no version of an asset that only a claim
/// asked for renames its load, which the claim keeps going: the asset answers `newest`
/// with `NotFound` from that step, as `request_newest` would record, and nothing is
/// cancelled. What the load's end records is not looked at (see
/// [`ResidencyHarness::withdraw`]); the newest answer stays the failure whatever it is.
fn a_withdrawn_load_only_a_claim_wanted_runs_on_unnamed<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    offer(harness, A, text("alpha"));
    let one = offer(harness, B, text("b one"));
    window(harness, 5);
    let unnamed = Some(failed(B, None, ErrorKind::NotFound));
    {
        let _closed = gate.close();
        // B's load waits behind A's, which cannot end, and only its claim wants it.
        harness.catalog().request_newest(A, LoadPriority(9));
        harness.catalog().request_newest(B, PRIORITY);
        let before = generation(harness);
        harness.withdraw(B, one);
        let answer = failure_of(harness.catalog().newest(B));
        assert_eq!(answer, unnamed, "an asset named by no source answers NotFound");
        assert!(generation(harness) > before, "recorded in the step of the withdrawal");
        assert_eq!(stats(harness).cancelled, 0, "the claim keeps its load going");
    }
    harness.settle();
    assert_eq!(failure_of(harness.catalog().newest(B)), unnamed, "and no end changes it");
    assert_eq!(stats(harness).cancelled, 0);
}

/// A resident version that is not current keeps nothing it declares, so its dependency
/// can be unloaded meanwhile. A `request_newest` that makes it current again asks for
/// that dependency again: `resolve` is `Pending` until the dependency is current, never a
/// table without it, and then `Ready` with both.
fn a_version_current_again_asks_for_its_dependencies<H: ResidencyHarness>(
    harness: &H,
    gate: &Gate,
) {
    let c = offer(harness, C, text("gamma"));
    let one = offer(harness, A, text_with("one", [C]));
    harness.catalog().request_newest(A, PRIORITY);
    harness.settle();
    let two = offer(harness, A, text("two"));
    harness.catalog().request_newest(A, PRIORITY);
    harness.settle();
    assert_eq!(newest_text(harness, A), ready_text(two, "two"));

    // A's first version stays, claimed, and keeps nothing: C goes with its claim.
    harness.residency().unload(C, c);
    assert!(is_pending(&harness.catalog().get(C, c)), "nothing keeps the dependency");
    assert_eq!(text_at(harness, A, one), Readiness::Ready("one".into()), "claimed, so resident");
    {
        let _closed = gate.close();
        harness.withdraw(A, two);
        harness.catalog().request_newest(A, PRIORITY);
        assert_eq!(newest_text(harness, A), ready_text(one, "one"), "current again");
        let set = set_of([A]);
        assert!(is_pending(&harness.catalog().resolve(&set)), "its dependency is pending");
    }
    harness.settle();
    let table = harness.catalog().resolve(&set_of([A])).ready();
    assert_eq!(table, Some(table_of([(A, one), (C, c)])), "the dependency is current again");
}
