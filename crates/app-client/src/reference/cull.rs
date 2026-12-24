//! How many instances a fixed frame's cull drew, held to the host's count of the same instances
//! in the same view: `ViewData::cull`'s rule in 64-bit floats, at `ViewData::margin`'s margins.
//! A picture says of an instance that it is drawn only where a pixel of it is compared; the
//! count says it of all of them together.

use lactose_asset_api::AssetHandle;
use lactose_core::Result;
use lactose_math::render::RenderPosition;
use lactose_renderer::{InstancePlace, Mesh, ViewData};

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
}

impl Culled {
    /// Adds one instance, live and of the resident mesh `mesh`, to what the host allows.
    fn add(&mut self, view: &ViewData, place: &InstancePlace, fraction: f32, mesh: &Mesh) {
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
        // The coarsest level has the least switch, so an instance past its distance is past
        // every level's, and one inside it is drawn at some level.
        let switch = mesh.levels.last().map_or(0.0, |level| f64::from(level.switch));
        let reach = if switch > 0.0 { r * f64::from(view.lod_scale) / switch } else { f64::MAX };
        // How far the instance is inside each boundary, and the boundary's margin.
        let margin = view.margin(place, mesh.radius);
        let planes = view.planes.iter().zip(margin.planes).map(|(plane, margin)| {
            let [x, y, z, d] = plane.map(f64::from);
            (x * c[0] + y * c[1] + z * c[2] + d + r, f64::from(margin))
        });
        let distance = reach.min(f64::from(view.range)) - away;
        let boundaries = planes.chain([(distance, f64::from(margin.distance))]);
        let (mut sure, mut maybe) = (true, true);
        for (inside, margin) in boundaries {
            sure &= inside > margin;
            maybe &= inside >= -margin;
        }
        self.sure += u32::from(sure);
        self.within += u32::from(maybe && !sure);
    }
}

/// Holds the instances `frame`'s cull drew at `fraction` to the host's count of `instances`:
/// every live instance of the frame as the device's line places it, with its mesh, each of a mesh
/// with bones skinned.
///
/// # Errors
///
/// `InvalidData` with the two counts and how many instances are within a margin, where the
/// device's is not the host's for any outcome of those; and an instance's own error.
pub fn held(
    frame: &StreamedFrame,
    fraction: f32,
    instances: impl IntoIterator<Item = Result<(InstancePlace, AssetHandle<Mesh>)>>,
) -> Result<Culled> {
    let mut culled = Culled { instances: frame.cull.instances, ..Culled::default() };
    let mut given = 0;
    for instance in instances {
        let (place, mesh) = instance?;
        culled.add(&frame.view, &place, fraction, &mesh);
        given += 1;
    }
    let Culled { instances, sure, within } = culled;
    if (sure..=sure + within).contains(&instances) {
        return Ok(culled);
    }
    Err(invalid(format!(
        "the cull drew {instances} instances of {given}, where the host's rule draws {sure} and \
         may draw {within} more within its margin"
    )))
}
