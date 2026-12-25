//! A store whose answer for one hold comes a poll late.

use std::sync::{Arc, Mutex};

use lactose_asset::Store;
use lactose_asset_api::{
    AssetCatalog, AssetId, AssetResidency, AssetSet, AssetVersion, Budgets, HoldId, LoadPriority,
    PinnedTable, PublishedAssets, Readiness, ResidencyStats, UntypedHandle, VersionTable,
};
use lactose_core::Result;

use super::lock;

/// A store that, once [`hold_back`](Self::hold_back) arms it, answers `Pending` once for the
/// first table that names both assets, the shared one at another version than the one given,
/// and whose generation then moves by one: that hold's table moves a poll after every other
/// hold's. It passes every other call on.
pub struct Late {
    inner: Arc<Store>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    armed: Option<(AssetId, AssetId, AssetVersion)>,
    held_back: u64,
}

impl Late {
    pub fn new(inner: &Arc<Store>) -> Self {
        Self { inner: Arc::clone(inner), state: Mutex::default() }
    }

    /// Holds back the next table that names `late` and names `shared` at a version other than
    /// `old`.
    pub fn hold_back(&self, late: AssetId, shared: AssetId, old: AssetVersion) {
        lock(&self.state).armed = Some((late, shared, old));
    }

    /// The answers held back so far.
    pub fn held_back(&self) -> u64 {
        lock(&self.state).held_back
    }
}

impl PublishedAssets for Late {
    fn request(&self, id: AssetId, version: AssetVersion, priority: LoadPriority) {
        self.inner.request(id, version, priority);
    }

    fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
        self.inner.get(id, version)
    }
}

impl AssetCatalog for Late {
    fn request_newest(&self, id: AssetId, priority: LoadPriority) {
        self.inner.request_newest(id, priority);
    }

    fn newest(&self, id: AssetId) -> Readiness<UntypedHandle> {
        self.inner.newest(id)
    }

    fn resolve(&self, set: &AssetSet) -> Readiness<VersionTable> {
        self.inner.resolve(set)
    }

    fn generation(&self) -> u64 {
        self.inner.generation() + self.held_back()
    }
}

impl AssetResidency for Late {
    fn hold(&self, set: &AssetSet, priority: LoadPriority) -> HoldId {
        self.inner.hold(set, priority)
    }

    fn hold_table(&self, table: &VersionTable, priority: LoadPriority) -> HoldId {
        self.inner.hold_table(table, priority)
    }

    fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
        let answer = self.inner.pinned(hold);
        let mut state = lock(&self.state);
        if let Some((late, shared, old)) = state.armed
            && let Some(Readiness::Ready(table)) = &answer
            && table.table().get(late).is_some()
            && table.table().get(shared).is_some_and(|version| version != old)
        {
            state.armed = None;
            state.held_back += 1;
            return Some(Readiness::Pending);
        }
        answer
    }

    fn release(&self, hold: HoldId) -> Result<()> {
        self.inner.release(hold)
    }

    fn unload(&self, id: AssetId, version: AssetVersion) {
        self.inner.unload(id, version);
    }

    fn set_budgets(&self, budgets: Budgets) {
        self.inner.set_budgets(budgets);
    }

    fn stats(&self) -> ResidencyStats {
        self.inner.stats()
    }
}
