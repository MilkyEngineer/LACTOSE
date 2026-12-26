//! The reference store's holds on tables (D201; `README.md`, "Residency", *A hold on a
//! table*): what is a hold on a table's alone. What it shares with a hold on a set is the
//! store's.

use std::collections::BTreeSet;

use super::broken::Rule;
use super::{Held, Hold, Outcome, Reached, State, VersionKey, key_of};
use crate::budget::LoadPriority;
use crate::handle::PinnedTable;
use crate::id::AssetId;
use crate::residency::HoldId;
use crate::store::Readiness;
use crate::version::{AssetSet, AssetVersion, VersionTable};

impl State {
    pub(super) fn hold_table(&mut self, table: &VersionTable, priority: LoadPriority) -> HoldId {
        let hold = self.take(Held::Table(table.clone()), priority);
        if table.is_empty() && self.breaks(Rule::EmptyTableIsNoHold) {
            self.holds.remove(&hold);
        }
        let mut entries: Vec<(AssetId, AssetVersion)> = table.iter().collect();
        if self.breaks(Rule::TableTakesEntriesDescending) {
            entries.reverse();
        }
        for (id, version) in entries {
            if !self.breaks_the_ask(hold, id, version, priority) {
                self.exact(id, version, priority, self.breaks(Rule::TablePlacesClaims));
            }
        }
        self.ask_dependencies();
        hold
    }

    /// At the end of the step that takes a hold on a table, the loads in flight of the
    /// versions its table names are its own, whether the step accepted or found them.
    pub(super) fn own_what_the_table_names(&mut self) {
        let Some((taken, hold)) =
            self.taken.and_then(|taken| Some((taken, self.holds.get(&taken)?)))
        else {
            return;
        };
        let Held::Table(table) = &hold.on else { return };
        let mut own = self.loads_named_by(table);
        if self.breaks(Rule::TableOwnsWhatItAccepted) {
            own.retain(|key| self.broken.accepted.contains(key));
        }
        if self.breaks(Rule::TableOwnsDependencies) {
            let declared = own.iter().flat_map(|key| self.loads[key].dependencies());
            let declared: Vec<_> = declared.filter_map(|&id| self.named_load(id)).collect();
            own.extend(declared);
        }
        self.holds.get_mut(&taken).expect("looked up above").own.extend(own);
    }

    fn loads_named_by(&self, table: &VersionTable) -> Vec<VersionKey> {
        let keys = table.iter().map(|(id, version)| key_of(id, version));
        keys.filter(|key| self.loads.contains_key(key)).collect()
    }

    /// `pinned(hold)` of a hold on `table`: the pinning of the table, and `Pending` instead
    /// of `Failed` while a load of the hold's own is in flight.
    pub(super) fn pinned_table(&self, hold: &Hold, table: &VersionTable) -> Readiness<PinnedTable> {
        if self.breaks(Rule::TablePinnedIsNewest) {
            return self.pin(&ids_of(table));
        }
        let answer = self.pin_table(table);
        let Readiness::Failed(failure) = &answer else { return answer };
        let waits = if self.breaks(Rule::TablePinnedUnmasked) {
            false
        } else if self.breaks(Rule::TableAnswersAtFirstFailure) {
            hold.own.iter().any(|key| key.0 == failure.id)
        } else if self.breaks(Rule::TableMasksForAnyLoad) {
            !self.loads_named_by(table).is_empty()
        } else {
            !hold.own.is_empty()
        };
        if waits { Readiness::Pending } else { answer }
    }

    /// What `PinnedTable::pin` of `table` answers, from this one state.
    fn pin_table(&self, table: &VersionTable) -> Readiness<PinnedTable> {
        let mut handles = Vec::with_capacity(table.len());
        let mut pending = false;
        for (id, version) in table.iter() {
            match self.get(id, version) {
                Readiness::Ready(handle) => handles.push(handle),
                Readiness::Pending => pending = true,
                Readiness::Failed(failure) => return Readiness::Failed(failure),
            }
        }
        if pending {
            return Readiness::Pending;
        }
        let pinned = PinnedTable::from_handles(table.clone(), handles);
        Readiness::Ready(pinned.expect("one handle per entry, in order"))
    }

