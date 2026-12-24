//! The reference of a frame of the walk (criterion 5(b)): the terrain's triangles as the
//! clipmap draws them, each character's as the host skins it under the palette the pose handed
//! over, rasterised in 64-bit floats at decision 5.1's margin and lit by the frame's lights
//! through the renderer's public functions. The device's image is held to it within
//! `LIT_TOLERANCE` in each channel (`README.md`, "The walk's picture").
//!
//! The rasteriser goes triangle by triangle over the pixels each may touch, since the frame has
//! two million of them and three million pixels, where [`super::scene`]'s goes pixel by pixel.

use lactose_asset_api::{Asset, AssetHandle, AssetId, UntypedHandle};
use lactose_core::Result;
use lactose_math::render::RenderPosition;
use lactose_renderer::{
    CameraData, GBufferTexel, LIT_TOLERANCE, LightBin, LightHeader, LightRecord, LightSet,
    Material, MaterialRecord, Mesh, Pipeline, PlacedLight, SceneInstance, SurfaceSample, Vertex,
    ViewData,
};
use lactose_rhi_api::Extent;
use lactose_terrain::{HeightTile, TerrainSurface, clipmap};

use super::cull::{self, Culled};
use super::scene::{Assets, Triangle, display, hit, record_of, sample_of};
use super::skin::{self, Skinned};
use super::{CLEAR, Counts, MARGIN, NEAREST, invalid, window_area};
use crate::render::{LastFrame, RegionLines, StreamedFrame};
use crate::scene::{REGION_SIDE, TERRAIN_SURFACE, TILES};

/// The characters of the walk that must be seen: have a pixel of theirs compared. Most of a
/// walker's pixels lie within the margin of an edge, and some walkers stand behind others, so
/// the picture does not hold every one; [`skin::held`] holds the vertices of each, and
/// [`cull::held`] how much of them is drawn. The least at any instant a fixed run ends on is 65
/// (`README.md`, "The walk's picture").
pub const SEEN: usize = 48;

/// The most compared pixels of a surface at the display's limit, where a difference past it does
/// not show: at the instants a fixed run ends on there are two at most.
const CLAMPED: usize = 16;

/// The unit in the last place of a 32-bit float, against its value: half of it is the most one
/// operation rounds by.
const ROUND: f64 = 1.0 / 16_777_216.0;

/// The most a skinned and placed vertex is from the host's on an axis, in metres. The pre-pass
/// is within `32 · 2^-24 · S` of `SkinVertex::apply`, and [`skin::held`] refuses an `S` of
/// [`skin::REACH`]; the placement's rotation and its sums round a few times at lengths under
/// [`PLACED`].
const VERTEX_OFF: f64 = 5e-5;

/// The length, in metres, that a placed vertex's place on an axis stays under, from the camera's
/// cell.
const PLACED: f32 = 100.0;

/// The most a vertex the rasteriser is given may be from the host's in the window, in pixels:
/// what [`VERTEX_OFF`] and the clip rows' rounding come to, which [`Picture`] computes for every
/// vertex it draws and refuses a frame past.
const WINDOW_OFF: f64 = 0.1;

/// The most a device moves a vertex as it snaps it, in pixels: half a sixteenth on each axis,
/// the coarsest grid Vulkan allows. With [`WINDOW_OFF`] it stays within [`MARGIN`], which holds a
/// pixel's coverage; [`SHADED_OFF`] holds its shading.
const SNAPPED: f64 = 0.044_194_173_824_159_22;

const _: () = assert!(WINDOW_OFF + SNAPPED < MARGIN);

/// How far a device may move a facet under a pixel's centre, in pixels: [`SNAPPED`], and what
/// [`VERTEX_OFF`] and the clip rows' rounding come to, under 0.0063 at the instants a fixed run
/// ends on. [`Picture`] refuses a character's triangle where they come to more than is left here.
const SHADED_OFF: f64 = 0.051;

/// The most the depth test's value of a fragment is from its plane's, beside what moving the
/// plane does: the division, the interpolation and the store of a 32-bit float below one.
const DEPTH_OFF: f64 = 4.0 * ROUND;

/// What a [`Picture`] holds a pixel to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shown {
    /// Within the margin of the edge of a triangle that may be the nearest: not compared.
    Margin,
    /// Inside two triangles whose depths the device may round either way: not compared.
    OneDepth,
    /// Outside every triangle: the clear colour.
    Clear,
    /// The terrain's.
    Terrain([u8; 4]),
    /// The character's of this number, in the order they were drawn.
    Character(u32, [u8; 4]),
}

