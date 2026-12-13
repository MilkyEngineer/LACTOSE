//! The scene's turn (`README.md`, "Streaming", *The scene*): what the driver gave a scene,
//! decided from its own records before any call that could be refused.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use lactose_asset_api::{PinnedTable, VersionTable};
use lactose_core::ErrorKind;
use lactose_ecs::RegionId;
use lactose_sim::RegionUrgency;
use tracing::warn;

use super::driver::{count, order};
use super::{RegionScene, StreamRefusal, Streamer};
use crate::policy::LOG_TARGET;

/// What the driver gave a scene.
#[derive(Default)]
pub(super) struct SceneState {
    /// The epoch of the scene the records below are of.
    epoch: Option<u64>,
    /// Each region the scene holds, with the table it was given.
    pub(super) held: BTreeMap<RegionId, PinnedTable>,
    /// Each region's table as last offered, for "never offered at its current table".
    offered: BTreeMap<RegionId, VersionTable>,
    /// The regions a pool refused, with the age of the last refusal: the turn, then the
    /// region's place in that turn's order.
    pool: BTreeMap<RegionId, (u64, usize)>,
    /// The regions the driver released for a table that moved and has not admitted since.
    moved: BTreeSet<RegionId>,
    /// The kind each region's last reported scene refusal had.
    reported: BTreeMap<RegionId, ErrorKind>,
    turns: u64,
}

/// Whether two tables name one asset at two versions.
fn disagree(a: &VersionTable, b: &VersionTable) -> bool {
    a.iter().any(|(id, version)| b.get(id).is_some_and(|other| other != version))
}

impl Streamer {
    pub(super) fn sync_scene_inner(&mut self, scene: &mut dyn RegionScene) -> Vec<StreamRefusal> {
        let started = Instant::now();
        let mut refusals = Vec::new();
        let current: BTreeMap<RegionId, (RegionUrgency, PinnedTable)> = self
            .state
            .loaded
            .iter()
            .filter_map(|(&region, loaded)| {
                let held = loaded.held.as_ref()?;
                Some((region, (loaded.urgency, held.table.clone())))
            })
            .collect();
        let turn = {
            let records = &mut self.scene;
            records.turns += 1;
            records.turns
        };
        let mut dropping = Vec::new();

        // 1. A scene made anew holds nothing.
        let epoch = scene.epoch();
        if self.scene.epoch != Some(epoch) {
            let records = std::mem::take(&mut self.scene);
            dropping.extend(records.held.into_values());
            self.scene.epoch = Some(epoch);
            self.scene.turns = turn;
        }

        // 2. Every held region no longer loaded is released.
        let gone: Vec<RegionId> =
            self.scene.held.keys().filter(|r| !current.contains_key(r)).copied().collect();
        for region in gone {
            if let Err(error) = scene.release(region) {
                warn!(target: LOG_TARGET, region = region.0, %error, "the scene's release failed");
            }
            dropping.extend(self.scene.held.remove(&region));
            self.forget_scene(region);
        }
        let records = &mut self.scene;
        records.offered.retain(|region, _| current.contains_key(region));
        records.pool.retain(|region, _| current.contains_key(region));
        records.moved.retain(|region| current.contains_key(region));
        records.reported.retain(|region, _| current.contains_key(region));

        // 3. Each held region whose table moved either moves or is held back.
        let movers: BTreeSet<RegionId> = records
            .held
            .iter()
            .filter(|&(region, given)| current[region].1.table() != given.table())
            .map(|(&region, _)| region)
            .collect();
        let mut back: BTreeSet<RegionId> = movers
            .iter()
            .copied()
            .filter(|&region| {
                let table = current[&region].1.table();
                records
                    .held
                    .keys()
                    .any(|&other| other != region && disagree(table, current[&other].1.table()))
            })
            .collect();
        loop {
            let more: Vec<RegionId> = movers
                .iter()
                .copied()
                .filter(|region| !back.contains(region))
                .filter(|region| {
                    let table = current[region].1.table();
                    back.iter().any(|other| disagree(table, records.held[other].table()))
                })
                .collect();
            if more.is_empty() {
                break;
            }
            back.extend(more);
        }
        let sorted = |regions: &mut Vec<RegionId>| {
            let mut keyed: Vec<_> = regions.iter().map(|&r| (current[&r].0, r)).collect();
            keyed.sort_by(order);
            *regions = keyed.into_iter().map(|(_, region)| region).collect();
        };
        for &region in &back {
            self.report_scene(&mut refusals, region, ErrorKind::VersionMismatch);
        }

        // 4. Every region that moves is released, then each admitted with its table.
        let mut moving: Vec<RegionId> = movers.difference(&back).copied().collect();
        sorted(&mut moving);
        for &region in &moving {
            if let Err(error) = scene.release(region) {
                warn!(target: LOG_TARGET, region = region.0, %error, "the scene's release failed");
            }
            dropping.extend(self.scene.held.remove(&region));
            self.scene.moved.insert(region);
        }
        for (index, &region) in moving.iter().enumerate() {
            self.admit(scene, &mut refusals, region, &current[&region].1, (turn, index));
        }

        // 5. Loaded regions the scene does not hold.
        let records = &self.scene;
        let holds_disagree = |table: &VersionTable, held: &BTreeMap<RegionId, PinnedTable>| {
            held.values().any(|given| disagree(table, given.table()))
        };
        let mut candidates: Vec<RegionId> = current
            .iter()
            .filter(|&(region, _)| !records.held.contains_key(region) && !moving.contains(region))
            .filter(|&(region, (_, table))| records.offered.get(region) != Some(table.table()))
            .map(|(&region, _)| region)
            .collect();
        let mut refused: Vec<(u64, usize, RegionId)> = records
            .pool
            .iter()
            .filter(|&(region, _)| {
                !records.held.contains_key(region)
                    && !moving.contains(region)
                    && records.offered.get(region) == Some(current[region].1.table())
            })
            .map(|(&region, &(age, place))| (age, place, region))
            .collect();
        refused.sort_unstable();
        let mut pool_pick = None;
        let mut passed = Vec::new();
        for (_, _, region) in refused {
            if holds_disagree(current[&region].1.table(), &records.held) {
                passed.push(region);
            } else {
                pool_pick = Some(region);
                break;
            }
        }
        for region in passed {
            self.report_scene(&mut refusals, region, ErrorKind::VersionMismatch);
        }
        candidates.extend(pool_pick);
        sorted(&mut candidates);
        for (index, &region) in candidates.iter().enumerate() {
            let table = &current[&region].1;
            if holds_disagree(table.table(), &self.scene.held) {
                self.report_scene(&mut refusals, region, ErrorKind::VersionMismatch);
                continue;
            }
            self.admit(scene, &mut refusals, region, table, (turn, index));
        }

        self.state.dropping.extend(dropping);
        let took = started.elapsed();
        self.state.stats.turn_longest = self.state.stats.turn_longest.max(took);
        refusals.sort_by_key(|refusal| match *refusal {
            StreamRefusal::Scene { region, .. } => region,
            _ => RegionId(u64::MAX),
        });
        refusals
    }

