//! Residency: what keeps a published version in a store, what lets it go, and the budgets
//! a store applies (the milestone 3 plan, decisions 5.11 and 5.14; D173).
//!
//! `README.md`, "Residency", is the full statement. The trait is declared beside
//! [`AssetCatalog`] and not as new methods of it, so that a store written against the two
//! earlier traits builds unchanged and unloads nothing.

use core::num::NonZeroU64;

use lactose_core::Result;

use crate::budget::{Budgets, LoadPriority};
use crate::handle::PinnedTable;
use crate::id::AssetId;
use crate::store::{AssetCatalog, Readiness};
use crate::version::{AssetSet, AssetVersion, VersionTable};

/// One hold on a store: the name [`AssetResidency::hold`] or
/// [`AssetResidency::hold_table`] gives for what it took.
///
/// A store assigns it and never gives the same one twice in its life. It means something
/// to that store alone and to this process alone: it is never written to a save, a
/// journal or the wire, and it never enters the determinism boundary, where a region is
/// named by its `RegionId` and a reference by a `StableKey`. Its order is the order of
/// its bits and nothing more; a caller keys its own map by region and stores this as the
/// value.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct HoldId(NonZeroU64);

impl HoldId {
    /// The hold with these bits, or `None` for zero, which names no hold. For a store,
    /// which numbers its holds; a caller only keeps what [`AssetResidency::hold`] or
    /// [`AssetResidency::hold_table`] gave it.
    #[must_use]
    pub const fn from_bits(bits: u64) -> Option<Self> {
        match NonZeroU64::new(bits) {
            Some(bits) => Some(Self(bits)),
            None => None,
        }
    }

    /// The bits, for a log line or a span.
    #[must_use]
    pub const fn to_bits(self) -> u64 {
        self.0.get()
    }
}

/// What a store charges, has refused and has let go, as one consistent reading.
///
/// Five fields are gauges, which rise and fall with the store's state: `resident_bytes`,
/// `charged_bytes`, `in_flight_bytes`, `holds` and `left_running`. The three peaks are the
/// highest values their gauges have had, and the five counts are of the store's whole life;
/// neither ever falls. The sizes are those of `README.md`, "What a store charges": cooked bytes as a
/// loader is handed them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct ResidencyStats {
    /// The sizes of the resident versions, summed.
    pub resident_bytes: u64,
    /// What [`MemoryBudget`](crate::MemoryBudget) is compared with: `resident_bytes` and
    /// the sizes of the accepted loads that have not ended.
    pub charged_bytes: u64,
    /// The highest `charged_bytes` so far.
    pub charged_peak: u64,
    /// What [`IoBudget`](crate::IoBudget) is compared with: the sizes of the loads in the
    /// window.
    pub in_flight_bytes: u64,
    /// The highest `in_flight_bytes` so far.
    pub in_flight_peak: u64,
    /// Live holds, on a set and on a table alike: taken and not released. A gauge, which
    /// a release lowers.
    pub holds: u64,
    /// Loads the memory budget refused.
    pub refused_resident: u64,
    /// Loads the IO budget refused: each larger than the whole window.
    pub refused_in_flight: u64,
    /// Loads cancelled: accepted, and ended with nothing published and nothing recorded.
    pub cancelled: u64,
    /// Versions unloaded.
    pub unloaded: u64,
    /// Loads started: each time one took its place in the window, a load that reads again
    /// from another source counted again.
    pub started: u64,
    /// Started loads that are over while the store's work on them is not: cancelled, or
    /// failed for a dependency, with a task that has not ended. No budget counts one. A
    /// gauge, which the end of such a task lowers; zero in a store that loads where it is
    /// asked and has no task.
    pub left_running: u64,
    /// The highest `left_running` so far.
    pub left_running_peak: u64,
}