    /// Reaches the version `key` that the table of `hold` names: it itself, whatever is
    /// current and whatever the index names.
    pub(super) fn reach_entry(&self, reached: &mut Reached, hold: HoldId, key: VersionKey) {
        let resident = self.resident(key);
        if let Some(resident) = resident {
            if self.breaks(Rule::TableKeepsOnlyCurrent) && !self.is_current(key) {
                return;
            }
            if self.breaks(Rule::TableKeepsNoDependencies) {
                // Kept, and not on the stack whose dependencies the sweep looks at.
                reached.kept.insert(key);
                return;
            }
            if self.breaks(Rule::TableKeepsWhatItDeclares) {
                for &dependency in &resident.dependencies {
                    reached.reach_asset(self, dependency);
                }
            }
        }
        if self.breaks(Rule::TableWantsNoFoundLoad) && self.broken.found.contains(&(hold, key)) {
            return;
        }
        if self.broken.renamed.contains(&key) && resident.is_none() {
            return;
        }
        if self.breaks(Rule::TablesShareOneVersion)
            && self.holds.range(..hold).any(|(_, earlier)| {
                matches!(&earlier.on, Held::Table(table)
                    if table.get(key.0).is_some_and(|version| key_of(key.0, version) != key))
            })
        {
            return;
        }
        reached.reach(self, key);
    }

    /// The departures of a broken store from asking for `version` of `id` as `request`
    /// does, for a hold on a table; whether it made one.
    fn breaks_the_ask(
        &mut self,
        hold: HoldId,
        id: AssetId,
        version: AssetVersion,
        priority: LoadPriority,
    ) -> bool {
        let key = key_of(id, version);
        if self.breaks(Rule::TableWantsNoFoundLoad) && self.loads.contains_key(&key) {
            self.broken.found.insert((hold, key));
        }
        if self.breaks(Rule::TableChargesAgain) {
            let again = self.resident(key).map_or(0, |resident| resident.size);
            self.charge(again);
        }
        if self.breaks(Rule::TableAsksForNewest) {
            self.newest_once(id, priority, false);
            self.ask_dependencies();
            return true;
        }
        let loads = !self.loads.contains_key(&key) && self.source.contains_key(&key);
        if loads && self.breaks(Rule::TableAsksBreadthFirst) && self.resident(key).is_none() {
            self.accept(id, version, priority, false);
            return true;
        }
        if loads && self.breaks(Rule::TableSkipsDependencies) && self.resident(key).is_none() {
            self.accept(id, version, priority, false);
            self.asks.clear();
            return true;
        }
        self.breaks(Rule::TableRetriesNothing)
            && matches!(self.outcomes.get(&key), Some(Outcome::Failed(_)))
    }

    /// [`Rule::TableFollowsItsAssets`]: the newest version of `id` for each live table that
    /// names the asset, claimed so that its load is wanted.
    pub(super) fn ask_for_tables(&mut self, id: AssetId) {
        let named = |hold: &Hold| matches!(&hold.on, Held::Table(table) if table.get(id).is_some());
        if self.holds.values().any(named) {
            self.newest_once(id, LoadPriority(0), true);
            self.ask_dependencies();
        }
    }

    /// [`Rule::TableLacksDependencies`]: what a hold on a set of the entries that are
    /// current would lack.
    pub(super) fn lacked_by_entries(&self, table: &VersionTable) -> BTreeSet<AssetId> {
        let entries = table.iter().filter(|&(id, version)| self.is_current(key_of(id, version)));
        self.lacked(&entries.map(|(id, _)| id).collect())
    }

    /// Whether a live hold's table names the version `key`.
    pub(super) fn named_by_a_table(&self, key: VersionKey) -> bool {
        self.holds.values().any(|hold| match &hold.on {
            Held::Set(_) => false,
            Held::Table(table) => {
                table.get(key.0).is_some_and(|version| key_of(key.0, version) == key)
            }
        })
    }

    /// [`Rule::TableLoadsWaitAtItsVersions`]: whether a live table names `id` at a resident
    /// version.
    pub(super) fn table_provides(&self, id: AssetId) -> bool {
        self.breaks(Rule::TableLoadsWaitAtItsVersions)
            && self.holds.values().any(|hold| match &hold.on {
                Held::Set(_) => false,
                Held::Table(table) => table
                    .get(id)
                    .is_some_and(|version| self.resident(key_of(id, version)).is_some()),
            })
    }

    /// The departures of a broken store at the release of a hold on `table`.
    pub(super) fn break_table_release(&mut self, table: &VersionTable) {
        if self.breaks(Rule::TableReleaseLetsItsLoadsRun) {
            self.broken.releases_table = true;
        }
        for (id, version) in table.iter() {
            let key = key_of(id, version);
            let named = |hold: &Hold| matches!(&hold.on, Held::Table(other) if other.get(id) == Some(version));
            if !self.holds.values().any(named) {
                continue;
            }
            if self.breaks(Rule::TableReleaseUnloadsShared) {
                self.force_unload(key);
            }
            if self.breaks(Rule::TableReleaseCancelsShared) && self.loads.contains_key(&key) {
                let load = self.remove_load(key);
                self.discharge(load.size);
                self.stats.cancelled += 1;
            }
        }
    }
}

fn ids_of(table: &VersionTable) -> AssetSet {
    table.iter().map(|(id, _)| id).collect()
}