impl Shown {
    /// The bytes a compared pixel is held to.
    fn bytes(&self) -> Option<[u8; 4]> {
        match *self {
            Self::Margin | Self::OneDepth => None,
            Self::Clear => Some(CLEAR),
            Self::Terrain(bytes) | Self::Character(_, bytes) => Some(bytes),
        }
    }

    /// The bytes of a compared pixel of a surface.
    fn lit(&self) -> Option<[u8; 4]> {
        self.bytes().filter(|_| *self != Self::Clear)
    }
}

/// What the two comparisons of a frame of the walk found, neither with a pixel or a vertex past
/// its bound.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Walk {
    /// The skinning pre-pass's output against the host's.
    pub skinned: Skinned,
    /// The pixels compared on the terrain.
    pub terrain: usize,
    /// Those of them with a channel past `LIT_TOLERANCE`. Ground no light reaches is black, as
    /// the clear is, so the others do not say that a device drew any.
    pub lit: usize,
    /// The pixels compared on characters.
    pub characters: usize,
    /// The pixels compared with the clear colour.
    pub clear: usize,
    /// The pixels within the margin of an edge, not compared.
    pub margin: usize,
    /// The pixels two triangles share at one depth, not compared.
    pub one_depth: usize,
    /// The distinct characters with a pixel compared.
    pub seen: usize,
    /// The greatest difference in a channel of a compared pixel.
    pub worst: u8,
    /// The compared pixels of a surface with a channel at the display's greatest value, whose
    /// difference past it the image cannot show.
    pub clamped: usize,
    /// The greatest difference in a channel between a compared pixel of a surface and the one
    /// beside it, across and down.
    pub steps: [u8; 2],
    /// The characters the device's cull drew, against the host's.
    pub culled: Culled,
}

impl Walk {
    /// The three counts [`super::compare`] gives.
    #[must_use]
    pub fn counts(&self) -> Counts {
        let drawn = self.terrain + self.characters;
        Counts { drawn, clear: self.clear, margin: self.margin + self.one_depth }
    }

    /// Refuses a frame that would hold the device to too little, `tiled` of whose regions have a
    /// tile, and with a light in another cell than the camera's where `elsewhere`.
    fn enough(&self, tiled: usize, elsewhere: bool) -> Result<()> {
        let stepped = self.steps.iter().all(|&step| step > 2 * LIT_TOLERANCE + 1);
        let held = [self.lit, self.characters, self.clear].iter().all(|&count| count > 0);
        let unclamped = self.clamped <= CLAMPED;
        let seen = self.seen >= SEEN;
        if held && tiled == TILES as usize && elsewhere && stepped && unclamped && seen {
            return Ok(());
        }
        Err(invalid(format!(
            "the comparison holds the device to too little: {self:?}, regions with a tile {tiled} \
             of {TILES}, a light in another cell {elsewhere}, characters seen of {SEEN}"
        )))
    }
}

/// Holds `last`, a frame of the walk, to the host's: its skinning pre-pass's output to
/// [`skin::held`], what its cull drew of the characters to [`cull::held`], and its image to the
/// [`Picture`] of its terrain, its characters and its lights.
///
/// # Errors
///
/// `InvalidData` for a frame that differs, for one that would hold the device to too little (a
/// region of the layout without its tile, no pixel compared of the lit terrain, of the characters
/// or of the clear, fewer than [`SEEN`] characters seen, no light outside the camera's cell, more
/// than 16 pixels at the display's limit, or no step between neighbours that a pixel's shift
/// would show), and for one the reference cannot draw.
pub fn held(last: &LastFrame) -> Result<Walk> {
    let streamed = last.streamed.as_ref().ok_or_else(|| invalid("no scene".to_owned()))?;
    let crowd = streamed.crowd.as_ref().ok_or_else(|| invalid("no characters".to_owned()))?;
    let skinned = skin::held(crowd, &last.records, |id| asset(streamed, id))?;
    let characters = crowd.poses.iter().enumerate().map(|(at, pose)| {
        let slot = skin::slot_of(at, pose, &last.records)?;
        Ok((last.records[slot].place, asset(streamed, pose.mesh)?))
    });
    let culled = cull::held(streamed, last.fraction, characters)?;
    let shown = picture(last, &last.records)?.shown(&streamed.placed)?;
    let walk = Walk { skinned, culled, ..compare(&last.pixels, &shown, last.extent)? };
    let cell = streamed.view.camera.cell;
    let elsewhere = streamed.placed.iter().any(|placed| placed.transform.position.cell != cell);
    let tiled = streamed.regions.iter().filter(|region| tiles(region).next().is_some()).count();
    walk.enough(tiled, elsewhere)?;
    Ok(walk)
}