/// The part of a store that decides how long a published version stays: holds, unloading,
/// cancelling, and the budgets.
///
/// A store that implements it is still an [`AssetCatalog`] and a
/// [`PublishedAssets`](crate::PublishedAssets), and a `&dyn AssetResidency` coerces to
/// either. It is given to the code that drives streaming, outside the determinism
/// boundary; a boundary world still receives `dyn PublishedAssets` alone.
///
/// # What keeps a version resident
///
/// A published version is **resident** while a store answers
/// [`PublishedAssets::get`](crate::PublishedAssets::get) with it. Three things keep it so:
///
/// 1. A **standing claim**. Every [`PublishedAssets::request`](crate::PublishedAssets::request)
///    and [`AssetCatalog::request_newest`] places one: on the version it names (for the
///    newest, the version the index names at the call), whether the call starts a load or
///    finds the version resident; on every dependency's version a load accepted for it
///    brings in; and on every version the store later loads by itself for an asset such a
///    request follows. A standing claim lasts for the store's life or until
///    [`AssetResidency::unload`] names its version. So a store nobody calls `unload` on
///    keeps everything its requests loaded, as a store without this trait does.
/// 2. A **live hold**. One on a set ([`AssetResidency::hold`]) keeps the current version
///    of each member of its set. One on a table ([`AssetResidency::hold_table`]) keeps
///    each version its table names, current or not.
/// 3. A **dependant**: a kept version that is resident and current, and a wanted load in
///    flight, each keep the current version of every dependency they declare.
///
/// Keeping starts from claims and holds alone. Versions that keep only one another, as a
/// cycle that later versions of two assets can form, are kept by nothing.
///
/// A version that nothing keeps is **unloaded** in the step that ends its last keeping:
/// `get` of it is `Pending`, as for a version nobody requested; if it was its asset's
/// current version the asset has none, and [`AssetCatalog::newest`] answers as it does for
/// such an asset, `Pending` unless its rule gives a failure; the generation moves in that
/// step, and the version counts in [`ResidencyStats::unloaded`]. Recorded failures are
/// untouched, and so are `get` of every other version and `newest` of every other asset.
/// Asking for it again loads it again.
///
/// A handle is not a keeper. An [`AssetHandle`](crate::AssetHandle), an
/// [`UntypedHandle`](crate::UntypedHandle) and a [`PinnedTable`] keep the content they
/// refer to alive and unchanged for as long as they exist, whatever the store unloads;
/// they do not keep the store answering for it. And the store keeps nothing of a version
/// it has unloaded: once the call that made the step has returned, the content lives
/// exactly as long as the handles and tables that refer to it and is dropped with the last
/// of them.
///
/// A load in flight is **wanted** while a standing claim is on its version, while it is
/// the load of the version the index names for a member of a live hold, while it is the
/// load of a version a live hold's table names, or while a wanted load or a kept resident
/// current version declares its asset and it is the load of the version the index names
/// for that asset. Wanting, like keeping, starts from claims and
/// holds alone. A load that nothing wants is **cancelled** in the step that ends its last
/// wanting: if the store has not started it, it never starts, so nothing of it is read and
/// its loader never runs; one already started may run to the end of its loader's call, and
/// its result is dropped. Either way it publishes nothing and records nothing, the answers
/// for its version stay what they were before it was accepted, the generation does not
/// move, what it charged is given back in that step, and it counts in
/// [`ResidencyStats::cancelled`].
///
/// A change of the store's index ends wanting as well. Once the index names another
/// version of an asset, a load of it is no longer wanted as the load of the version the
/// index names, for a member of a live hold or for a dependency of a wanted load or a kept
/// version, and a load that was wanted only so is cancelled in the step that renames it.
/// In that step, for each live hold and each wanted load or kept version that so wanted a
/// load of the asset, the store asks for the asset again, as
/// [`AssetCatalog::request_newest`] does at that load's priority, and places no standing
/// claim: it accepts the load of the newly named version, wanted on the same terms as the
/// old one, or makes that version current if it is published, or records the failure
/// `request_newest` records if the index names no version and the asset has no current
/// version. A load a claim also wants is not cancelled and goes on, and the store asks
/// again all the same. So a hold whose load was renamed still ends in a move of the
/// generation, and a dependant that waited for the renamed load waits for its replacement
/// instead. A hold on a table is outside this paragraph: it wants the load of each version
/// its table names whatever the index comes to name, and nothing is asked for again on
/// its account.
///
/// A store that implements this trait **accepts** a load in the step of the call that asks
/// for it, a dependency's in the step that accepts its dependant's: that step is where
/// both budgets are applied, where the load is charged or refused, and where it joins the
/// loads that wait to start. A load **ends** when it is published, fails, is refused or
/// is cancelled, and every accepted load ends: no setting of the budgets leaves one
/// waiting for ever.
///
/// A set **reaches** its members, and every dependency that the current version of an
/// asset it reaches declares. It **lacks** each asset it reaches that has no current
/// version: a member until a version of it is current, and a dependency where a version
/// was made current without it, as a version that stayed resident by a claim while
/// another was current can be once its dependency was unloaded (amended with D175;
/// `README.md`, "Residency", *What a set reaches*).
///
/// # Calls and threads
///
/// Every method may be called from any thread, and none waits for IO, for a load or for a
/// loader. [`AssetResidency::pinned`] and [`AssetResidency::stats`] are lookups, with the
/// rule every lookup has (`README.md`, "Lookups and steps"): each answers from one
/// published state, the state after some whole step, and waits behind no step. The other
/// five are steps: each is atomic with respect to every method of the three traits, may
/// wait behind another step, and is setup and teardown in the sense of architecture
/// section 3, never the work of a system or of a frame-critical job.
pub trait AssetResidency: AssetCatalog {
    /// Takes a hold on `set` and returns its name.
    ///
    /// In one step it does for every member, in ascending [`AssetId`] order, what
    /// [`AssetCatalog::request_newest`] does at `priority`, the recording of a failure for
    /// a member the index does not name included, except that it places no standing
    /// claim: what it loads is kept by the hold, and wanted by it, as the trait states. A
    /// hold on an empty set keeps nothing and is still a hold. Taking a hold never fails:
    /// what cannot be loaded is a failure value in the answers.
    ///
    /// In the same step it then does the same for each dependency the set lacks, the lowest
    /// [`AssetId`] first, until the set lacks none the step has not asked for (amended with
    /// D175): a member the step found current, or made current, may be current without a
    /// dependency. Each of those asks is made whole before the next is chosen: what
    /// `request_newest` of the asset asks for in turn, its own dependencies among them,
    /// comes before the step looks again at what the set lacks and takes the lowest
    /// dependency it has not asked for. Under a budget the order in which loads are
    /// accepted decides which of them is refused, so this is one order in every store. So
    /// at the end of a hold's step every asset its set lacks has a load in flight or a
    /// failure that step recorded for the version the index names for it, or for the asset
    /// where the index names none.
    ///
    /// The end of every step asks on the live holds' account (amended with D175;
    /// `README.md`, "Residency", *The ask at a step's end*). A hold's set comes to lack an
    /// asset in a step when it lacks the asset at the end of that step and did not lack it
    /// at the end of the step before; in the step that takes the hold it comes to lack
    /// every asset it lacks at that step's end. At the end of every step the store asks for
    /// each asset that a live hold's set has come to lack in that step and that has neither
    /// a load in flight as the load of the version the index names for it nor a failure
    /// that step recorded for the version the index names for it, or for the asset where
    /// the index names none. It asks as a hold's step asks for a dependency: it does what
    /// `request_newest` does, at the highest priority among the live holds whose sets lack
    /// the asset, and places no claim. It takes the lowest such `AssetId` first, whichever
    /// holds lack it, makes that ask whole, and looks again, until no such asset is left.
    /// The asks are part of the step: what one accepts is in flight at the step's end, and
    /// is the hold's own ([`AssetResidency::pinned`]). So at the end of every step, each
    /// asset a live hold's set came to lack in it has a load in flight or a failure that
    /// step recorded for the version the index names for it, or for the asset where the
    /// index names none.
    ///
    /// The hold keeps following its set. When another version of a member, or of a
    /// dependency, becomes current, the hold keeps that one and no longer the one it
    /// replaced, in the same step. Whether the store starts the load of a newly named
    /// version by itself when its index changes is the store's own, as for a request,
    /// except where the change renames a load the hold wanted, whose replacement the store
    /// asks for in that step as the trait states, whether or not a claim keeps the renamed
    /// load going; taking a second hold on the same set asks again, and
    /// retries what failed, and the first can then be released with nothing unloaded or
    /// cancelled that the second keeps or wants. The second hold answers `Pending` while
    /// what it retried is in flight, and never the failure before it
    /// ([`AssetResidency::pinned`]).
    ///
    /// That is also how a hold's priority is changed. A second hold at a higher priority
    /// raises every waiting load both want, and a release takes back what its hold
    /// raised: a waiting load is then wanted at the highest priority among those that
    /// still want it, and keeps its place among its new equals by when it was accepted.
    fn hold(&self, set: &AssetSet, priority: LoadPriority) -> HoldId;