    /// One admission, and what it records.
    fn admit(
        &mut self,
        scene: &mut dyn RegionScene,
        refusals: &mut Vec<StreamRefusal>,
        region: RegionId,
        table: &PinnedTable,
        age: (u64, usize),
    ) {
        self.scene.offered.insert(region, table.table().clone());
        match scene.admit(region, table.handles()) {
            Ok(bytes) => {
                let stats = &mut self.state.stats;
                stats.admitted += 1;
                stats.admitted_bytes += bytes;
                if self.scene.moved.remove(&region) {
                    stats.readmitted += 1;
                    stats.readmitted_bytes += bytes;
                }
                self.scene.held.insert(region, table.clone());
                self.scene.pool.remove(&region);
                self.scene.reported.remove(&region);
            }
            Err(error) => {
                let kind = error.kind();
                if kind == ErrorKind::ResourceExhausted {
                    self.scene.pool.insert(region, age);
                } else {
                    self.scene.pool.remove(&region);
                }
                warn!(target: LOG_TARGET, region = region.0, %error, "the scene refused a region");
                self.report_scene(refusals, region, kind);
            }
        }
    }

    /// Reports a scene's refusal of `region` unless its kind was the last reported.
    fn report_scene(
        &mut self,
        refusals: &mut Vec<StreamRefusal>,
        region: RegionId,
        kind: ErrorKind,
    ) {
        if self.scene.reported.insert(region, kind) == Some(kind) {
            return;
        }
        let refusal = StreamRefusal::Scene { region, kind };
        count(&mut self.state.stats, &refusal);
        refusals.push(refusal);
    }

    /// Clears the record of the scene's epoch, so that the next turn's step 1 takes the
    /// scene as one made anew whatever its `epoch` reads: `show_again`, for a world given a
    /// new render side, whose count owes the lost one's nothing.
    pub(crate) fn forget_epoch(&mut self) {
        self.scene.epoch = None;
    }

    fn forget_scene(&mut self, region: RegionId) {
        let records = &mut self.scene;
        records.offered.remove(&region);
        records.pool.remove(&region);
        records.moved.remove(&region);
        records.reported.remove(&region);
    }
}