/// The height tiles of `region`'s set.
fn tiles(region: &RegionLines) -> impl Iterator<Item = &UntypedHandle> {
    region.assets.iter().filter(|handle| handle.kind() == HeightTile::KIND)
}

/// The reference of `last`: its regions' tiles, and each character the pose handed over, skinned
/// here, where `placements` have its instance: the device's lines, or extract's.
///
/// # Errors
///
/// `InvalidData` for what the reference does not draw: a static instance, a mesh without bones,
/// with a second level or with a textured material, and a pipeline that is not the opaque,
/// one-sided one; and [`Picture`]'s.
pub fn picture(last: &LastFrame, placements: &[SceneInstance]) -> Result<Picture> {
    let streamed = last.streamed.as_ref().ok_or_else(|| invalid("no scene".to_owned()))?;
    Picture::new(streamed.view, last.extent).frame(last, placements)
}

/// What a device that agrees with the host leaves of [`picture`]'s frame where it snaps each
/// corner to the nearest of `steps` places to a pixel. It has no margin: each pixel is that of
/// the triangle its centre is in. A test holds the pixels [`picture`] compares to it.
///
/// # Errors
///
/// [`picture`]'s.
pub fn snapped(last: &LastFrame, placements: &[SceneInstance], steps: u32) -> Result<Picture> {
    let streamed = last.streamed.as_ref().ok_or_else(|| invalid("no scene".to_owned()))?;
    let steps = Some(f64::from(steps));
    Picture { steps, ..Picture::new(streamed.view, last.extent) }.frame(last, placements)
}

/// The asset `id` of the first region of `frame` whose set holds it.
fn asset<T: Asset>(frame: &StreamedFrame, id: AssetId) -> Result<AssetHandle<T>> {
    let holds = |region: &&_| Assets(region).get::<T>(id).is_ok();
    let region = frame.regions.iter().find(holds);
    region.map_or_else(
        || Err(invalid(format!("no region's set has the asset {:#018x}", id.to_bits()))),
        |region| Assets(region).get(id),
    )
}

/// Holds `pixels`, `extent.width` to a row, to `shown` within `LIT_TOLERANCE` in each channel.
///
/// # Errors
///
/// `InvalidData` with how many pixels are past it, on what, and the first of them.
pub fn compare(pixels: &[[u8; 4]], shown: &[Shown], extent: Extent) -> Result<Walk> {
    if pixels.len() != shown.len() {
        return Err(invalid(format!("{} pixels against {}", pixels.len(), shown.len())));
    }
    let width = extent.width as usize;
    let apart = |a: [u8; 4], b: [u8; 4]| (0..4).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0);
    let mut walk = Walk::default();
    let mut seen = Vec::new();
    let mut wrong = [0_usize; 3];
    let mut first = None;
    for (at, (got, want)) in pixels.iter().zip(shown).enumerate() {
        let kind = match *want {
            Shown::Margin => {
                walk.margin += 1;
                continue;
            }
            Shown::OneDepth => {
                walk.one_depth += 1;
                continue;
            }
            Shown::Clear => 0,
            Shown::Terrain(bytes) => {
                walk.lit += usize::from(bytes[..3].iter().any(|&channel| channel > LIT_TOLERANCE));
                1
            }
            Shown::Character(n, _) => {
                let n = n as usize;
                seen.resize(seen.len().max(n + 1), false);
                seen[n] = true;
                2
            }
        };
        let bytes = want.bytes().expect("a compared pixel");
        *[&mut walk.clear, &mut walk.terrain, &mut walk.characters][kind] += 1;
        let off = apart(*got, bytes);
        walk.worst = walk.worst.max(off);
        if off > LIT_TOLERANCE {
            wrong[kind] += 1;
            first.get_or_insert((at % width, at / width, *got, *want));
        }
        if let Some(lit) = want.lit() {
            walk.clamped += usize::from(lit[..3].contains(&255));
            let beside = [(at % width > 0).then(|| at - 1), at.checked_sub(width)];
            for (step, beside) in walk.steps.iter_mut().zip(beside) {
                let beside = beside.and_then(|beside| shown[beside].lit());
                *step = beside.map_or(*step, |beside| (*step).max(apart(lit, beside)));
            }
        }
    }
    walk.seen = seen.iter().filter(|&&seen| seen).count();
    if let Some((x, y, got, want)) = first {
        let [clear, terrain, characters] = wrong;
        return Err(invalid(format!(
            "past {LIT_TOLERANCE} in a channel at {clear} pixels of the clear, {terrain} of the \
             terrain and {characters} of the characters, the first ({x}, {y}): {got:?}, expected \
             {want:?}"
        )));
    }
    Ok(walk)
}

