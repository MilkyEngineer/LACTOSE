//! Criterion 5(b)'s first half: what the skinning pre-pass wrote for each character of a frame
//! held to `SkinVertex::apply` of the cooked mesh's vertices under the palette the pose handed
//! over in that frame, within the bound that function states. `lactose-renderer`'s device test,
//! "The bound" of `tests/device/skin.rs`, is the same check over palettes of its own.

use std::collections::BTreeSet;

use lactose_asset_api::{AssetHandle, AssetId};
use lactose_core::Result;
use lactose_renderer::{BoneTransform, InstancePlace, Mesh, SceneInstance, SkinVertex, Vertex};

use super::invalid;
use crate::render::{CharacterPose, CrowdFrame, SkinCounts};

/// The bound of a skinned position's component, in units of `2^-24 · S`: `SkinVertex::apply`'s,
/// `S` its sum of absolute values.
pub const POSITION_UNITS: f64 = 32.0;

/// The bound of a skinned normal's component, in units of `2^-24 · |N| / |n|`.
pub const NORMAL_UNITS: f64 = 48.0;

/// The least length of a summed normal, against `|N|`: under it no bound is stated, and the
/// vertex is refused.
pub const NORMAL_FLOOR: f64 = 1.0 / 4096.0;

/// The length `S` stays under, in metres, so that the bound of a position is a length too:
/// [`super::walk`] counts on it.
pub(super) const REACH: f64 = 8.0;

const UNIT: f64 = 1.0 / 16_777_216.0;

/// What [`held`] found, every vertex within its bound.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Skinned {
    /// The characters held, each to its whole range of the output.
    pub characters: usize,
    /// The vertices held.
    pub vertices: usize,
    /// The farthest a position's component was from the host's, in units of `2^-24 · S`, of
    /// [`POSITION_UNITS`].
    pub position: f64,
    /// The farthest a normal's was, in units of `2^-24 · |N| / |n|`, of [`NORMAL_UNITS`].
    pub normal: f64,
}

/// Holds `crowd` to what its palettes give on the host: every palette skinned and none dropped,
/// no instance of a mesh with bones left unskinned, each character's vertices in a range of
/// their own that its line of `records` names, and each vertex of each within the bound of
/// `SkinVertex::apply`. `mesh` gives a mesh by its ID.
///
/// # Errors
///
/// `InvalidData` naming the first character or vertex that breaks one of them, and `mesh`'s.
pub fn held(
    crowd: &CrowdFrame,
    records: &[SceneInstance],
    mut mesh: impl FnMut(AssetId) -> Result<AssetHandle<Mesh>>,
) -> Result<Skinned> {
    let characters = crowd.poses.len();
    if crowd.counts != (SkinCounts { palettes: characters as u64, dropped: 0, unskinned: 0 }) {
        let counts = crowd.counts;
        return Err(invalid(format!("{characters} palettes handed over, and {counts:?}")));
    }
    let mut found = Skinned { characters, ..Skinned::default() };
    let (mut slots, mut ranges) = (BTreeSet::new(), Vec::new());
    for (at, pose) in crowd.poses.iter().enumerate() {
        let mesh = mesh(pose.mesh)?;
        let slot = slot_of(at, pose, records)?;
        if !slots.insert(slot) {
            return Err(invalid(format!("two characters hold slot {slot}")));
        }
        let first = records[slot].place.skin;
        let range = (first != InstancePlace::NO_SKIN).then_some(first as usize);
        let end = |first| first + mesh.vertices.len();
        let output = range.and_then(|first| crowd.vertices.get(first..end(first)));
        let (Some(first), Some(output)) = (range, output) else {
            return Err(invalid(format!("character {at}'s line names no range: {first:#x}")));
        };
        ranges.push((first, end(first)));
        for (n, got) in output.iter().enumerate() {
            let (vertex, skin) = (&mesh.vertices[n], &mesh.skin[n]);
            found
                .vertex(got, vertex, skin, &pose.bones)
                .map_err(|what| invalid(format!("character {at}, vertex {n}: {what}")))?;
        }
    }
    ranges.sort_unstable();
    if let Some(pair) = ranges.windows(2).find(|pair| pair[0].1 > pair[1].0) {
        return Err(invalid(format!("two characters' vertices overlap: {pair:?}")));
    }
    Ok(found)
}

