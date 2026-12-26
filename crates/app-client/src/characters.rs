//! The characters of a frame (`README.md`, "The characters"): each posed from the snapshot pair
//! `present` is given, and its palette handed to the renderer by the frame's draw.

use std::collections::BTreeMap;

use lactose_asset_api::AssetId;
use lactose_core::{Result, StableKey};
use lactose_ecs::WorldKind;
use lactose_present_api::{MeshInstance, PresentFrame};
use lactose_presentation::{HandOver, PoseCounts, Poses, RenderRigs};
use lactose_renderer::{BoneTransform, Renderer};
use lactose_task::JobContext;

use crate::run::LOG_TARGET;

/// What a render side with rigs did with its frames' characters
/// ([`ClientRender::character_stats`](crate::ClientRender::character_stats)).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct CharacterStats {
    /// The last frame's rows: posed, and left out for want of a rig or a clip.
    pub posed: PoseCounts,
    /// The last hand-over: the palettes the renderer took, and those its region had no room
    /// for.
    pub handed: HandOver,
    /// The palettes there was no room for, over every frame.
    pub exhausted: u64,
}

/// A palette as the pose handed it over, kept for the fixed-frame mode's reference.
#[derive(Clone)]
pub(crate) struct Handed {
    pub(crate) kind: WorldKind,
    pub(crate) key: StableKey,
    pub(crate) mesh: AssetId,
    pub(crate) bones: Vec<BoneTransform>,
}

/// What the fixed-frame mode keeps of a frame's characters.
#[derive(Default)]
struct Kept {
    /// The mesh of each row the newer snapshot has one for.
    meshes: BTreeMap<StableKey, AssetId>,
    handed: Vec<Handed>,
}

/// The rigs, the poses made from them and what was done with those.
pub(crate) struct Characters {
    rigs: RenderRigs,
    poses: Poses,
    stats: CharacterStats,
    kept: Option<Kept>,
}

impl Characters {
    /// Characters posed from `rigs`, each frame's palettes kept where `keep`.
    pub(crate) fn new(rigs: RenderRigs, keep: bool) -> Self {
        let kept = keep.then(Kept::default);
        Self { rigs, poses: Poses::new(), stats: CharacterStats::default(), kept }
    }

    pub(crate) fn stats(&self) -> CharacterStats {
        self.stats
    }

    /// Poses the characters of `frame` at `fraction`, in place of the last frame's.
    pub(crate) fn pose(
        &mut self,
        ctx: &mut JobContext<'_>,
        frame: &PresentFrame<'_>,
        fraction: f32,
    ) {
        self.stats.posed = self.poses.pose(ctx, frame, fraction, &self.rigs, None);
        if let Some(kept) = &mut self.kept {
            let rows = frame.newer().rows::<MeshInstance>();
            kept.meshes = rows.map(|(key, row)| (key, row.mesh.id())).collect();
        }
    }

    /// Hands each palette of the last pose to `renderer`, between its `open` and its
    /// `prepare`. Those past the room its region has are left out, counted, and said once.
    pub(crate) fn hand_over(&mut self, renderer: &mut Renderer) -> Result<()> {
        let kept = &mut self.kept;
        if let Some(kept) = kept {
            kept.handed.clear();
        }
        let handed = self.poses.hand_over(|kind, key, bones| {
            renderer.palette(kind, key, bones)?;
            if let Some(Kept { meshes, handed }) = kept {
                let mesh = meshes.get(&key).copied().expect("a row posed has a mesh");
                handed.push(Handed { kind, key, mesh, bones: bones.to_vec() });
            }
            Ok(())
        })?;
        if handed.exhausted > 0 && self.stats.exhausted == 0 {
            tracing::warn!(
                target: LOG_TARGET,
                handed = handed.handed,
                exhausted = handed.exhausted,
                "the frame's palettes are full: a character left out keeps the last pose it was \
                 drawn in, and is not drawn if it had none"
            );
        }
        self.stats.exhausted += u64::from(handed.exhausted);
        self.stats.handed = handed;
        Ok(())
    }

    /// The palettes of the last hand-over, where they are kept.
    pub(crate) fn handed(&self) -> Option<&[Handed]> {
        self.kept.as_ref().map(|kept| &kept.handed[..])
    }
}
