//! The reference of a frame over the GPU scene (criterion 1(c) of the milestone 3 plan):
//! the static instances the frame's regions placed, their cooked meshes' triangles
//! rasterised on the host in 64-bit floats, and each pixel shaded by the renderer's own
//! public functions. The rasteriser knows no material and the shading no edge, so a surface
//! the reference learns to shade later changes nothing of the first.

use std::collections::HashMap;

use lactose_asset_api::{Asset, AssetHandle, AssetId, AssetVersion};
use lactose_core::Result;
use lactose_renderer::{
    GBufferTexel, InstancePlace, LightHeader, LightRecord, LightSet, Material, MaterialRecord,
    Mesh, Pipeline, SceneInstance, StaticBlock, SurfaceInput, SurfaceSample, ViewData,
};
use lactose_rhi_api::Extent;
use lactose_terrain::HeightTile;

use super::cull::{self, Culled};
use super::{Expected, Side, bits, invalid, project, side, window_area};
use crate::render::{RegionLines, StreamedFrame};

/// The least share of a hit's `w` by which the hit behind it must be farther: where two
/// triangles are nearer to each other than that, the reference cannot name the one the depth
/// test keeps.
const APART: f64 = 1e-3;

/// A triangle as the frame's projection leaves it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Triangle {
    /// Each corner in the framebuffer's pixels, from its top left.
    pub window: [[f64; 2]; 3],
    /// Each corner's clip `w`, its distance along the view.
    pub w: [f64; 3],
}

/// Where a pixel's centre meets a triangle's plane.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hit {
    /// The triangle, by its index in the slice rasterised.
    pub triangle: usize,
    /// The clip `w` there.
    pub w: f64,
    /// Each corner's weight there, in the triangle's own plane: they sum to one.
    pub weights: [f64; 3],
}

/// What a pixel's centre meets, at decision 5.1's margin.
#[derive(Clone, PartialEq, Debug)]
pub struct Cover {
    /// The nearest triangle the centre is inside by the margin.
    pub inside: Option<Hit>,
    /// The triangles it is within the margin of an edge of.
    pub near: Vec<Hit>,
}

/// The cover of each pixel of `extent`, row by row from the top left.
///
/// # Errors
///
/// `InvalidData` for a triangle of a pixel or less, and for a pixel surely inside two
/// triangles too near each other for the reference to say which is before the other.
pub fn rasterise(triangles: &[Triangle], extent: Extent) -> Result<Vec<Cover>> {
    for (at, triangle) in triangles.iter().enumerate() {
        if window_area(&triangle.window).abs() <= 1.0 {
            return Err(invalid(format!("triangle {at} covers a pixel or less")));
        }
    }
    let mut out = Vec::with_capacity((extent.width * extent.height) as usize);
    for py in 0..extent.height {
        for px in 0..extent.width {
            let centre = [f64::from(px) + 0.5, f64::from(py) + 0.5];
            let mut inside: Vec<Hit> = Vec::new();
            let mut near = Vec::new();
            for (at, triangle) in triangles.iter().enumerate() {
                match side(&triangle.window, centre) {
                    Side::Inside => inside.push(hit(at, triangle, centre)),
                    Side::Margin => near.push(hit(at, triangle, centre)),
                    Side::Outside => {}
                }
            }
            inside.sort_by(|a, b| a.w.total_cmp(&b.w));
            if let [first, second, ..] = inside[..]
                && second.w - first.w <= APART * first.w
            {
                return Err(invalid(format!(
                    "pixel ({px}, {py}) lies inside triangles {} and {} at one depth",
                    first.triangle, second.triangle
                )));
            }
            out.push(Cover { inside: inside.first().copied(), near });
        }
    }
    Ok(out)
}

/// Where `centre` meets the plane of `triangle`, number `at`: the weights in the window,
/// each over its corner's `w`, made to sum to one.
pub(super) fn hit(at: usize, triangle: &Triangle, centre: [f64; 2]) -> Hit {
    let [a, b, c] = triangle.window;
    let area = window_area(&triangle.window);
    let window = [[centre, b, c], [a, centre, c], [a, b, centre]];
    let over: [f64; 3] = core::array::from_fn(|k| window_area(&window[k]) / area / triangle.w[k]);
    let w = 1.0 / over.iter().sum::<f64>();
    Hit { triangle: at, w, weights: over.map(|share| share * w) }
}

/// What shades a triangle: its material, and its corners' normals along the world's axes.
struct Surface {
    /// The instance it is of, by its place in [`Reference::surely`].
    instance: usize,
    material: MaterialRecord,
    normals: [[f64; 3]; 3],
    /// Whether the eye sees the back of a two-sided triangle.
    back: bool,
}

