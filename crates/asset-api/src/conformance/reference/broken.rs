//! The reference store with one rule of residency broken, so that this crate's tests can
//! show each check of [`run_residency`](crate::conformance::run_residency) noticing the
//! rule it holds (`README.md`, "What holds each rule").
//!
//! The rules break inside a step, where a wrapper around the traits cannot reach, so the
//! switch is the store's own and private: [`ReferenceStore::new`](super::ReferenceStore::new)
//! breaks none, and only the tests below build a store that breaks one.

use std::collections::{BTreeMap, BTreeSet};

use super::VersionKey;
use crate::handle::UntypedHandle;
use crate::id::AssetId;
use crate::residency::HoldId;
use crate::version::AssetSet;

/// One rule of residency, broken.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Rule {
    /// A hold asks for its members and not their dependencies.
    HoldSkipsDependencies,
    /// Nothing is ever unloaded.
    NeverUnloads,
    /// A new hold is named as the hold released last was.
    HoldNamesAreReused,
    /// The store keeps the content it unloads, in a table of its own.
    UnloadedContentIsKept,
    /// A release withdraws the claims on its members' current versions.
    ReleaseUnloadsClaims,
    /// A release unloads its members' current versions that another hold keeps.
    ReleaseUnloadsShared,
    /// `unload` unloads the version whatever declares it.
    UnloadIgnoresDependants,
    /// A wanted load keeps nothing of its dependencies: only resident dependants do.
    OnlyResidentDependantsKeep,
    /// Keeping is a count of keepers, which a cycle keeps up by itself.
    KeepersAreCounted,
    /// A hold keeps every version of a member that became current while it was live.
    HoldKeepsWhatItSaw,
    /// A renaming cancels the load and asks for nothing in its place.
    RenameAsksNothing,
    /// A renaming asks again only where it cancels: not for a load a claim keeps going.
    RenameAsksOnlyWhereItCancels,
    /// A renaming that leaves a claimed asset named by no source records no failure.
    UnnamedClaimRecordsNothing,
    /// A release forgets the recorded failures of its members.
    ReleaseForgetsFailures,
    /// A release cancels nothing: its hold's loads run.
    ReleaseLetsItsLoadsRun,
    /// A release cancels the loads of its members and not their dependencies'.
    ReleaseCancelsOnlyItsMembers,
    /// `unload` cancels the load of the version, whatever else wants it.
    UnloadCancelsHeldLoads,
    /// Loads start in the order they were accepted, whatever their priorities.
    StartsInAcceptanceOrder,
    /// A waiting load keeps the priority it was accepted at.
    PriorityIsKeptFromAcceptance,
    /// A waiting load keeps the highest priority it ever had.
    PriorityNeverFalls,
    /// A dependency waits at the priority of its own asking, never its dependant's.
    DependencyKeepsItsOwnPriority,
    /// A priority passes from a hold to its members' loads and from a load to its
    /// dependencies' loads, and never through a current version.
    PriorityPassesOnlyThroughLoads,
    /// The memory budget is ignored.
    NoMemoryLimit,
    /// A load the memory budget would refuse unloads what is resident to make room.
    UnloadsToMakeRoom,
    /// A refusal is recorded without a move of the generation.
    RefusalKeepsGeneration,
    /// A load is charged when it is published, not when it is accepted.
    ChargesAtPublication,
    /// A hold accepts its members in descending order.
    HoldTakesMembersDescending,
    /// The window's size refuses nothing.
    IgnoresWindow,
    /// A load past both limits counts as refused by both.
    CountsBothBudgets,
    /// A smaller window leaves the loads waiting that can no longer start.
    SmallerWindowRefusesNothing,
    /// A kind with no loader fails with `Unsupported`, the rule before D173.
    NoLoaderIsUnsupported,
    /// What is published from the index is hashed first.
    HashesIndexOnly,
    /// A withdrawn version is unloaded with its source.
    WithdrawalUnloads,
    /// A withdrawal lets a hold's load run to its end and records nothing.
    WithdrawnLoadRunsUnrecorded,
    /// A version made current again asks for none of its dependencies.
    RecurrentAsksNothing,
    /// `pinned` answers by `resolve`'s rule alone.
    PinnedIsResolved,
    /// A hold's own loads are those its own step accepted: none it found in flight.
    OwnIsWhatItsStepAccepted,
    /// `pinned` is `Pending` only where every asset the set lacks that has failed has a
    /// load of the hold's own in flight: it waits for the failed member's load alone.
    MasksOnlyEveryFailure,
    /// `pinned` is `Pending` for every hold while the load of a member the set lacks is in
    /// flight, whoever's it is.
    MasksWhileAnyMemberLoads,
    /// A renaming takes the hold's load from it and gives it none in its place.
    RenamingForgetsOwnLoads,
    /// A hold's own loads are its members' alone.
    OwnLoadsAreMembers,
    /// A hold's step asks for its members and for no dependency its set lacks.
    HoldAsksMembersOnly,
    /// `resolve` leaves a lacked dependency `Pending`, whatever failure is recorded for it.
    LackedDependencyIsPending,
    /// A hold gains no load of its own after its step but at a renaming.
    OwnOnlyFromItsStep,
    /// A hold's step asks for every dependency its set lacks before any of theirs.
    HoldAsksBreadthFirst,
    /// Nothing is asked for at a step's end.
    AsksNothingAtStepEnd,
    /// A call asks for a version's dependencies from the highest `AssetId` down.
    AsksHighestFirst,
    /// The step's end asks hold by hold, in the order the holds were taken, each at its
    /// own priority.
    AsksHoldByHold,
    /// What the holds' sets came to lack is one record over all of them.
    ComesToLackOverAllHolds,
    /// The step's end looks once.
    LooksOnceAtStepEnd,
    /// The step's end passes over an asset for a failure of any of its versions.
    SkipsForAnyVersionsFailure,
    /// `pinned` is `Pending` while any load of the hold's own is in flight, whether or not
    /// the set lacks its asset.
    MasksForAnyOwnLoad,
    /// A renamed load stays the hold's own while a claim keeps it going.
    RenamingKeepsOwnLoads,
    /// A load the step's end asks for is not the hold's own.
    EndAsksAreNotOwn,
    /// A hold on a table asks for its entries in descending order.
    TableTakesEntriesDescending,
    /// A hold on a table asks for the newest version of each asset its table names.
    TableAsksForNewest,
    /// A hold on a table asks for no version whose failure is recorded.
    TableRetriesNothing,
    /// A hold on a table asks for its entries and not their dependencies.
    TableSkipsDependencies,
    /// A hold on a table asks for every entry before any entry's dependencies.
    TableAsksBreadthFirst,
    /// A hold on a table places the claims a caller's requests would.
    TablePlacesClaims,
    /// An empty table is no hold.
    EmptyTableIsNoHold,
    /// A hold on a table keeps a version it names only while it is current.
    TableKeepsOnlyCurrent,
    /// A version a hold on a table keeps keeps nothing it declares.
    TableKeepsNoDependencies,
    /// A version a hold on a table keeps keeps what it declares while it is not current.
    TableKeepsWhatItDeclares,
    /// A hold on a table wants no load it found in flight.
    TableWantsNoFoundLoad,
    /// A hold on a table gives its priority to no load it wants.
    TableRaisesNothing,
    /// A change of the index cancels the load of a version only a hold on a table names.
    TableLoadsAreRenamed,
    /// A hold on a table lacks what its entries declare, as a hold on a set of them would.
    TableLacksDependencies,
    /// A change of the index asks for the newest version of what a live table names.
    TableFollowsItsAssets,
    /// A load waits for a dependency at the version a live hold's table names for it.
    TableLoadsWaitAtItsVersions,
    /// The own loads of a hold on a table are those its step accepted: none it found.
    TableOwnsWhatItAccepted,
    /// The loads of what its entries declare are the own loads of a hold on a table too.
    TableOwnsDependencies,
    /// A renamed load is the own load of a hold on a table no more.
    TableRenamingForgetsOwn,
    /// `pinned` of a hold on a table answers by the pinning alone.
    TablePinnedUnmasked,
    /// `pinned` of a hold on a table waits for the failed entry's own load alone.
    TableAnswersAtFirstFailure,
    /// `pinned` of a hold on a table is that of a hold on a set of its assets.
    TablePinnedIsNewest,
    /// `pinned` of a hold on a table is `Pending` while any load of a version it names is
    /// in flight, whoever's it is.
    TableMasksForAnyLoad,
    /// The release of a hold on a table unloads what another one keeps.
    TableReleaseUnloadsShared,
    /// The release of a hold on a table cancels the loads another one wants.
    TableReleaseCancelsShared,
    /// The release of a hold on a table leaves the loads only it wanted running.
    TableReleaseLetsItsLoadsRun,
    /// Of the versions of one asset that live holds' tables name, the first hold's alone is
    /// kept.
    TablesShareOneVersion,
    /// `unload` unloads a resident version a hold on a table keeps.
    UnloadIgnoresTables,
    /// The priority of a hold on a table goes no further than the versions it names.
    TablePriorityStopsAtItsEntries,
    /// A hold on a table charges the resident versions it names again.
    TableChargesAgain,
    /// `ResidencyStats::holds` counts the holds on sets alone.
    TableHoldsAreNotCounted,
}

