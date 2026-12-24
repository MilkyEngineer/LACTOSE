//! What a fixed frame's cull drew, held to the host's own cull of the same instances in the same
//! view: `ViewData::cull`'s rule in 64-bit floats, at `ViewData::margin`'s margins. The instances
//! drawn, and the clusters and triangles the frame's draws were made of for them. A picture says
//! of an instance that it is drawn only where a pixel of it is compared; the counts say it of
//! all of them together. They are sums, so what they do not say is which: a cull that drew one
//! instance, or one cluster, in the place of another of as many triangles passes them.

use std::collections::BTreeSet;

use lactose_asset_api::AssetHandle;
use lactose_core::Result;
use lactose_math::render::RenderPosition;
use lactose_renderer::{InstancePlace, Mesh, Pipeline, ViewData};

use super::invalid;
use crate::render::StreamedFrame;

/// What a frame's cull drew, and what the host allows it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Culled {
    /// The instances the device's cull counted as drawn.
    pub instances: u32,
    /// Those the host's rule draws outside every margin.
    pub sure: u32,
    /// Those within a margin of a boundary, which a device may draw or not.
    pub within: u32,
    /// The clusters the cull wrote an entry for.
    pub clusters: u32,
    /// The triangles it reserved for them, of every pipeline.
    pub triangles: u64,
}

/// What an outcome of the cull draws, in the units of `CullCounts`: its instances, its clusters,
/// and its triangles by `Pipeline::index`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
struct Drawn {
    instances: u32,
    clusters: u32,
    triangles: [u32; Pipeline::COUNT],
}

impl Drawn {
    /// One instance of `mesh` at `level`.
    fn at(mesh: &Mesh, level: usize) -> Self {
        let first = mesh.levels[..level].iter().map(|level| level.parts as usize).sum();
        let (before, parts) = mesh.parts.split_at(first);
        let first = before.iter().map(|part| part.clusters as usize).sum();
        let mut clusters = mesh.clusters.iter().skip(first);
        let mut drawn = Self { instances: 1, ..Self::default() };
        for part in &parts[..mesh.levels[level].parts as usize] {
            let own = clusters.by_ref().take(part.clusters as usize);
            drawn.clusters += part.clusters;
            drawn.triangles[part.pipeline.index() as usize] +=
                own.map(|cluster| cluster.triangles).sum::<u32>();
        }
        drawn
    }

    /// The two together. A device's counters are 32 bits wide, and hold a frame's sums.
    fn and(&self, other: &Self) -> Self {
        Self {
            instances: self.instances + other.instances,
            clusters: self.clusters + other.clusters,
            triangles: core::array::from_fn(|at| self.triangles[at] + other.triangles[at]),
        }
    }
}

/// The levels of `mesh`, live and resident at `place`, that a device's cull may draw it at, and
/// `None` where it may draw it at none: the rule's one outcome, and past it either side of each
/// boundary the instance is within the margin of.
fn outcomes(
    view: &ViewData,
    place: &InstancePlace,
    fraction: f32,
    mesh: &Mesh,
) -> Vec<Option<usize>> {
    let relative = |p: &RenderPosition| -> [f64; 3] {
        core::array::from_fn(|axis| {
            let cells = p.cell[axis].wrapping_sub(view.camera.cell[axis]);
            f64::from(cells) * f64::from(RenderPosition::CELL_SIZE) + f64::from(p.offset[axis])
        })
    };
    let (from, to) = (relative(&place.previous), relative(&place.current));
    let c: [f64; 3] =
        core::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * f64::from(fraction));
    let r = f64::from(mesh.radius) * f64::from(place.scale);
    let away = (0..3).map(|axis| (c[axis] - f64::from(view.eye[axis])).powi(2));
    let away = away.sum::<f64>().sqrt();
    // How far the instance is inside each plane and the range, and the boundary's margin.
    let margin = view.margin(place, mesh.radius);
    let near = f64::from(margin.distance);
    let planes = view.planes.iter().zip(margin.planes).map(|(plane, margin)| {
        let [x, y, z, d] = plane.map(f64::from);
        (x * c[0] + y * c[1] + z * c[2] + d + r, f64::from(margin))
    });
    let (mut sure, mut maybe) = (true, true);
    for (inside, margin) in planes.chain([(f64::from(view.range) - away, near)]) {
        sure &= inside > margin;
        maybe &= inside >= -margin;
    }
    if !maybe {
        return vec![None];
    }
    // The finest level whose switch distance the instance is inside is drawn: a level may be
    // where the instance may be inside its own and need not be inside any finer one's.
    let mut levels = Vec::new();
    for (at, level) in mesh.levels.iter().enumerate() {
        let switch = f64::from(level.switch);
        let reach = if switch > 0.0 { r * f64::from(view.lod_scale) / switch } else { f64::MAX };
        if reach - away >= -near {
            levels.push(Some(at));
        }
        if reach - away > near {
            if !sure {
                levels.push(None);
            }
            return levels;
        }
    }
    levels.push(None);
    levels
}