/// Refuses a base colour that is not at the centre of a texel of the G-buffer: a device may round
/// another way there than the host, by a whole unit of the texel.
fn centred(sample: &SurfaceSample) -> Result<()> {
    let texel = GBufferTexel::pack(sample, [0.0; 2], 1.0);
    let read = texel.surface().map_or([f32::NAN; 3], |read| read.base_colour);
    let near = |(a, b): (f32, f32)| (a - b).abs() <= 1e-6;
    if read.into_iter().zip(sample.base_colour).all(near) {
        return Ok(());
    }
    let colour = sample.base_colour;
    Err(invalid(format!("the base colour {colour:?} is not at a texel's centre")))
}

/// A corner of a triangle under the frame's camera.
#[derive(Clone, Copy)]
struct Corner {
    clip: [f64; 4],
    window: [f64; 2],
    depth: f64,
    /// The most the device's own depth here is from `depth`.
    depth_off: f64,
}

/// A triangle some pixel is nearest to, and what shades it.
struct Drawn {
    triangle: Triangle,
    surface: Surface,
}

#[derive(Clone, Copy)]
enum Surface {
    /// The terrain's, of one normal.
    Terrain(SurfaceSample),
    /// A character's, by its number, its material and its corners' normals.
    Character(u32, MaterialRecord, [[f64; 3]; 3]),
}

/// What a pixel's centre meets.
#[derive(Clone, Copy)]
struct Nearest {
    /// The depth of the nearest triangle it is inside by the margin, the most the device's is
    /// from that, and the triangle's index.
    depth: f64,
    off: f64,
    drawn: u32,
    /// The least depth the device may have of another triangle it is inside.
    other: f64,
    /// The least depth the device may have of a triangle whose edge it is within the margin of.
    edge: f64,
}

impl Nearest {
    const NONE: Self = Self {
        depth: f64::INFINITY,
        off: 0.0,
        drawn: u32::MAX,
        other: f64::INFINITY,
        edge: f64::INFINITY,
    };
}

/// The triangles of a frame as they fall on its pixels.
pub struct Picture {
    view: ViewData,
    extent: Extent,
    drawn: Vec<Drawn>,
    pixels: Vec<Nearest>,
    characters: u32,
    /// Of a picture of [`snapped`], the places to a pixel its corners fall on.
    steps: Option<f64>,
}

impl Picture {
    /// No triangle, from `view` over `extent`.
    #[must_use]
    pub fn new(view: ViewData, extent: Extent) -> Self {
        let pixels = vec![Nearest::NONE; extent.width as usize * extent.height as usize];
        Self { view, extent, drawn: Vec::new(), pixels, characters: 0, steps: None }
    }

    /// Draws the frame `last`, its characters where `placements` have them: see [`picture`].
    fn frame(mut self, last: &LastFrame, placements: &[SceneInstance]) -> Result<Self> {
        let streamed = last.streamed.as_ref().ok_or_else(|| invalid("no scene".to_owned()))?;
        let mut tiles = Vec::new();
        for region in &streamed.regions {
            if !region.records.is_empty() {
                let region = region.region.0;
                return Err(invalid(format!("region {region} has static instances")));
            }
            for handle in self::tiles(region) {
                tiles.push(Assets(region).get::<HeightTile>(handle.id())?);
            }
        }
        self.terrain(&tiles, TERRAIN_SURFACE)?;
        let poses = streamed.crowd.iter().flat_map(|crowd| &crowd.poses);
        for (at, pose) in poses.enumerate() {
            let mesh: AssetHandle<Mesh> = asset(streamed, pose.mesh)?;
            let materials = mesh.materials.iter().map(|named| {
                let record = record_of(&*asset::<Material>(streamed, named.id())?);
                record.ok_or_else(|| invalid("a character's material has a texture".to_owned()))
            });
            let materials: Vec<_> = materials.collect::<Result<_>>()?;
            let vertices = mesh.vertices.iter().zip(&mesh.skin);
            let vertices: Vec<_> =
                vertices.map(|(vertex, skin)| skin.apply(vertex, &pose.bones)).collect();
            let line = &placements[skin::slot_of(at, pose, placements)?];
            self.character(&mesh, &materials, &vertices, line, last.fraction)?;
        }
        Ok(self)
    }