/// The slot of character `at` among `records`, live in both.
pub(super) fn slot_of(at: usize, pose: &CharacterPose, records: &[SceneInstance]) -> Result<usize> {
    let slot = pose.slot.map(|slot| slot as usize);
    let live = |slot: &usize| {
        records.get(*slot).is_some_and(|record| record.place.flags & InstancePlace::LIVE != 0)
    };
    slot.filter(live).ok_or_else(|| {
        invalid(format!("character {at}, {:?}, has no live instance: {:?}", pose.key, pose.slot))
    })
}

fn norm(v: &[f64; 3]) -> f64 {
    v.iter().map(|c| c * c).sum::<f64>().sqrt()
}

impl Skinned {
    /// Holds `got`, what the pre-pass wrote for `vertex` of `skin` under `palette`, and keeps
    /// the farthest.
    fn vertex(
        &mut self,
        got: &Vertex,
        vertex: &Vertex,
        skin: &SkinVertex,
        palette: &[BoneTransform],
    ) -> core::result::Result<(), String> {
        let want = skin.apply(vertex, palette);
        if got.uv.map(f32::to_bits) != want.uv.map(f32::to_bits) {
            return Err(format!("the texture coordinate is {:?}, not {:?}", got.uv, want.uv));
        }
        let mut sums = [0.0_f64; 3];
        let mut normal = [0.0_f64; 3];
        let mut normal_sums = [0.0_f64; 3];
        for (&joint, &weight) in skin.joints.iter().zip(&skin.weights) {
            if weight == 0 {
                continue;
            }
            let share = f64::from(weight) / 255.0;
            for (r, row) in palette[usize::from(joint)].rows.iter().enumerate() {
                let row = row.map(f64::from);
                let of = |v: [f32; 3]| (0..3).map(move |k| row[k] * f64::from(v[k]));
                let position: f64 = of(vertex.position).map(f64::abs).sum();
                sums[r] += share * (position + row[3].abs());
                normal[r] += share * of(vertex.normal).sum::<f64>();
                normal_sums[r] += share * of(vertex.normal).map(f64::abs).sum::<f64>();
            }
        }
        for (r, sum) in sums.into_iter().enumerate() {
            if sum.is_nan() || sum >= REACH {
                return Err(format!("the position's sum is {sum} m, not under {REACH}"));
            }
            let off = (f64::from(got.position[r]) - f64::from(want.position[r])).abs();
            let most = POSITION_UNITS * UNIT * sum;
            if off.is_nan() || off > most {
                let (got, want) = (got.position, want.position);
                return Err(format!(
                    "the position is {got:?}, the host's {want:?}: {off:e} off, past {most:e}"
                ));
            }
            if sum > 0.0 {
                self.position = self.position.max(off / (UNIT * sum));
            }
        }
        let (length, whole) = (norm(&normal), norm(&normal_sums));
        if whole == 0.0 {
            if got.normal != vertex.normal {
                let (got, own) = (got.normal, vertex.normal);
                return Err(format!("the normal is {got:?}, not the vertex's own, {own:?}"));
            }
        } else if length < NORMAL_FLOOR * whole {
            return Err(format!("the normal's sum is {length:e} of its parts' {whole:e}"));
        } else {
            let scale = UNIT * whole / length;
            for (got, want) in got.normal.into_iter().zip(want.normal) {
                let off = (f64::from(got) - f64::from(want)).abs();
                if off.is_nan() || off > NORMAL_UNITS * scale {
                    return Err(format!("a normal's component is {got}, the host's {want}"));
                }
                self.normal = self.normal.max(off / scale);
            }
        }
        self.vertices += 1;
        Ok(())
    }
}