    /// Takes a hold on `table` and returns its name: a hold on exact versions, for a
    /// caller that is given a region's table and lets the region go again, as a client is
    /// (D201; `README.md`, "Residency", *A hold on a table*).
    ///
    /// In one step it does for every entry, in ascending [`AssetId`] order, what
    /// [`PublishedAssets::request`](crate::PublishedAssets::request) of the entry does at
    /// `priority`, the retry of a version that failed and the asks for its dependencies
    /// included, except that it places no standing claim: the version each entry names
    /// is kept by the hold while the hold is live, published by this step's load or by any
    /// other, and its load is wanted by the hold, as the trait states. What a kept version
    /// or a wanted load declares is kept as any dependant's dependencies are. Taking a
    /// hold never fails: what cannot be loaded is a failure value in the answers. A hold
    /// on an empty table keeps nothing and is still a hold.
    ///
    /// The hold has no set and follows nothing, neither the assets its table names nor
    /// what their versions declare: a store that asks again for what it follows when its
    /// index changes asks for nothing on its account. Its table is the one it was given
    /// for as long as it is live. A change of the index renames none of its entries' loads
    /// and has the store ask for nothing again on its account, and the ask at a step's end
    /// ([`AssetResidency::hold`]) is never made for it: it reaches and lacks nothing. The
    /// dependencies of its loads follow the index, as those of every wanted load do, and
    /// a dependency is kept by a version that is current alone. So a caller that needs a
    /// dependency at an exact version, whatever the index names, has it in the table, as a
    /// table [`AssetCatalog::resolve`] gave has. And a load of an entry waits for what the
    /// entry declares at the versions the index names, so it can fail for a version the
    /// table does not name while the one it names is resident (`README.md`, "Residency",
    /// *What a table hold does not pin*).
    ///
    /// A second hold on the same table asks again, and retries what failed. The first can
    /// then be released with nothing unloaded or cancelled that the second keeps or wants,
    /// and the second answers `Pending` while what it retried is in flight, never the
    /// failure before it ([`AssetResidency::pinned`]). A hold on a set and a hold on a
    /// table share what both keep: a version is loaded once and charged once, and stays
    /// until the last hold that keeps it is released. Both kinds count in
    /// [`ResidencyStats::holds`], and [`AssetResidency::release`] ends either.
    fn hold_table(&self, table: &VersionTable, priority: LoadPriority) -> HoldId;