/// The broken rule, and what breaking some of them needs the store to remember.
#[derive(Default)]
pub(super) struct Broken {
    pub(super) rule: Option<Rule>,
    /// [`Rule::HoldKeepsWhatItSaw`]: what each hold saw become current.
    pub(super) seen: BTreeMap<HoldId, BTreeSet<VersionKey>>,
    /// [`Rule::UnloadedContentIsKept`]: the content.
    pub(super) kept: Vec<UntypedHandle>,
    /// The set of the hold the step releases, until the step's sweep.
    pub(super) releasing: Option<AssetSet>,
    /// Whether the step releases a hold on a table, until its sweep, for
    /// [`Rule::TableReleaseLetsItsLoadsRun`].
    pub(super) releases_table: bool,
    /// [`Rule::WithdrawnLoadRunsUnrecorded`]: loads whose end is dropped.
    pub(super) dropped: BTreeSet<VersionKey>,
    /// [`Rule::SkipsForAnyVersionsFailure`]: the assets the step under way recorded a
    /// failure of, for any version.
    pub(super) failed: BTreeSet<AssetId>,
    /// [`Rule::OwnIsWhatItsStepAccepted`] and [`Rule::TableOwnsWhatItAccepted`]: the loads
    /// the step under way accepted.
    pub(super) accepted: BTreeSet<VersionKey>,
    /// [`Rule::TableWantsNoFoundLoad`]: the loads each hold on a table found in flight.
    pub(super) found: BTreeSet<(HoldId, VersionKey)>,
    /// [`Rule::TableLoadsAreRenamed`]: the loads a change of the index renamed.
    pub(super) renamed: BTreeSet<VersionKey>,
}