/// The bytes of `surface` at `hit` of `pixel`, lit by `LightSet::NONE`: no light, no ambient
/// radiance and an exposure of one.
fn shade(
    surface: &Surface,
    hit: &Hit,
    view: &ViewData,
    extent: Extent,
    pixel: [u32; 2],
) -> Result<[u8; 4]> {
    let mut sample = sample_of(&surface.material, &surface.normals, hit.weights);
    if surface.back {
        sample.normal = sample.normal.map(|c| -c);
    }
    let LightSet { ambient, exposure, .. } = LightSet::NONE;
    let header = LightHeader { count: 0, ambient, exposure };
    display(&sample, hit.w, view, extent, pixel, &header, &[])
}

/// The sample of `material`, its textures the renderer's defaults, where the corners' `normals`
/// have `weights`: the front face's.
pub(super) fn sample_of(
    material: &MaterialRecord,
    normals: &[[f64; 3]; 3],
    weights: [f64; 3],
) -> SurfaceSample {
    let normal: [f64; 3] = core::array::from_fn(|axis| {
        normals.iter().zip(weights).map(|(normal, weight)| normal[axis] * weight).sum()
    });
    let length = normal.iter().map(|c| c * c).sum::<f64>().sqrt();
    // What the default textures sample: white, and the flat normal, which reads neither
    // tangent of the frame.
    let input = SurfaceInput {
        base: [1.0; 4],
        normal: [128_u8, 128, 255].map(|byte| f32::from(byte) / 255.0),
        surface: [1.0; 3],
        emissive: [1.0; 3],
        frame: [[0.0; 3], [0.0; 3], normal.map(|c| (c / length) as f32)],
    };
    material.sample(&input)
}

/// The bytes of a pixel whose surface is `sample` at the clip `w`, by the renderer's public
/// functions: the sample packed into the G-buffer and read back from it, lit by `records` under
/// `header` at the point the lighting stage rebuilds, and encoded for the display.
pub(super) fn display(
    sample: &SurfaceSample,
    w: f64,
    view: &ViewData,
    extent: Extent,
    pixel: [u32; 2],
    header: &LightHeader,
    records: &[LightRecord],
) -> Result<[u8; 4]> {
    let texel = GBufferTexel::pack(sample, [0.0; 2], w as f32);
    let read = texel
        .surface()
        .ok_or_else(|| invalid(format!("pixel {pixel:?} packs a texel that holds no surface")))?;
    let point = view.surface_point(extent, pixel, texel.distance);
    Ok(header.display(read.lit(point, view, header, records)))
}

/// The reference of one frame.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reference {
    /// What each pixel is held to, row by row from the top left.
    pub expected: Vec<Expected>,
    /// How many pixels are surely each static instance's: region by region in ascending
    /// order, and in a region in its block's order.
    pub surely: Vec<usize>,
}

/// One region's assets by their ID.
pub(super) struct Assets<'a>(pub(super) &'a RegionLines);

impl Assets<'_> {
    pub(super) fn get<T: Asset>(&self, id: AssetId) -> Result<AssetHandle<T>> {
        let handle = self.0.assets.iter().find(|handle| handle.id() == id);
        handle.and_then(|handle| handle.clone().downcast::<T>().ok()).ok_or_else(|| {
            let (region, id) = (self.0.region.0, id.to_bits());
            invalid(format!("region {region}'s set has no asset {id:#018x} the reference reads"))
        })
    }

    /// The set's static block, if it has one.
    fn block(&self) -> Result<Option<AssetHandle<StaticBlock>>> {
        let block = self.0.assets.iter().find(|handle| handle.kind() == StaticBlock::KIND);
        block.map(|handle| self.get(handle.id())).transpose()
    }
}

