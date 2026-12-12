//! The region collisions a world has bound (`README.md`, "A region's collision"), kept
//! beside the bookkeeping rather than in it: the bytes carry each one as its key and
//! version in its collider's place (`snapshot`), so a world that never bound one writes the
//! bytes it wrote before collisions existed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use lactose_core::StableKey;
use lactose_physics_api::{BuiltMesh, MeshVersion};
use rapier3d_f64::geometry::ColliderHandle;

use crate::book::Key;

/// One bound collision: the solver's collider, the version the bytes name, and the one
/// clone of the structure this world keeps.
#[derive(Clone)]
pub(crate) struct Bound {
    pub(crate) version: MeshVersion,
    pub(crate) mesh: Arc<dyn BuiltMesh>,
    pub(crate) collider: ColliderHandle,
    /// Whether a step has run since the insert: the collider's change flags are then
    /// clear, and before it all set. The backend changes the collider at its insert alone,
    /// and Rapier lets no caller read the flags, which a byte restore must reproduce.
    pub(crate) settled: bool,
}

/// What a world holds of region collisions. A clone is a copy's: it clones each `Arc`, and
/// nothing inside one.
#[derive(Clone, Default)]
pub(crate) struct Collisions {
    /// Each bound collision, by key.
    pub(crate) bound: BTreeMap<Key, Bound>,
    /// The colliders unbound since the last step, by handle: the solver reports a pair of
    /// one as `Stopped` at that step, after the collider is gone, and the report names it
    /// by this key.
    pub(crate) unbound: BTreeMap<(u32, u32), StableKey>,
}

impl Collisions {
    /// The handle of each collision's collider: bound, or unbound since the last step.
    pub(crate) fn colliders(&self) -> BTreeSet<(u32, u32)> {
        let bound = self.bound.values().map(|bound| bound.collider.into_raw_parts());
        bound.chain(self.unbound.keys().copied()).collect()
    }

    /// The version of each bound collision, by its collider's handle.
    pub(crate) fn by_collider(&self) -> BTreeMap<(u32, u32), MeshVersion> {
        self.bound.values().map(|bound| (bound.collider.into_raw_parts(), bound.version)).collect()
    }
}