#[cfg(test)]
mod tests {
    use super::Rule;
    use crate::conformance::{ReferenceStore, run_residency};

    fn run(rule: Rule) {
        run_residency(|loaders| ReferenceStore::breaking(loaders, Some(rule)));
    }

    /// One test per broken rule, each failing on the message of the check that holds it.
    macro_rules! breaks {
        ($($test:ident: $rule:ident, $message:literal;)*) => {$(
            #[test]
            #[should_panic(expected = $message)]
            fn $test() {
                run(Rule::$rule);
            }
        )*};
    }

    breaks! {
        a_hold_without_dependencies: HoldSkipsDependencies, "the set is published";
        a_store_that_never_unloads: NeverUnloads, "an unloading moves the generation";
        reused_hold_names: HoldNamesAreReused, "a store never gives a name twice";
        unloaded_content_kept: UnloadedContentIsKept, "the store kept nothing of what it unloaded";
        a_release_that_unloads_claims: ReleaseUnloadsClaims, "nothing was unloaded";
        a_release_that_unloads_shared: ReleaseUnloadsShared, "the other hold keeps it";
        an_unload_without_dependants: UnloadIgnoresDependants, "a dependant keeps its dependency";
        only_resident_dependants_keep: OnlyResidentDependantsKeep, "a wanted load keeps its dependency";
        counted_keepers: KeepersAreCounted, "a dependant is no keeper by itself";
        a_hold_that_keeps_what_it_saw: HoldKeepsWhatItSaw, "a hold keeps the current version only";
        a_renaming_that_asks_nothing: RenameAsksNothing, "the replacement is published";
        a_renaming_that_asks_only_where_it_cancels: RenameAsksOnlyWhereItCancels, "the hold's replacement is published";
        a_release_that_forgets_failures: ReleaseForgetsFailures, "a failure stays recorded";
        a_release_that_lets_its_loads_run: ReleaseLetsItsLoadsRun, "cancelled in the step of the release";
        a_release_that_cancels_only_members: ReleaseCancelsOnlyItsMembers, "the dependant's load and its dependency's";
        an_unload_that_cancels_held_loads: UnloadCancelsHeldLoads, "a load a hold wants stays";
        loads_in_acceptance_order: StartsInAcceptanceOrder, "highest priority first";
        a_priority_kept_from_acceptance: PriorityIsKeptFromAcceptance, "a second hold raises a waiting load";
        a_priority_that_never_falls: PriorityNeverFalls, "the raise went with its hold";
        a_dependency_at_its_own_priority: DependencyKeepsItsOwnPriority, "a dependency waits at its dependant's priority";
        a_priority_only_through_loads: PriorityPassesOnlyThroughLoads, "the reload waits at the hold's priority";
        no_memory_limit: NoMemoryLimit, "a refusal is recorded in the step that asked";
        unloading_to_make_room: UnloadsToMakeRoom, "a refusal is a value";
        a_refusal_that_keeps_the_generation: RefusalKeepsGeneration, "a refusal is recorded in the step that asked";
        charged_at_publication: ChargesAtPublication, "a refusal moves the generation";
        a_hold_in_descending_order: HoldTakesMembersDescending, "the lower is taken";
        no_window_size: IgnoresWindow, "refused in the step that accepted it";
        a_refusal_counted_twice: CountsBothBudgets, "the memory budget refuses, once";
        a_smaller_window_that_refuses_nothing: SmallerWindowRefusesNothing, "the budget's step records the refusal";
        no_loader_is_unsupported: NoLoaderIsUnsupported, "a set that names art is published";
        index_only_hashed: HashesIndexOnly, "a set that names art is published";
        a_withdrawal_that_unloads: WithdrawalUnloads, "a change of the index changes no answer by itself";
        a_withdrawn_load_run_unrecorded: WithdrawnLoadRunsUnrecorded, "the hold was asked for again";
        a_recurrent_version_that_asks_nothing: RecurrentAsksNothing, "the dependency is current again";
        an_unnamed_claim_that_records_nothing: UnnamedClaimRecordsNothing, "an asset named by no source answers NotFound";
        a_pinned_by_resolve_alone: PinnedIsResolved, "a hold is pending while its retry loads";
        own_loads_only_accepted: OwnIsWhatItsStepAccepted, "a hold that found its load in flight is pending";
        a_wait_for_every_failure: MasksOnlyEveryFailure, "a hold with a failed member is pending while another member loads";
        pending_while_any_member_loads: MasksWhileAnyMemberLoads, "an earlier hold keeps its answer";
        own_loads_forgotten_at_a_renaming: RenamingForgetsOwnLoads, "a hold is pending while the replacement of its load is in flight";
        own_loads_of_members_alone: OwnLoadsAreMembers, "a hold is pending while its own load of a dependency is in flight";
        a_hold_that_asks_for_its_members_alone: HoldAsksMembersOnly, "a hold's step asks for what its set lacks before the step's end asks";
        a_lacked_dependency_left_pending: LackedDependencyIsPending, "`resolve` answers the failure of a dependency the set lacks";
        own_loads_only_from_the_holds_step: OwnOnlyFromItsStep, "a load in flight for an asset the set comes to lack is the hold's own";
        a_hold_that_asks_breadth_first: HoldAsksBreadthFirst, "a hold's step asks for each dependency whole before the next";
        nothing_asked_at_a_steps_end: AsksNothingAtStepEnd, "the step's end asks for what the set came to lack";
        asks_highest_first: AsksHighestFirst, "a call asks for a version's dependencies lowest first";
        asks_hold_by_hold: AsksHoldByHold, "the step's end takes the lowest first, whichever hold lacks it";
        one_record_over_all_holds: ComesToLackOverAllHolds, "a hold's set comes to lack an asset whatever another hold's lacked";
        one_look_at_a_steps_end: LooksOnceAtStepEnd, "the step's end looks again after what its asks published";
        a_failure_of_any_version_skipped: SkipsForAnyVersionsFailure, "the step's end passes over no asset for another version's failure";
        any_own_load_masks: MasksForAnyOwnLoad, "a load of the hold's own masks only an asset the set lacks";
        a_renamed_load_kept_as_own: RenamingKeepsOwnLoads, "a renamed load is the hold's own no more";
        an_end_ask_not_owned: EndAsksAreNotOwn, "the load the step's end accepts is the hold's own";
        table_entries_descending: TableTakesEntriesDescending, "a hold on a table asks for its entries lowest first";
        a_table_hold_that_asks_for_newest: TableAsksForNewest, "a hold on a table asks for the version its table names";
        a_table_hold_that_retries_nothing: TableRetriesNothing, "a hold on a table retries a version that failed";
        a_table_hold_without_dependencies: TableSkipsDependencies, "an entry's load asks for what its version declares";
        a_table_hold_that_asks_breadth_first: TableAsksBreadthFirst, "an entry is asked for whole before the next";
        a_table_hold_that_claims: TablePlacesClaims, "a hold on a table places no claim";
        an_empty_table_that_is_no_hold: EmptyTableIsNoHold, "an empty table is still a hold";
        a_table_hold_of_current_versions: TableKeepsOnlyCurrent, "a hold on a table keeps its version whether or not it is current";
        a_table_hold_that_keeps_no_dependencies: TableKeepsNoDependencies, "a version a table hold keeps keeps what it declares while it is current";
        a_table_hold_that_keeps_every_dependency: TableKeepsWhatItDeclares, "a version a table hold keeps keeps nothing it declares once not current";
        a_table_hold_that_wants_no_found_load: TableWantsNoFoundLoad, "a hold on a table wants the load of a version it names";
        a_table_hold_that_raises_nothing: TableRaisesNothing, "a hold on a table wants a load at its own priority while it is live";
        table_loads_renamed: TableLoadsAreRenamed, "a change of the index renames no load of a table hold's entries";
        a_table_hold_that_lacks: TableLacksDependencies, "a hold on a table lacks nothing";
        a_table_hold_that_follows: TableFollowsItsAssets, "nothing is asked for on a table hold's account";
        table_loads_waiting_at_its_versions: TableLoadsWaitAtItsVersions, "an entry's load waits at the version the index names";
        table_loads_only_accepted: TableOwnsWhatItAccepted, "a load a table hold's step found in flight is its own";
        table_loads_with_dependencies: TableOwnsDependencies, "a dependency's load is not a table hold's own";
        table_loads_forgotten_at_a_renaming: TableRenamingForgetsOwn, "a load the index renames stays a table hold's own";
        a_table_answer_unmasked: TablePinnedUnmasked, "a hold on a table is pending while its retry loads";
        a_table_answer_at_the_first_failure: TableAnswersAtFirstFailure, "no entry's failure answers while another entry's own load is in flight";
        a_table_answer_of_current_versions: TablePinnedIsNewest, "the answer is the table the hold was given";
        a_table_answer_masked_by_any_load: TableMasksForAnyLoad, "another call's retry is not an earlier hold's";
        a_table_release_that_unloads_shared: TableReleaseUnloadsShared, "a release unloads no version another hold on the table keeps";
        a_table_release_that_cancels_shared: TableReleaseCancelsShared, "a release cancels no load another hold on the table wants";
        a_table_release_that_lets_its_loads_run: TableReleaseLetsItsLoadsRun, "a table hold's release cancels the loads only it wanted";
        tables_that_share_one_version: TablesShareOneVersion, "holds on tables that name two versions of one asset keep both";
        an_unload_that_ignores_tables: UnloadIgnoresTables, "an unload leaves a resident version a table hold keeps";
        a_table_priority_that_stops: TablePriorityStopsAtItsEntries, "what an entry of a table hold declares loads at the hold's priority";
        a_table_hold_that_charges_again: TableChargesAgain, "a version a hold of each kind keeps is charged once";
        table_holds_not_counted: TableHoldsAreNotCounted, "a hold on a table is counted";
    }
}