/// Holds the lines the device has of `frame`'s regions to what the regions' blocks say an
/// arrival writes (`SceneInstance::of_static`): each live, its placements, its scale and its
/// flags bit for bit, and its mesh's index one for each mesh and no two meshes'. Returns how
/// many instances there are.
///
/// # Errors
///
/// `InvalidData` naming the first slot that differs, a region with more or fewer lines than
/// its block has instances, or an asset the region's set does not hold.
pub fn held_to_blocks(frame: &StreamedFrame) -> Result<usize> {
    let mut held = 0;
    let mut meshes: HashMap<(AssetId, AssetVersion), u32> = HashMap::new();
    let mut indices: HashMap<u32, (AssetId, AssetVersion)> = HashMap::new();
    for region in &frame.regions {
        let assets = Assets(region);
        let block = assets.block()?;
        let count = block.as_ref().map_or(0, |block| block.instances.len());
        if count != region.records.len() {
            let (region, lines) = (region.region.0, region.records.len());
            return Err(invalid(format!(
                "region {region} has {lines} lines for {count} instances"
            )));
        }
        let Some(block) = block else { continue };
        for (at, (instance, record)) in block.instances.iter().zip(&region.records).enumerate() {
            let slot = region.first as usize + at;
            let expected = SceneInstance::of_static(instance, record.place.mesh);
            let tag = |place: &InstancePlace| (place.scale.to_bits(), place.flags, place.skin);
            if bits(record) != bits(&expected) || tag(&record.place) != tag(&expected.place) {
                return Err(invalid(format!(
                    "slot {slot}: the arrival wrote {record:?}, the block has {expected:?}"
                )));
            }
            let id = block.meshes[instance.mesh as usize].id();
            let mesh = (id, assets.get::<Mesh>(id)?.version());
            let index = record.place.mesh;
            if index == InstancePlace::NO_MESH
                || *meshes.entry(mesh).or_insert(index) != index
                || *indices.entry(index).or_insert(mesh) != mesh
            {
                let id = id.to_bits();
                return Err(invalid(format!(
                    "slot {slot}: the arrival named mesh {index} for the mesh {id:#018x}"
                )));
            }
        }
        held += count;
    }
    Ok(held)
}

/// Holds how many of the static instances of `frame`'s regions its cull drew at `fraction` to
/// [`cull::held`], each placed by the line the device has of it. A frame with a live dynamic
/// instance, or with one of a mesh with bones, is not one it counts.
///
/// # Errors
///
/// `InvalidData` for a count that is not the host's, and for an asset the region's set does not
/// hold.
pub fn held_to_cull(frame: &StreamedFrame, fraction: f32) -> Result<Culled> {
    let mut instances = Vec::new();
    for region in &frame.regions {
        let assets = Assets(region);
        let Some(block) = assets.block()? else { continue };
        for (instance, record) in block.instances.iter().zip(&region.records) {
            let mesh = assets.get::<Mesh>(block.meshes[instance.mesh as usize].id());
            instances.push(mesh.map(|mesh| (record.place, mesh)));
        }
    }
    cull::held(frame, fraction, instances)
}

/// The reference image of `frame` over `extent`, drawn at `fraction`: every triangle of every
/// static instance, placed by the line the device has of it as the vertex stage places it,
/// rasterised and shaded. What the reference does not draw is refused and never left out:
/// a light, a height tile, a texture, a mesh with bones or with more than one level, and a
/// pipeline that tests alpha or deforms.
///
/// # Errors
///
/// `InvalidData` for a frame the reference does not hold a device to: what it does not draw,
/// a vertex outside the depth range or outside [`MARGIN`](super::MARGIN)'s premises, and
/// [`rasterise`]'s.
pub fn reference(frame: &StreamedFrame, fraction: f32, extent: Extent) -> Result<Reference> {
    if frame.lights.is_some_and(|lights| lights.given > 0) {
        return Err(invalid("the reference shades no light".to_owned()));
    }
    let mut drawn = Drawn { frame, fraction, extent, triangles: Vec::new(), surfaces: Vec::new() };
    let mut instances = 0;
    for region in &frame.regions {
        if region.assets.iter().any(|handle| handle.kind() == HeightTile::KIND) {
            let region = region.region.0;
            return Err(invalid(format!("region {region} has a tile: the reference draws none")));
        }
        let assets = Assets(region);
        let Some(block) = assets.block()? else { continue };
        for (at, (instance, record)) in block.instances.iter().zip(&region.records).enumerate() {
            let mesh = assets.get::<Mesh>(block.meshes[instance.mesh as usize].id())?;
            let slot = region.first as usize + at;
            drawn.instance(&assets, (slot, instances), record, &mesh)?;
            instances += 1;
        }
    }
    let Drawn { triangles, surfaces, .. } = drawn;
    let mut surely = vec![0; instances];
    let mut expected = Vec::with_capacity((extent.width * extent.height) as usize);
    for (at, cover) in (0..).zip(rasterise(&triangles, extent)?) {
        let pixel = [at % extent.width, at / extent.width];
        let colour = |hit: &Hit| shade(&surfaces[hit.triangle], hit, &frame.view, extent, pixel);
        let inside = cover.inside.as_ref().map(colour).transpose()?;
        expected.push(match (inside, cover.inside) {
            (Some(colour), Some(hit)) if cover.near.is_empty() => {
                surely[surfaces[hit.triangle].instance] += 1;
                Expected::Drawn(colour)
            }
            (None, _) if cover.near.is_empty() => Expected::Clear,
            (inside, _) => {
                let near = cover.near.iter().map(colour).collect::<Result<_>>()?;
                Expected::Either { inside, near }
            }
        });
    }
    Ok(Reference { expected, surely })
}