    /// The set of `hold`, or its table, as one consistent table with a handle to every
    /// version in it, or `None` if `hold` is not a live hold of this store.
    ///
    /// For a hold on a set the answer is what [`AssetCatalog::resolve`] of the hold's set,
    /// followed by
    /// [`PinnedTable::pin`] of the table it gave, would answer if no step could come
    /// between the two: `Failed` and `Pending` by `resolve`'s rule, and otherwise `Ready`,
    /// since a hold keeps resident everything its table names. While
    /// [`AssetCatalog::generation`] is unchanged and the hold is live, the answer is the
    /// same. A caller looks again when the generation moves.
    ///
    /// One case differs (amended with D175; `README.md`, "Residency", *A hold's own
    /// loads*). A load is a hold's **own** when, at the end of the step that took the hold,
    /// it was in flight as the load of the version the index names for an asset the hold's
    /// set lacked, whether that step accepted it or found it in flight. So is a load
    /// accepted or found in flight, in any later step, for an asset the hold's set comes
    /// to lack in that step: the load that is in flight at the end of that step as the
    /// load of the version the index names for the asset, whoever's step it is. A load
    /// stops being the hold's own when the index renames it, and the load of the newly
    /// named version, where the store accepts it or finds it in flight in that step on
    /// the hold's account, is the hold's own in its place. A store **renews** a load when
    /// it ends the load failed and, in the same step, accepts another load of the same
    /// version in its place. The load that renews one of the hold's own is the hold's own
    /// in its place. No other load accepted after the hold's step is the hold's own,
    /// whoever asked for it.
    ///
    /// `pinned(hold)` is `Pending` where `resolve` of the hold's set then `pin` would
    /// answer `Failed` and a load of the hold's own is in flight for an asset the set
    /// lacks. In every other case it is what `resolve` then `pin` would answer.
    ///
    /// [`AssetCatalog::newest`], [`PublishedAssets::get`](crate::PublishedAssets::get) and
    /// `resolve` keep the recorded failure meanwhile, as a load in flight changes none of
    /// them. So a hold taken to retry a failure is `Pending` until its retry ends; a
    /// `Failed` answer is the outcome of every load the hold waited for, with `newest`
    /// `Pending` for no member; and a hold taken before a retry was accepted keeps its
    /// answer until the generation moves. No case is outside: an asset the set comes to
    /// reach through a dependency that was already current without it, which no call asks
    /// for, is asked for at the end of the step in which the set comes to lack it
    /// ([`AssetResidency::hold`]), so a `Failed` answer never carries a failure recorded
    /// before the hold's own step.
    ///
    /// For a hold on a table ([`AssetResidency::hold_table`]) the answer is what
    /// [`PinnedTable::pin`] of the hold's table would answer, read from one published
    /// state: `Ready` once every version the table names is published, since the hold
    /// keeps each one resident from then on; otherwise `Failed` and `Pending` by `pin`'s
    /// rule. One case differs here as well. A load is such a hold's **own** when, at the
    /// end of the step that took the hold, it was in flight as the load of a version the
    /// table names, whether that step accepted it or found it in flight; and the load that
    /// renews one of the hold's own is the hold's own in its place. No other load is,
    /// whoever asked for it. `pinned(hold)` is `Pending` where `pin` of the table would
    /// answer `Failed` and a load of the hold's own is in flight. So a hold taken to retry
    /// a failure is `Pending` until its retry ends; a `Failed` answer is the outcome of
    /// every load the hold waited for and never carries a failure recorded before the
    /// hold's own step, which accepted a load for each entry that was not published,
    /// found one in flight, or recorded a failure of its own; and a retry another call
    /// makes after that step changes the answer only when it ends. While
    /// [`AssetCatalog::generation`] is unchanged and the hold is live, the answer is the
    /// same: an own load ends by a publication, a recorded failure or a refusal, each of
    /// which moves the generation, a renewal takes its place in the step that ends it,
    /// and nothing cancels a load a live hold wants.
    fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>>;

