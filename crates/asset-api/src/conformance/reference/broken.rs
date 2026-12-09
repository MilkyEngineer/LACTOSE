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
    /// [`Rule::WithdrawnLoadRunsUnrecorded`]: loads whose end is dropped.
    pub(super) dropped: BTreeSet<VersionKey>,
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
    }
}
