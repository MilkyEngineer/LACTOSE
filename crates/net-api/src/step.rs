//! The rule for a step that pops several frames (README, "The staged frame"; D200): which
//! entries of a frame a later frame of the same step unmakes. Both client worlds' hooks ask
//! it, each of its own step and its own world.
//!
//! Boundary code may use this module: keys, regions and positions in a list; no float, no
//! clock.

use std::collections::BTreeMap;
use std::sync::Arc;

use lactose_core::StableKey;
use lactose_ecs::{RegionId, World};

use crate::relevance::RegionChange;
use crate::staged::StagedFrame;

/// Which frame of one step last changed the relevance of each region.
///
/// `app` folds the region changes of every frame due in a step into one `TickInput`, and
/// the sync point unloads and loads before the hook writes, so the hook finds each region as
/// the newest of those frames left it. An entry of an earlier frame was packed against the
/// region before that: applied, a spawn or a move would raise an entity the newer document
/// does not hold, and a row, a removal or a tombstone would write older state over what the
/// newer document placed. So a hook takes every frame due before it applies any, builds one
/// `StepChanges` over them, and leaves an entry out, applying nothing and reporting no
/// error, where [`left_out`](Self::left_out) names a region.
///
/// A frame changes a region's relevance if it holds [`RegionChange::Relevant`] or
/// [`RegionChange::Irrelevant`] for it, and a full frame changes every region's; a table or a
/// mode changes none. In a step of one frame nothing is left out. The answer depends on the
/// step's frames and on where the entity resides when it is asked: a step the predictor runs
/// again after a correction moved the entity may leave out another entry than its first run.
#[derive(Clone, Debug)]
pub struct StepChanges {
    /// The place of the last full frame.
    full: Option<usize>,
    /// The place of the last frame that made each region relevant or irrelevant.
    regions: BTreeMap<RegionId, usize>,
}

impl StepChanges {
    /// The changes of `frames`, every frame one step applies, in the order it applies them.
    #[must_use]
    pub fn of(frames: &[Arc<StagedFrame>]) -> Self {
        let mut changes = Self { full: None, regions: BTreeMap::new() };
        for (at, frame) in frames.iter().enumerate() {
            if frame.full {
                changes.full = Some(at);
            }
            for (&region, change) in &frame.regions {
                if matches!(change, RegionChange::Relevant(_) | RegionChange::Irrelevant) {
                    changes.regions.insert(region, at);
                }
            }
        }
        changes
    }

    /// The region that keeps an entry of the frame at place `at` of the step from being
    /// applied, if one does: a region whose relevance a frame after it changes. That is
    /// `into`, the region the entry would put its entity in (a spawn's, a move's
    /// destination; `None` for a removal, a row or a tombstone), or else the region
    /// `World::region_of` places `key` in now, so a hook asks when it reaches the entry and
    /// not before.
    #[must_use]
    pub fn left_out(
        &self,
        at: usize,
        world: &World,
        key: StableKey,
        into: Option<RegionId>,
    ) -> Option<RegionId> {
        let changed = |region: &RegionId| {
            self.full.is_some_and(|full| full > at)
                || self.regions.get(region).is_some_and(|&last| last > at)
        };
        into.filter(changed).or_else(|| world.region_of(key).filter(changed))
    }
}