/// Holds what `frame`'s cull drew at `fraction` to the host's cull of `instances`: every live
/// instance of the frame as the device's line places it, with its mesh, each of a mesh with
/// bones skinned. The instances drawn, the entries their clusters took and the triangles
/// reserved in each pipeline are together what the host's rule comes to for one outcome of each
/// instance, so an instance within a margin that is counted has its clusters too; and the cull
/// had room for all it drew, in this frame and in every one of the run before it.
///
/// The totals the outcomes come to are all kept: one more for each instance within a margin where
/// the meshes are alike, as a walk's and the reduced scene's are, and up to twice as many where
/// they are not.
///
/// # Errors
///
/// `InvalidData` with the device's count and the host's where no outcome gives it, and with the
/// frames that dropped anything; and an instance's own error.
pub fn held(
    frame: &StreamedFrame,
    fraction: f32,
    instances: impl IntoIterator<Item = Result<(InstancePlace, AssetHandle<Mesh>)>>,
) -> Result<Culled> {
    let mut totals = BTreeSet::from([Drawn::default()]);
    let mut given = 0;
    for instance in instances {
        let (place, mesh) = instance?;
        let drawn = outcomes(&frame.view, &place, fraction, &mesh).into_iter();
        let drawn = drawn.map(|level| level.map_or(Drawn::default(), |at| Drawn::at(&mesh, at)));
        let drawn: Vec<_> = drawn.collect();
        totals = totals.iter().flat_map(|sum| drawn.iter().map(|own| sum.and(own))).collect();
        given += 1;
    }
    let cull = &frame.cull;
    let instances = cull.instances;
    // In the order of their instances first.
    let [sure, most] =
        [totals.first(), totals.last()].map(|sum| sum.map_or(0, |sum| sum.instances));
    let within = most - sure;
    totals.retain(|sum| sum.instances == instances);
    if totals.is_empty() {
        return Err(invalid(format!(
            "the cull drew {instances} instances of {given}, where the host's rule draws {sure} \
             and may draw {within} more within its margin"
        )));
    }
    let unplaced: u64 = cull.unplaced.iter().map(|&triangles| u64::from(triangles)).sum();
    if unplaced > 0 {
        return Err(invalid(format!("the cull had no entry for {unplaced} triangles it drew")));
    }
    let mut hold = |what: &str, held: u32, of: &dyn Fn(&Drawn) -> u32| {
        let host: BTreeSet<_> = totals.iter().map(of).collect();
        totals.retain(|sum| of(sum) == held);
        if !totals.is_empty() {
            return Ok(());
        }
        Err(invalid(format!(
            "the cull wrote {held} {what} for its {instances} instances, where the host's have \
             {host:?}"
        )))
    };
    hold("clusters", cull.entries, &|sum| sum.clusters)?;
    for (at, &reserved) in cull.reserved.iter().enumerate() {
        hold(&format!("triangles of pipeline {at}"), reserved, &|sum| sum.triangles[at])?;
    }
    if frame.overflow_frames > 0 {
        return Err(invalid(format!(
            "the cull dropped triangles for want of room in {} of the run's frames",
            frame.overflow_frames
        )));
    }
    let triangles = cull.reserved.iter().map(|&triangles| u64::from(triangles)).sum();
    Ok(Culled { instances, sure, within, clusters: cull.entries, triangles })
}