/// The triangles of a frame's instances as they are placed, each with what shades it.
struct Drawn<'a> {
    frame: &'a StreamedFrame,
    fraction: f32,
    extent: Extent,
    triangles: Vec<Triangle>,
    surfaces: Vec<Surface>,
}

impl Drawn<'_> {
    /// Adds the triangles of `mesh` placed by the line `record` of `slot`, number `instance` of
    /// the frame, but for the back faces a one-sided pipeline does not draw.
    fn instance(
        &mut self,
        assets: &Assets<'_>,
        (slot, instance): (usize, usize),
        record: &SceneInstance,
        mesh: &Mesh,
    ) -> Result<()> {
        if mesh.bones > 0 || mesh.levels.len() != 1 {
            return Err(invalid(format!("slot {slot}'s mesh has bones or a second level")));
        }
        let view = &self.frame.view;
        let Some(drawn) = record.drawn(self.fraction, view.camera.cell) else { return Ok(()) };
        let origin = drawn.transform.apply([0.0; 3]).map(f64::from);
        let turned = |normal: [f32; 3]| -> [f64; 3] {
            let tip = drawn.transform.apply(normal).map(f64::from);
            core::array::from_fn(|axis| tip[axis] - origin[axis])
        };
        let material = |id: AssetId| {
            record_of(&*assets.get::<Material>(id)?).ok_or_else(|| {
                invalid(format!("the material {:#018x} has a texture", id.to_bits()))
            })
        };
        let materials: Vec<MaterialRecord> =
            mesh.materials.iter().map(|named| material(named.id())).collect::<Result<_>>()?;
        let mut clusters = mesh.clusters.iter();
        let mut vertices = &mesh.vertices[..];
        let mut indices = mesh.indices.as_chunks::<3>().0;
        for part in &mesh.parts {
            let pipeline = part.pipeline;
            if pipeline.has(Pipeline::ALPHA_TESTED) || pipeline.has(Pipeline::VERTEX_DEFORMED) {
                return Err(invalid(format!("slot {slot}'s pipeline tests alpha or deforms")));
            }
            for cluster in clusters.by_ref().take(part.clusters as usize) {
                let own;
                let triangles;
                (own, vertices) = vertices.split_at(cluster.vertices as usize);
                (triangles, indices) = indices.split_at(cluster.triangles as usize);
                for corners in triangles {
                    let corners = corners.map(|corner| own[usize::from(corner)]);
                    let points = corners.map(|vertex| drawn.apply(vertex.position));
                    let back = faces_away(&points, view.eye);
                    if back && !pipeline.has(Pipeline::TWO_SIDED) {
                        continue;
                    }
                    let mut placed = Triangle { window: [[0.0; 2]; 3], w: [0.0; 3] };
                    for (k, point) in points.into_iter().enumerate() {
                        (placed.window[k], placed.w[k]) =
                            project(slot, point, &view.camera, self.extent)?;
                    }
                    self.triangles.push(placed);
                    let material = materials[cluster.material as usize];
                    let normals = corners.map(|vertex| turned(vertex.normal));
                    self.surfaces.push(Surface { instance, material, normals, back });
                }
            }
        }
        Ok(())
    }
}

/// Whether the front of the triangle `points`, the side its corners run anticlockwise on, is
/// turned from `eye`.
fn faces_away(points: &[[f32; 3]; 3], eye: [f32; 3]) -> bool {
    let [a, b, c] = points.map(|point| point.map(f64::from));
    let less = |p: [f64; 3], q: [f64; 3]| -> [f64; 3] { core::array::from_fn(|i| p[i] - q[i]) };
    let (u, v, to_eye) = (less(b, a), less(c, a), less(eye.map(f64::from), a));
    let normal = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    normal.iter().zip(to_eye).map(|(n, e)| n * e).sum::<f64>() < 0.0
}

/// The record the material table holds of `material`, its texture words left zero: what
/// `MaterialRecord::sample` reads of it. `None` for a material with a texture.
pub(super) fn record_of(material: &Material) -> Option<MaterialRecord> {
    material.textures.iter().all(Option::is_none).then_some(MaterialRecord {
        base_colour: material.base_colour,
        emissive: material.emissive,
        alpha_cutoff: material.alpha_cutoff,
        metallic: material.metallic,
        roughness: material.roughness,
        normal_scale: material.normal_scale,
        occlusion: material.occlusion,
        textures: [0; 4],
        surface: material.surface,
    })
}