    /// Draws the terrain of `tiles` in `surface`, face by face as the clipmap about the eye has
    /// them (`crates/terrain/README.md`, "The reference").
    ///
    /// # Errors
    ///
    /// A triangle's: see [`Self::character`]. `InvalidData` for a tile of another side than the
    /// client's regions, and for a base colour that is not at the centre of a texel of the
    /// G-buffer.
    pub fn terrain(
        &mut self,
        tiles: &[AssetHandle<HeightTile>],
        surface: TerrainSurface,
    ) -> Result<()> {
        let cell = self.view.camera.cell;
        if tiles.iter().any(|tile| tile.side() != REGION_SIDE) {
            return Err(invalid(format!("a tile's side is not {REGION_SIDE}")));
        }
        let centre = clipmap::centre(RenderPosition { cell, offset: self.view.eye })
            .ok_or_else(|| invalid("no terrain is drawn from the camera's cell".to_owned()))?;
        let sample = SurfaceSample {
            base_colour: surface.base_colour,
            alpha: 1.0,
            normal: [0.0, 1.0, 0.0],
            roughness: surface.roughness,
            emissive: [0.0; 3],
            metallic: 0.0,
            occlusion: 1.0,
            model: SurfaceSample::STANDARD,
        };
        centred(&sample)?;
        for triangle in 0..clipmap::VERTICES / 3 {
            let corner = |n: u32| {
                let vertex = clipmap::vertex(centre, 3 * triangle + n)?;
                let region = clipmap::cell_of(vertex.quad, REGION_SIDE);
                let tile = tiles.iter().find(|tile| tile.cell() == region)?;
                let [x, z] = vertex.point;
                Some((vertex.point, tile.at(x, z)?))
            };
            let (Some(a), Some(b), Some(c)) = (corner(0), corner(1), corner(2)) else { continue };
            // The stage's normal: `(b - a) x (c - a)`, its x and z differences integers.
            let across =
                |(p, h): ([i32; 2], f32)| [(p[0] - a.0[0]) as f32, h - a.1, (p[1] - a.0[1]) as f32];
            let (u, v) = (across(b), across(c));
            let normal =
                [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let length =
                (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
            let sample = SurfaceSample { normal: normal.map(|c| c / length), ..sample };
            let points = [a, b, c].map(|(point, height)| clipmap::relative(point, height, cell));
            self.triangle(points, || Surface::Terrain(sample))
                .map_err(|error| invalid(format!("the terrain's face {triangle}: {error}")))?;
        }
        Ok(())
    }

    /// Draws a character of `mesh`, its vertices skinned to `vertices`, placed by `line` at
    /// `fraction`, and returns its number.
    ///
    /// # Errors
    ///
    /// `InvalidData` for a mesh the reference does not draw, a line that is not live or scales
    /// it, a vertex a hundred metres or more from the camera's cell on an axis, a material whose
    /// base colour is not at the centre of a texel, and a triangle that may be seen with a corner
    /// nearer than [`NEAREST`], or with one the device may put more than a tenth of a pixel from
    /// the host's, or farther than its shading allows for.
    pub fn character(
        &mut self,
        mesh: &Mesh,
        materials: &[MaterialRecord],
        vertices: &[Vertex],
        line: &SceneInstance,
        fraction: f32,
    ) -> Result<u32> {
        let number = self.characters;
        self.characters += 1;
        let what = |what: &str| invalid(format!("character {number}: {what}"));
        if mesh.bones == 0 || mesh.levels.len() != 1 {
            return Err(what("its mesh has no bones or a second level"));
        }
        let placed = line.drawn(fraction, self.view.camera.cell);
        let placed = placed.filter(|placed| placed.scale == 1.0);
        let placed = placed.ok_or_else(|| what("its line is not live, or scales it"))?;
        for material in materials {
            centred(&sample_of(material, &[[0.0, 1.0, 0.0]; 3], [1.0, 0.0, 0.0]))?;
        }
        let origin = placed.transform.apply([0.0; 3]).map(f64::from);
        let points: Vec<_> = vertices.iter().map(|vertex| placed.apply(vertex.position)).collect();
        if !points.iter().flatten().all(|c| c.abs() < PLACED) {
            return Err(what("a vertex is too far from the camera's cell"));
        }
        let turned = |vertex: &Vertex| -> [f64; 3] {
            let tip = placed.transform.apply(vertex.normal).map(f64::from);
            core::array::from_fn(|axis| tip[axis] - origin[axis])
        };
        let mut clusters = mesh.clusters.iter();
        let mut first = 0;
        let mut indices = mesh.indices.as_chunks::<3>().0;
        for part in &mesh.parts {
            let pipeline = part.pipeline;
            let other = [Pipeline::TWO_SIDED, Pipeline::ALPHA_TESTED, Pipeline::VERTEX_DEFORMED];
            if other.into_iter().any(|bit| pipeline.has(bit)) {
                return Err(what("its pipeline is not the opaque, one-sided one"));
            }
            for cluster in clusters.by_ref().take(part.clusters as usize) {
                let triangles;
                (triangles, indices) = indices.split_at(cluster.triangles as usize);
                let material = materials[cluster.material as usize];
                for corners in triangles {
                    let corners = corners.map(|corner| first + usize::from(corner));
                    let normals = || corners.map(|corner| turned(&vertices[corner]));
                    self.triangle(corners.map(|corner| points[corner]), || {
                        Surface::Character(number, material, normals())
                    })
                    .map_err(|error| what(&error.to_string()))?;
                }
                first += cluster.vertices as usize;
            }
        }
        Ok(number)
    }

    /// A corner at `point`, relative to the camera's cell, by the camera's matrix in 64-bit
    /// floats, and the most the device's may be from it in the window, in pixels.
    fn corner(&self, point: [f32; 3]) -> (Corner, f64) {
        let CameraData { clip_from_cell: m, .. } = &self.view.camera;
        let mut clip = [0.0; 4];
        let mut off = [0.0; 4];
        for row in 0..4 {
            let column = |c: usize| f64::from(m[4 * c + row]);
            let products =
                [0, 1, 2].map(|c| column(c) * f64::from(point[c])).into_iter().chain([column(3)]);
            clip[row] = products.clone().sum();
            // Three products and a constant, summed left to right: each product rounds once
            // and is in at most three sums, by half a unit each.
            off[row] = 4.0 * ROUND * products.map(f64::abs).sum::<f64>();
        }
        let [x, y, z, w] = clip;
        let moved = |row: usize| (0..3).map(|c| f64::from(m[4 * c + row]).abs()).sum::<f64>();
        let half = [self.extent.width, self.extent.height].map(|size| f64::from(size) / 2.0);
        let window_off = |axis: usize| {
            let across = off[axis] + VERTEX_OFF * moved(axis);
            let along = off[3] + VERTEX_OFF * moved(3);
            (across + (clip[axis] / w).abs() * along) / w * half[axis]
        };
        let window = [(x / w + 1.0) * half[0], (1.0 - y / w) * half[1]];
        let corner = Corner {
            clip,
            window: self
                .steps
                .map_or(window, |steps| window.map(|at| (at * steps).round() / steps)),
            depth: z / w,
            // A vertex's own error moves its depth along its triangle's plane but for a part
            // under `DEPTH_OFF` at `NEAREST` and beyond.
            depth_off: (off[2] + z / w * off[3]) / w + DEPTH_OFF,
        };
        (corner, window_off(0).hypot(window_off(1)))
    }

    /// Draws the triangle `points`, relative to the camera's cell, where its front, the side its
    /// corners run anticlockwise on, is turned to the eye.
    fn triangle(&mut self, points: [[f32; 3]; 3], surface: impl FnOnce() -> Surface) -> Result<()> {
        let corners = points.map(|point| self.corner(point));
        let clips = corners.map(|(corner, _)| corner.clip);
        // Beyond one plane of the clip volume whole, so in no pixel.
        let beyond = |axis: usize, sign: f64| clips.iter().all(|c| sign * c[axis] > c[3]);
        if (0..2).any(|axis| beyond(axis, 1.0) || beyond(axis, -1.0))
            || clips.iter().all(|c| c[2] < 0.0)
            || beyond(2, 1.0)
        {
            return Ok(());
        }
        let nearest = clips.iter().map(|c| c[3]).fold(f64::INFINITY, f64::min);
        if nearest < NEAREST {
            return Err(invalid(format!("a corner is {nearest} m before the eye, or behind it")));
        }
        let off = corners.iter().map(|(_, off)| *off).fold(0.0, f64::max);
        if off > WINDOW_OFF {
            return Err(invalid(format!("a corner may be {off} of a pixel off")));
        }
        let corners = corners.map(|(corner, _)| corner);
        let window = corners.map(|corner| corner.window);
        let area = window_area(&window);
        let edges = [(1, 2), (2, 0), (0, 1)];
        let long = edges.map(|(from, to)| {
            (window[to][0] - window[from][0]).hypot(window[to][1] - window[from][1])
        });
        let longest = long.into_iter().fold(0.0, f64::max);
        let margin = if self.steps.is_some() { 0.0 } else { MARGIN };
        // A triangle too thin for the host to know which way the device sees it turned: no pixel
        // is inside it by the margin, and one near it may be its.
        let thin = margin > 0.0 && area.abs() <= 2.0 * (WINDOW_OFF + SNAPPED) * longest;
        // The front has a negative area with the window's y down.
        if area >= 0.0 && !thin {
            return Ok(());
        }
        let [across, down] =
            [(0, self.extent.width), (1, self.extent.height)].map(|(axis, size)| {
                let values = window.map(|corner| corner[axis]);
                let low = values.into_iter().fold(f64::INFINITY, f64::min) - margin - 0.5;
                let high = values.into_iter().fold(f64::NEG_INFINITY, f64::max) + margin - 0.5;
                // The pixels whose centres are within the margin of the triangle's bounds.
                let size = f64::from(size);
                (low.ceil().clamp(0.0, size) as usize)
                    ..((high.floor() + 1.0).clamp(0.0, size) as usize)
            });
        if across.is_empty() || down.is_empty() {
            return Ok(());
        }
        let depth_off = corners.iter().map(|corner| corner.depth_off).fold(0.0, f64::max);
        let least = corners.iter().map(|corner| corner.depth).fold(f64::INFINITY, f64::min);
        let edge = least - depth_off;
        // Each corner's weight in the window falls from one by `slope` along the edge's normal.
        let slope: [[f64; 2]; 3] = edges.map(|(from, to)| {
            let (from, to) = (window[from], window[to]);
            [(from[1] - to[1]) / area, (to[0] - from[0]) / area]
        });
        // How the depth of the plane moves with the vertices, a pixel of them at a time.
        let tilt = |axis: usize| -> f64 { (0..3).map(|k| corners[k].depth * slope[k][axis]).sum() };
        let tilt = tilt(0).hypot(tilt(1));
        let inside_off = depth_off + tilt * (WINDOW_OFF.min(off) + SNAPPED);
        let triangle = Triangle { window, w: corners.map(|corner| corner.clip[3]) };
        let mut surface = Some(surface);
        let mut index = 0;
        for py in down {
            for px in across.clone() {
                let centre = [px as f64 + 0.5, py as f64 + 0.5];
                let weights: [f64; 3] = core::array::from_fn(|k| {
                    let from = window[edges[k].0];
                    slope[k][0] * (centre[0] - from[0]) + slope[k][1] * (centre[1] - from[1])
                });
                // The distance from each edge, in pixels, positive inside.
                let distance = |k: usize| weights[k] * area.abs() / long[k];
                let pixel = &mut self.pixels[py * self.extent.width as usize + px];
                if !thin && (0..3).any(|k| distance(k) <= -margin) {
                    continue;
                }
                if thin || (0..3).any(|k| distance(k) < margin) {
                    pixel.edge = pixel.edge.min(edge);
                    continue;
                }
                let depth: f64 = (0..3).map(|k| weights[k] * corners[k].depth).sum();
                if depth >= pixel.depth {
                    pixel.other = pixel.other.min(depth - inside_off);
                    continue;
                }
                if let Some(surface) = surface.take() {
                    let surface = surface();
                    if matches!(surface, Surface::Character(..)) && off > SHADED_OFF - SNAPPED {
                        return Err(invalid(format!("its shading may be {off} of a pixel off")));
                    }
                    index = u32::try_from(self.drawn.len()).expect("fewer triangles than pixels");
                    self.drawn.push(Drawn { triangle, surface });
                }
                pixel.other = pixel.other.min(pixel.depth - pixel.off);
                (pixel.depth, pixel.off, pixel.drawn) = (depth, inside_off, index);
            }
        }
        Ok(())
    }

    /// What each pixel is held to under `lights`, with the ambient and the exposure of a frame
    /// that is given none, row by row from the top left.
    ///
    /// # Errors
    ///
    /// `InvalidData` for a light that makes no record, and for more than a bin holds.
    pub fn shown(&self, lights: &[PlacedLight]) -> Result<Vec<Shown>> {
        let records: Vec<_> = lights.iter().filter_map(LightRecord::of).collect();
        // So no bin can be full.
        const MOST: u32 = LightBin::LIGHTS;
        if records.len() != lights.len() || records.len() > MOST as usize {
            let (lit, given) = (records.len(), lights.len());
            return Err(invalid(format!("{lit} of {given} lights are lit, {MOST} at most")));
        }
        let LightSet { ambient, exposure, .. } = LightSet::NONE;
        let header = LightHeader { count: records.len() as u32, ambient, exposure };
        let shown = |(at, nearest): (usize, &Nearest)| {
            let reach = nearest.depth + nearest.off;
            if nearest.drawn == u32::MAX {
                let clear = nearest.edge == f64::INFINITY;
                return Ok(if clear { Shown::Clear } else { Shown::Margin });
            }
            if nearest.edge <= reach {
                return Ok(Shown::Margin);
            }
            if nearest.other <= reach {
                return Ok(Shown::OneDepth);
            }
            let width = self.extent.width as usize;
            let (x, y) = (at % width, at / width);
            let Drawn { triangle, surface } = &self.drawn[nearest.drawn as usize];
            let pixel = [x as u32, y as u32];
            let shaded = |right: f64, down: f64| {
                let centre = [x as f64 + 0.5 + right, y as f64 + 0.5 + down];
                let hit = hit(nearest.drawn as usize, triangle, centre);
                let sample = match surface {
                    Surface::Terrain(sample) => *sample,
                    Surface::Character(_, material, normals) => {
                        sample_of(material, normals, hit.weights)
                    }
                };
                display(&sample, hit.w, &self.view, self.extent, pixel, &header, &records)
            };
            let bytes = shaded(0.0, 0.0)?;
            // A walker's facet is about a pixel wide with 45 degrees of normal across it, so a
            // device that snaps its corners shades another point of it. Where that alone moves a
            // channel by more than one of the two units, the pixel is not compared.
            if matches!(surface, Surface::Character(..)) && self.steps.is_none() {
                const SLANT: f64 = SHADED_OFF * core::f64::consts::FRAC_1_SQRT_2;
                let sides =
                    [(SHADED_OFF, 0.0), (-SHADED_OFF, 0.0), (0.0, SHADED_OFF), (0.0, -SHADED_OFF)];
                let slants = [(SLANT, SLANT), (SLANT, -SLANT), (-SLANT, SLANT), (-SLANT, -SLANT)];
                for (right, down) in sides.into_iter().chain(slants) {
                    let moved = shaded(right, down)?;
                    if moved.iter().zip(&bytes).any(|(a, b)| a.abs_diff(*b) > 1) {
                        return Ok(Shown::Margin);
                    }
                }
            }
            Ok(match *surface {
                Surface::Terrain(_) => Shown::Terrain(bytes),
                Surface::Character(number, ..) => Shown::Character(number, bytes),
            })
        };
        self.pixels.iter().enumerate().map(shown).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Walk;

    /// A frame at the bound of every floor passes, and one past any of them alone is refused.
    #[test]
    fn each_floor_alone_refuses_a_frame() {
        let walk = Walk {
            lit: 1,
            characters: 1,
            clear: 1,
            seen: 48,
            clamped: 16,
            steps: [6, 6],
            ..Walk::default()
        };
        assert!(walk.enough(16, true).is_ok());
        let past = [
            ("no lit ground", Walk { lit: 0, ..walk }, 16, true),
            ("no pixel of a character", Walk { characters: 0, ..walk }, 16, true),
            ("no clear pixel", Walk { clear: 0, ..walk }, 16, true),
            ("a character too few", Walk { seen: 47, ..walk }, 16, true),
            ("a pixel too many at the limit", Walk { clamped: 17, ..walk }, 16, true),
            ("no step across", Walk { steps: [5, 6], ..walk }, 16, true),
            ("no step down", Walk { steps: [6, 5], ..walk }, 16, true),
            ("a region without its tile", walk, 15, true),
            ("every light in the camera's cell", walk, 16, false),
        ];
        for (what, walk, tiled, elsewhere) in past {
            let error = walk.enough(tiled, elsewhere).expect_err(what).to_string();
            assert!(error.contains("holds the device to too little"), "{what}: {error}");
        }
    }
}