    /// Releases `hold`: it stops keeping and wanting, and in the same step every version
    /// nothing else keeps is unloaded and every load nothing else wants is cancelled.
    ///
    /// The generation moves if and only if a version was unloaded. After the call returns
    /// nothing is published or recorded on the hold's account. `ErrorKind::NotFound` if
    /// `hold` is not a live hold of this store, a hold already released included; nothing
    /// changes then.
    ///
    /// The release waits for nobody and assumes nothing of who still has handles. A table
    /// [`AssetResidency::pinned`] gave for the hold, and every handle cloned from it, read
    /// after the release as they did before it, for as long as their holder keeps them:
    /// a consumer that is still working through a set when the set is released lets each
    /// handle go when it has finished with it, and no sooner.
    fn release(&self, hold: HoldId) -> Result<()>;

    /// Withdraws the standing claim on `version` of `id`, resident or in flight.
    ///
    /// If nothing else keeps the version it is unloaded in this step; if its load is in
    /// flight and nothing else wants it, the load is cancelled. A version a live hold
    /// keeps, or a dependant keeps, stays, and so does the load of one. Whether the asset
    /// is followed does not change: only the claim on this one version ends. Naming a
    /// version with no standing claim, [`AssetId::NONE`] included, does nothing.
    fn unload(&self, id: AssetId, version: AssetVersion);

    /// Replaces both budgets. A store starts with [`Budgets::UNBOUNDED`].
    ///
    /// The new limits apply to every load accepted or started from this step on. Nothing
    /// is unloaded or cancelled, and no load is refused for the memory it was accepted
    /// under: with a memory limit set below the present charge, every later load is
    /// refused until releases bring the charge down. A larger window starts waiting loads
    /// in this step, in their order. A smaller one stops nothing that has started; a load
    /// that waits to start and is larger than the whole new window could never start, and
    /// is refused in this step as it would have been had it been accepted under it.
    fn set_budgets(&self, budgets: Budgets);

    /// The store's charges and counts as one consistent reading: those of the state after
    /// some whole step. They change with steps that leave every other answer alone, a
    /// load accepted, started or cancelled among them, so
    /// [`AssetCatalog::generation`] does not tell a caller when to read them again.
    fn stats(&self) -> ResidencyStats;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hold_id_is_its_bits_and_never_zero() {
        assert_eq!(HoldId::from_bits(0), None);
        let hold = HoldId::from_bits(7).unwrap();
        assert_eq!(hold.to_bits(), 7);
        assert!(hold < HoldId::from_bits(8).unwrap());
        assert_eq!(size_of::<Option<HoldId>>(), size_of::<u64>());
    }

    #[test]
    fn a_store_starts_with_nothing_charged_and_no_limits() {
        let none = ResidencyStats::default();
        assert_eq!((none.charged_bytes, none.holds, none.unloaded), (0, 0, 0));
        assert_eq!(Budgets::UNBOUNDED.memory.resident_bytes, u64::MAX);
        assert_eq!(Budgets::UNBOUNDED.io.in_flight_bytes, u64::MAX);
        assert_eq!(LoadPriority::default(), LoadPriority(0), "the default is the lowest");
    }
}
