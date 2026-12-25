//! The lit frame on a device (`README.md`, "The G-buffer's proof" and "The lit image's
//! reference"): the lit image of 16 lights against the reference shaded on the host at pixel
//! centres, within `LIT_TOLERANCE`, with the bin table read back against `LightRecord::bins`;
//! the frame with no light; an empty scene's clear; the overflow of a bin, and the report of
//! the bins that overflowed, of a frame alone and of two in flight; a light and a surface
//! `2^25` cells out; a surface nearer than the first slice's far end; the leaning quads lit
//! on either face; criterion 1(c)'s reduced scene of 64 instances, emissive and
//! exact; the plan's memory for the five targets and the depth with no target read back;
//! and the pipelines made at load, cold and warm, and none after. The binning's time is a
//! measurement, run by name.
//!
//! **The reference** rasterises the scene's triangles in 64-bit floats from the host's own
//! placements and camera, and shades each pixel centre by the host's 32-bit functions:
//! `MaterialRecord::sample`, `GBufferTexel::pack` and `surface`, `ViewData::surface_point`,
//! `SurfaceSample::lit` and `LightHeader::display`. A pixel within a quarter of a pixel of a
//! triangle's edge is not compared.

use std::sync::Arc;

use lactose_asset_api::{AssetId, AssetRef, UntypedHandle};
use lactose_core::Tick;
use lactose_ecs::WorldKind;
use lactose_input_host::{LatestSample, RawSample};
use lactose_math::render::RenderPosition;
use lactose_present_api::{InstanceRow, Light, RenderTransform};
use lactose_render_graph::{
    BufferId, BufferImport, CopyPassDecl, FrameDecl, GraphDesc, ImageId, ImageImport, RenderGraph,
    TransientMemory,
};
use lactose_renderer::{
    CameraLatch, CellTransform, CullShaders, FrameView, GBufferDesc, GBufferTexel, HeapLayout,
    LIT_TOLERANCE, LightBin, LightHeader, LightRecord, LightSet, LightingShaders, Material,
    MaterialRecord, MaterialTexture, Mesh, MeshCluster, MeshLevel, MeshPart, Opened, Pipeline,
    PlacedLight, Projection, RegionArrival, Renderer, RendererDesc, SceneDesc, SceneShaders,
    Shaders, StagePair, SurfaceInput, SurfaceSample, Texture, TextureFormat, TextureUse, Vertex,
    ViewData,
};
use lactose_rhi_api::{
    AddressMode, BufferCopy, BufferDesc, BufferHandle, BufferImageCopy, BufferState, BufferUsage,
    CacheStart, Device, DeviceRequest, Extent, Filter, HEAP_SLOTS_DEFAULT, ImageDesc, ImageHandle,
    ImageMemory, ImageState, ImageUsage, MemoryClass, PipelineStats, Rect, SAMPLERS_DEFAULT,
    SamplerDesc, Sharing, TimelinePoint,
};
use lactose_task::{Executor, JobContext};

use super::{Kept, cooked, make_device, on_metal};
use crate::common::{PATIENCE, REGION, TARGET, executor, in_job, key, world_pass};
use crate::shared::field::{colour, handle, lighting_stages, on, plain, point, position, scalar};

/// Wider than high, so that the bins' columns and rows and `surface_point`'s two axes are
/// each held at a pixel size of their own.
pub(super) const EXTENT: Extent = Extent { width: 96, height: 64 };

pub(super) const PROJECTION: Projection = Projection { fov_y: 1.0, near: 0.1, far: 100.0 };

/// At yaw and pitch zero the eye is this far from the pivot along `+Z`, and looks along
/// `-Z` at the wall through the pivot.
pub(super) const BOOM: f32 = 6.0;

/// The view's range: past every surface and light of the scenes.
pub(super) const RANGE: f32 = 1000.0;

/// The lit target's clear, `shader::CLEAR`, in `TARGET`'s bytes.
pub(super) const LIT_CLEAR: [u8; 4] = [0, 0, 0, 255];

/// The scene's origin: on the boundary between cells 0 and 1 along `x`, so that the camera
/// is in cell 1 and every light left of the pivot is in cell 0, another cell than the
/// camera's.
const ORIGIN: [f64; 3] = [32.0, 0.0, 0.0];

/// The bytes of the bin table.
const BIN_TABLE: u64 = LightBin::COUNT as u64 * LightBin::BYTES as u64;

/// How far a compared pixel's centre is from every edge of every triangle, in pixels:
/// milestone 2's margin (`README.md`, "The lit image's reference").
const MARGIN: f64 = 0.25;

/// The normal texels that lean along `u` and along `v`, as `device::gbuffer`'s.
const LEAN_U: [u8; 4] = [192, 128, 255, 255];
const LEAN_V: [u8; 4] = [128, 192, 255, 255];

// ---- The content ----

/// The linear value whose sRGB encoding is the byte `k`'s centre: a base-colour factor
/// whose `Base` texel the device and `GBufferTexel::pack` store alike.
fn texel_centre(k: u8) -> f32 {
    let c = f64::from(k) / 255.0;
    let linear = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    linear as f32
}

/// A material of factors alone, its base colour the centres of `bytes`.
fn factors(bytes: [u8; 3], metallic: f32, roughness: f32, emissive: [f32; 3]) -> Material {
    let [r, g, b] = bytes.map(texel_centre);
    Material { base_colour: [r, g, b, 1.0], emissive, metallic, roughness, ..plain() }
}

/// A material of no base colour and `emissive` alone: criterion 1(c)'s.
fn emissive(emissive: [f32; 3]) -> Material {
    Material { base_colour: [0.0, 0.0, 0.0, 1.0], emissive, ..plain() }
}

fn texture(texel: [u8; 4]) -> Texture {
    Texture {
        format: TextureFormat::Rgba8Unorm,
        width: 1,
        height: 1,
        mips: 1,
        texels: texel.to_vec(),
    }
}

/// A leaning material: `factors` and `texture`, a normal texture of one texel.
fn leaning(texture: &str) -> Material {
    let sampler = SamplerDesc {
        magnify: Filter::Nearest,
        minify: Filter::Nearest,
        mip: Filter::Nearest,
        address_u: AddressMode::ClampToEdge,
        address_v: AddressMode::ClampToEdge,
    };
    let lean = AssetRef::new(AssetId::from_name(texture));
    let mut material = factors([150, 150, 150], 0.0, 0.5, [0.0; 3]);
    material.normal_scale = 0.75;
    material.textures[TextureUse::Normal.index()] =
        Some(MaterialTexture { texture: lean, sampler });
    material
}

/// A square of `half` metres either side of its origin in the plane `z = 0` facing `+Z`,
/// anticlockwise seen from it, of one part of `axes` and one cluster of `material`; its
/// `u` along `+X` and its `v` along `+Y`.
fn quad(material: &str, axes: u32, half: f32) -> Mesh {
    let corners = [(-half, -half), (half, -half), (half, half), (-half, half)];
    let vertices = corners
        .map(|(x, y)| {
            let uv = [(x + half) / (2.0 * half), (y + half) / (2.0 * half)];
            Vertex { position: [x, y, 0.0], normal: [0.0, 0.0, 1.0], uv }
        })
        .to_vec();
    Mesh {
        radius: half * 1.5,
        bones: 0,
        levels: vec![MeshLevel { switch: 0.0, parts: 1 }],
        parts: vec![MeshPart { pipeline: Pipeline::new(axes).expect("axes"), clusters: 1 }],
        clusters: vec![MeshCluster { vertices: 4, triangles: 2, material: 0 }],
        materials: vec![AssetRef::new(AssetId::from_name(material))],
        vertices,
        indices: vec![0, 1, 2, 0, 2, 3],
        skin: Vec::new(),
    }
}

/// A mesh of the test's: its name, its material's name and material, its axes, its half
/// size, and the normal texel its material reads.
struct Kind {
    mesh: &'static str,
    material: &'static str,
    made: fn() -> Material,
    axes: u32,
    half: f32,
    normal: [u8; 3],
}

const FLAT: [u8; 3] = [128, 128, 255];

const KINDS: [Kind; 12] = [
    Kind {
        mesh: "lit/wall.mesh",
        material: "lit/wall.material",
        made: || factors([186, 150, 120], 0.0, 0.7, [0.0; 3]),
        axes: 0,
        half: 6.0,
        normal: FLAT,
    },
    Kind {
        mesh: "lit/tilted.mesh",
        material: "lit/tilted.material",
        made: || factors([200, 170, 90], 0.8, 0.35, [0.03, 0.01, 0.0]),
        axes: 0,
        half: 1.0,
        normal: FLAT,
    },
    Kind {
        mesh: "lit/back.mesh",
        material: "lit/back.material",
        made: || factors([90, 160, 210], 0.0, 0.5, [0.0, 0.02, 0.04]),
        axes: Pipeline::TWO_SIDED,
        half: 0.8,
        normal: FLAT,
    },
    Kind {
        mesh: "lit/near.mesh",
        material: "lit/wall.material",
        made: || factors([186, 150, 120], 0.0, 0.7, [0.0; 3]),
        axes: 0,
        half: 0.5,
        normal: FLAT,
    },
    Kind {
        mesh: "lit/lean-u.mesh",
        material: "lit/lean-u.material",
        made: || leaning("lit/lean-u.texture"),
        axes: Pipeline::TWO_SIDED,
        half: 1.5,
        normal: [LEAN_U[0], LEAN_U[1], LEAN_U[2]],
    },
    Kind {
        mesh: "lit/lean-v.mesh",
        material: "lit/lean-v.material",
        made: || leaning("lit/lean-v.texture"),
        axes: Pipeline::TWO_SIDED,
        half: 1.5,
        normal: [LEAN_V[0], LEAN_V[1], LEAN_V[2]],
    },
    Kind {
        mesh: "lit/white.mesh",
        material: "lit/white.material",
        made: || emissive([1.0, 1.0, 1.0]),
        axes: 0,
        half: 6.0,
        normal: FLAT,
    },
    Kind {
        mesh: "lit/magenta.mesh",
        material: "lit/magenta.material",
        made: || emissive([1.0, 0.0, 1.0]),
        axes: 0,
        half: 1.2,
        normal: FLAT,
    },
    // Criterion 1(c)'s reduced scene: two sizes of quad and four emissive materials.
    Kind {
        mesh: "lit/red.mesh",
        material: "lit/red.material",
        made: || emissive([1.0, 0.0, 0.0]),
        axes: 0,
        half: 0.35,
        normal: FLAT,
    },
    Kind {
        mesh: "lit/cyan.mesh",
        material: "lit/cyan.material",
        made: || emissive([0.0, 1.0, 1.0]),
        axes: 0,
        half: 0.28,
        normal: FLAT,
    },
    Kind {
        mesh: "lit/yellow.mesh",
        material: "lit/yellow.material",
        made: || emissive([1.0, 1.0, 0.0]),
        axes: 0,
        half: 0.35,
        normal: FLAT,
    },
    Kind {
        mesh: "lit/blue.mesh",
        material: "lit/blue.material",
        made: || emissive([0.0, 0.0, 1.0]),
        axes: 0,
        half: 0.28,
        normal: FLAT,
    },
];

fn kind(mesh: &str) -> &'static Kind {
    KINDS.iter().find(|kind| kind.mesh == mesh).expect("a mesh of the test's")
}

pub(super) fn assets() -> Vec<UntypedHandle> {
    let mut assets = vec![
        handle("lit/lean-u.texture", texture(LEAN_U)),
        handle("lit/lean-v.texture", texture(LEAN_V)),
    ];
    let mut materials = Vec::new();
    for kind in &KINDS {
        if !materials.contains(&kind.material) {
            materials.push(kind.material);
            assets.push(handle(kind.material, (kind.made)()));
        }
        assets.push(handle(kind.mesh, quad(kind.material, kind.axes, kind.half)));
    }
    assets
}

/// A turn of `degrees` about `+Y`.
fn about_y(degrees: f64) -> [f32; 4] {
    let half = degrees.to_radians() / 2.0;
    [0.0, half.sin() as f32, 0.0, half.cos() as f32]
}

const UNTURNED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// An instance of the test's: its mesh, its place in metres from [`ORIGIN`] and its turn.
#[derive(Clone, Copy)]
pub(super) struct Placed {
    pub(super) mesh: &'static str,
    pub(super) at: [f64; 3],
    pub(super) rotation: [f32; 4],
}

/// The reference scene: the wall, the tilted metal quad and the two-sided quad seen from
/// behind.
const SCENE: [Placed; 3] = [
    Placed { mesh: "lit/wall.mesh", at: [0.0; 3], rotation: UNTURNED },
    Placed {
        mesh: "lit/tilted.mesh",
        at: [-1.0, 0.5, 1.5],
        rotation: [0.0, 0.300_705_8, 0.0, 0.953_717],
    },
    Placed {
        mesh: "lit/back.mesh",
        at: [1.4, -0.9, 1.0],
        rotation: [0.0, 0.984_807_8, 0.0, 0.173_648_18],
    },
];

/// The emissive scene's instance brought nearer, and the neighbour it partly hides.
const NEARER: usize = 27;
const HIDDEN: usize = 28;

/// Criterion 1(c)'s reduced scene of 64 instances: eight rows of eight on the wall's plane,
/// each of the four emissive kinds `(column + 2 * row) % 4`, so that no two neighbours,
/// along a row, a column or a diagonal, share a mesh and a material; the instance at row
/// 3, column 3 brought a metre nearer and 0.8 m along `x`, where it hides part of its
/// neighbour to the right and nothing of the rest.
pub(super) fn emissive_scene() -> Vec<Placed> {
    const MESHES: [&str; 4] = ["lit/red.mesh", "lit/cyan.mesh", "lit/yellow.mesh", "lit/blue.mesh"];
    let mut scene: Vec<Placed> = (0..64)
        .map(|n| {
            let (row, column) = (n / 8, n % 8);
            let at = [(column as f64 - 3.5) * 1.2, (3.5 - row as f64) * 0.8, 0.0];
            Placed { mesh: MESHES[(column + 2 * row) % 4], at, rotation: UNTURNED }
        })
        .collect();
    scene[NEARER].at[0] += 0.8;
    scene[NEARER].at[2] = 1.0;
    scene
}

/// The position `at` metres from `origin`, `cells` cells further along `x`.
pub(super) fn placed_at(origin: [f64; 3], at: [f64; 3], cells: i32) -> RenderPosition {
    let mut position = position(core::array::from_fn(|a| origin[a] + at[a]));
    position.cell[0] += cells;
    position
}

pub(super) fn rows(scene: &[Placed], cells: i32) -> Vec<InstanceRow> {
    scene
        .iter()
        .enumerate()
        .map(|(n, placed)| InstanceRow {
            key: key(n as u64 + 1),
            mesh: AssetRef::new(AssetId::from_name(placed.mesh)),
            transform: RenderTransform {
                position: placed_at(ORIGIN, placed.at, cells),
                rotation: placed.rotation,
            },
            no_interpolate: true,
        })
        .collect()
}

/// A light at `at` metres from [`ORIGIN`], `cells` cells further along `x`, unturned: a spot
/// points along `-Z`, at the wall.
pub(super) fn light_at(at: [f64; 3], cells: i32, light: Light) -> PlacedLight {
    let position = placed_at(ORIGIN, at, cells);
    PlacedLight { transform: RenderTransform { position, rotation: UNTURNED }, light }
}

fn spot(rgb: [f64; 3], intensity: f64, range: f64, inner: f64, outer: f64) -> Light {
    Light::spot(colour(rgb), scalar(intensity), scalar(range), scalar(inner), scalar(outer))
}

/// The 16 lights: points and spots, each reaching some compared pixel, some sharing a bin,
/// and the five left of the pivot in cell 0 where the camera's is cell 1.
fn sixteen(cells: i32) -> Vec<PlacedLight> {
    let lights = [
        ([-2.0, 1.5, 0.8], point([1.0, 0.8, 0.6], 1.5, 2.5)),
        ([2.2, 1.8, 0.6], point([0.6, 0.8, 1.0], 1.5, 2.0)),
        ([0.0, -2.0, 1.0], point([1.0, 1.0, 1.0], 1.0, 3.0)),
        ([-1.0, 0.5, 2.2], point([1.0, 0.4, 0.4], 1.0, 2.0)),
        ([1.5, -0.8, 1.8], point([0.4, 1.0, 0.4], 1.0, 1.8)),
        ([-2.5, -1.5, 0.5], point([0.8, 0.8, 0.2], 1.0, 1.5)),
        ([2.8, -2.2, 0.7], point([0.3, 0.6, 1.0], 1.5, 2.2)),
        ([0.3, 2.6, 1.2], point([1.0, 0.6, 1.0], 1.0, 2.4)),
        ([-0.5, 0.0, 0.4], point([1.0, 1.0, 0.8], 2.0, 1.2)),
        ([0.9, 0.9, 0.3], point([0.5, 1.0, 1.0], 2.0, 1.0)),
        ([-1.6, -0.4, 1.4], point([1.0, 0.5, 0.2], 1.0, 2.0)),
        ([0.0, 0.0, 3.0], spot([1.0, 1.0, 1.0], 3.0, 5.0, 0.15, 0.3)),
        ([-2.0, -0.5, 2.5], spot([0.6, 0.9, 1.0], 2.0, 4.0, 0.2, 0.35)),
        ([2.0, 1.0, 2.0], spot([1.0, 0.9, 0.5], 2.0, 4.0, 0.1, 0.25)),
        ([1.0, -2.0, 1.5], spot([0.7, 1.0, 0.7], 2.0, 3.0, 0.3, 0.5)),
        ([-1.2, 2.2, 2.0], spot([1.0, 0.7, 0.9], 2.0, 3.5, 0.25, 0.4)),
    ];
    lights.into_iter().map(|(at, light)| light_at(at, cells, light)).collect()
}

pub(super) fn records(lights: &[PlacedLight]) -> Vec<LightRecord> {
    lights.iter().filter_map(LightRecord::of).collect()
}

// ---- The rig ----

/// A frame's set of lights: the lights, the ambient and the exposure.
#[derive(Clone)]
pub(super) struct Set {
    pub(super) lights: Vec<PlacedLight>,
    pub(super) ambient: [f32; 3],
    pub(super) exposure: f32,
}

pub(super) struct Rig {
    pub(super) renderer: Renderer,
    pub(super) graph: RenderGraph,
    input: LatestSample,
    pub(super) target: ImageHandle,
    extent: Extent,
    tick: u32,
    next: Option<Vec<InstanceRow>>,
    /// The set each frame hands over between its `open` and its `prepare`, if any.
    set: Option<Set>,
    /// The point the next frame's submit waits for, if any.
    gate: Option<TimelinePoint>,
}

/// What a frame read back: the latched view, the lit target's pixels and the bin table
/// where they were read, and the plan's memory for the five targets and the depth.
pub(super) struct Read {
    pub(super) view: ViewData,
    pub(super) pixels: Vec<[u8; 4]>,
    pub(super) bins: Vec<LightBin>,
    memory: [Option<TransientMemory>; 6],
}

/// The heap slots a rig's scene takes: its textures, the two defaults first.
const RIG_SLOTS: u32 = 4;

/// What `Rig::new` makes, and the device's pipeline statistics before and after
/// `with_g_buffer`. The device has one heap, so a rig's scene takes the `RIG_SLOTS` slots
/// after the `rig` rigs before it: the rigs of one test live at once, each written at its
/// first frame, and a later rig's `with_scene` would otherwise write the defaults an earlier
/// rig samples.
fn made(
    device: &Arc<dyn Device>,
    lights: Option<u32>,
    rig: u32,
) -> (Renderer, PipelineStats, PipelineStats) {
    let [scatter, vertex, fragment, tag, vacate, reset, cull, finish, compact, gv, gf] = [
        "renderer/scatter.cs_main",
        "renderer/triangle.vs_main",
        "renderer/triangle.fs_main",
        "renderer/tag.cs_main",
        "renderer/vacate.cs_main",
        "renderer/reset.cs_main",
        "renderer/cull.cs_main",
        "renderer/finish.cs_main",
        "renderer/compact.cs_main",
        "renderer/gbuffer.vs_main",
        "renderer/gbuffer.fs_main",
    ]
    .map(cooked);
    let [dv, df, fv, ff, bin, lv, lf] = lighting_stages();
    let shaders =
        Shaders { scatter: &scatter, vertex: &vertex, fragment: &fragment, target: TARGET };
    // Criterion 1(c)'s 64 instances, a full pass of them and its `begin` and `end`.
    let desc = RendererDesc { instances: 64, rows: 80, regions: 2, shaders: Some(shaders) };
    let cull = CullShaders { reset: &reset, cull: &cull, finish: &finish, compact: &compact };
    let shaders = SceneShaders { tag: &tag, vacate: &vacate, skin: None, cull: Some(cull) };
    let meshes = KINDS.len() as u32;
    let scene = SceneDesc {
        static_instances: 1,
        mesh_records: meshes * 3,
        clusters: meshes,
        vertices: meshes * 4,
        index_bytes: meshes * 6 * 4,
        skin_vertices: 0,
        materials: meshes + 1,
        // The two defaults and the two leaning textures.
        textures: RIG_SLOTS,
        texture_bytes: 64,
        entries: 64,
        triangles: [128; Pipeline::COUNT],
        skinned_vertices: 0,
        palette_bones: 0,
        arrival_bytes: 1 << 16,
        texture_lanes: 1,
        heap: HeapLayout { caller: rig * RIG_SLOTS, transients: 0 },
        shaders: Some(shaders),
    };
    let pair = |vertex, fragment| StagePair { vertex, fragment };
    let lighting = LightingShaders {
        depth_only: pair(&dv, &df),
        forward: pair(&fv, &ff),
        bin: &bin,
        lighting: pair(&lv, &lf),
    };
    let g_buffer = GBufferDesc {
        g_buffer: pair(&gv, &gf),
        lighting: lights.map(|_| lighting),
        lights: lights.unwrap_or(0),
    };
    let before = device.pipeline_stats();
    let renderer =
        Renderer::with_g_buffer(Arc::clone(device), &desc, &scene, &g_buffer).expect("a renderer");
    let after = device.pipeline_stats();
    (renderer, before, after)
}

impl Rig {
    /// A lit rig of a capacity of `lights` lights, its target `extent`, the `rig`th of the
    /// rigs that live at once on `device`.
    pub(super) fn new(device: &Arc<dyn Device>, extent: Extent, lights: u32, rig: u32) -> Self {
        let (renderer, ..) = made(device, Some(lights), rig);
        let graph = RenderGraph::new(Arc::clone(device), &GraphDesc { jobs: 2, plans: 4 })
            .expect("a graph");
        let target = device
            .create_image(&ImageDesc {
                label: "target",
                format: TARGET,
                extent,
                mips: 1,
                layers: 1,
                usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
                memory: ImageMemory::Own,
                sharing: Sharing::Exclusive,
            })
            .expect("a target");
        let input = LatestSample::new();
        Self { renderer, graph, input, target, extent, tick: 0, next: None, set: None, gate: None }
    }

    pub(super) fn device(&self) -> &Arc<dyn Device> {
        self.renderer.device()
    }

    fn open(&mut self) {
        loop {
            match self.renderer.open().expect("a timeline value") {
                Opened::Ready => return,
                Opened::Wait(point) => {
                    assert!(self.device().wait_timeline(point, PATIENCE).expect("a wait"));
                }
                Opened::Unsubmitted => panic!("a torn frame is followed by `torn`"),
            }
        }
    }

    /// A full pass of `rows` for the next frame, of a tick of its own.
    fn pass(&mut self, rows: Vec<InstanceRow>) {
        assert!(self.next.is_none(), "one pass a frame");
        self.next = Some(rows);
    }

    /// Admits the test's region, its set `assets`, and carries frames until nothing is
    /// pending.
    pub(super) fn arrive(
        &mut self,
        ctx: &mut JobContext<'_>,
        pivot: RenderPosition,
        assets: &[UntypedHandle],
    ) {
        self.renderer
            .admit(&RegionArrival { region: REGION, assets })
            .expect("the region is admitted");
        for frame in 0.. {
            if self.renderer.scene_stats().pending == 0 && frame > 0 {
                return;
            }
            self.frame(ctx, pivot, false);
            assert!(frame < 64, "the region arrives within 64 frames");
        }
    }

    /// The next frame opened, written, lit, prepared, declared with the lit target and the
    /// bin table copied out where `read` is set, compiled and recorded; with the readbacks
    /// and the plan's memory for the five and the depth.
    fn record(
        &mut self,
        ctx: &mut JobContext<'_>,
        read: bool,
    ) -> (lactose_render_graph::RecordedFrame, Vec<(BufferHandle, u64)>, [Option<TransientMemory>; 6])
    {
        self.open();
        if let Some(rows) = self.next.take() {
            self.tick += 1;
            world_pass(&self.renderer, WorldKind::Server, Tick(self.tick), true, &rows);
        }
        if let Some(set) = &self.set {
            let set =
                LightSet { lights: &set.lights, ambient: set.ambient, exposure: set.exposure };
            self.renderer.lights(&set).expect("the lights are handed over");
        }
        self.renderer.prepare().expect("the frame prepares");
        self.renderer.set_range(RANGE).expect("the range");
        let mut decl = FrameDecl::new(1);
        let last = if read { ImageState::CopySource } else { ImageState::ColourAttachment };
        let target = decl.import_image(&ImageImport {
            label: "target",
            image: self.target,
            mips: 1,
            layers: 1,
            sharing: Sharing::Exclusive,
            initial: on(ImageState::Undefined),
            last: on(last),
            handoff: None,
            ready: self.gate.take(),
        });
        let view = FrameView { target, extent: self.extent, fraction: 1.0 };
        let declared = self.renderer.declare(&mut decl, &view).expect("the frame declares");
        let g_buffer = declared.scene.and_then(|scene| scene.g_buffer).expect("a G-buffer");
        let lighting = g_buffer.lighting.expect("a lit frame");
        let device = Arc::clone(self.device());
        let mut backs = Vec::new();
        if read {
            let pixels = u64::from(self.extent.width * self.extent.height) * 4;
            let mut import = |size| {
                let buffer = device
                    .create_buffer(&BufferDesc {
                        label: "read back",
                        size,
                        usage: BufferUsage::COPY_DESTINATION,
                        memory: MemoryClass::Readback,
                        sharing: Sharing::Exclusive,
                    })
                    .expect("a readback");
                backs.push((buffer, size));
                decl.import_buffer(&BufferImport {
                    label: "read back",
                    buffer,
                    sharing: Sharing::Exclusive,
                    initial: on(BufferState::Undefined),
                    last: on(BufferState::HostRead),
                    ready: None,
                })
            };
            let (image, table): (BufferId, BufferId) = (import(pixels), import(BIN_TABLE));
            let extent = self.extent;
            let bins = lighting.bins;
            decl.copy_pass(
                &CopyPassDecl {
                    label: "read back",
                    image_sources: &[target],
                    image_destinations: &[],
                    buffer_sources: &[bins],
                    buffer_destinations: &[image, table],
                },
                move |pass| {
                    let rect = Rect { x: 0, y: 0, extent };
                    let all = BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect };
                    pass.copy_image_to_buffer(target, image, &[all]);
                    let whole =
                        BufferCopy { source_offset: 0, destination_offset: 0, size: BIN_TABLE };
                    pass.copy_buffer(bins, table, &[whole]);
                },
            );
        }
        let compiled = self.graph.compile(decl).expect("the frame compiles");
        let mut images: Vec<ImageId> = g_buffer.targets.to_vec();
        images.push(declared.depth);
        let memory = core::array::from_fn(|at| compiled.plan().transient(images[at]));
        (self.graph.record(compiled, ctx).expect("the frame records"), backs, memory)
    }

    /// The recorded frame latched from `pivot` and submitted: its point and its view.
    fn send(
        &mut self,
        recorded: lactose_render_graph::RecordedFrame,
        pivot: RenderPosition,
    ) -> (TimelinePoint, ViewData) {
        self.input.publish(RawSample { yaw: 0.0, pitch: 0.0, ..RawSample::IDLE });
        let latch = CameraLatch { pivot, input: &self.input, boom: BOOM, projection: PROJECTION };
        let camera = self.renderer.latch(&latch).expect("the latch").data;
        let point = self.graph.submit(recorded).expect("the frame submits");
        self.renderer.submitted(point);
        let view = ViewData::orbit(pivot, 0.0, 0.0, BOOM, PROJECTION, self.extent, RANGE);
        assert_eq!(view.camera, camera, "the view is the latched camera's");
        (point, view)
    }

    /// A frame from `pivot`, its lit target and bin table read back where `read` is set.
    pub(super) fn frame(
        &mut self,
        ctx: &mut JobContext<'_>,
        pivot: RenderPosition,
        read: bool,
    ) -> Read {
        let (recorded, backs, memory) = self.record(ctx, read);
        let (point, view) = self.send(recorded, pivot);
        let device = Arc::clone(self.device());
        assert!(device.wait_timeline(point, PATIENCE).expect("a wait"), "the frame");
        let mut bytes: Vec<Vec<u8>> = backs
            .into_iter()
            .map(|(buffer, size)| {
                let mut out = Vec::new();
                device.invalidate_buffer(buffer, 0, size).expect("the invalidate");
                device
                    .read_buffer(buffer, 0, size, &mut |b| out.extend_from_slice(b))
                    .expect("a read");
                device.destroy_buffer(buffer).expect("a destroy");
                out
            })
            .collect();
        let (pixels, bins) = if bytes.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            let table = bytes.pop().expect("the table");
            let image = bytes.pop().expect("the image");
            let pixels = image.as_chunks::<4>().0.to_vec();
            let word = |b: &[u8], at: usize| {
                u32::from_le_bytes(b[4 * at..4 * at + 4].try_into().expect("a word"))
            };
            let bins = table
                .as_chunks::<{ LightBin::BYTES as usize }>()
                .0
                .iter()
                .map(|b| LightBin {
                    count: word(b, 0),
                    lights: core::array::from_fn(|k| word(b, k + 1)),
                })
                .collect();
            (pixels, bins)
        };
        Read { view, pixels, bins, memory }
    }

    pub(super) fn finish(self) {
        let device = Arc::clone(self.device());
        let Self { renderer, graph, target, .. } = self;
        drop(graph);
        drop(renderer);
        device.destroy_image(target).expect("a destroy");
    }
}

/// Runs `body` in a job with the test's device and one lit rig, made as [`run_rigs`] makes
/// its rigs.
pub(super) fn run(
    test: &str,
    body: impl FnOnce(&mut JobContext<'_>, &Arc<dyn Device>, Rig) + Send + 'static,
) {
    run_rigs(test, |executor, device, [rig]| {
        let held = Arc::clone(device);
        in_job(executor, move |ctx| body(ctx, &held, rig));
    });
}

/// `device::cull`'s `run` with `N` lit rigs, each on its own slots of the heap (`made`), and
/// with `body` on the test thread: it gives each rig's frames to a job of their own, so that
/// `in_job`'s bound holds one case and not their sum, and still catches a wait inside a frame.
/// The rigs are made on the test thread too, outside every job's bound: each makes 58
/// pipelines, which GPU-assisted validation instruments one by one, and the first compile of
/// the lighting's stages in a process has run past the bound under Metal's shader validation
/// on a loaded machine.
fn run_rigs<const N: usize>(test: &str, body: impl FnOnce(&Executor, &Arc<dyn Device>, [Rig; N])) {
    let sink = Arc::new(Kept::default());
    let device = make_device(&sink);
    let rigs = core::array::from_fn(|n| Rig::new(&device, EXTENT, 64, n as u32));
    let executor = executor(2);
    body(&executor, &device, rigs);
    executor.shutdown();
    assert_eq!(Arc::strong_count(&device), 1, "the test holds the device's last reference");
    drop(device);
    let texts = sink.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(texts.is_empty(), "the layer or the driver spoke: {texts:?}");
    eprintln!("{test}: passed");
}

/// The pivot `cells` cells along `x` from the scene's origin.
pub(super) fn pivot(cells: i32) -> RenderPosition {
    placed_at(ORIGIN, [0.0; 3], cells)
}

/// `rig` with the scene `scene` resident and placed, each frame after this one lit by `set`.
/// The frame that places the scene is lit by no light from a pivot a quarter and a tenth of
/// a metre off, so that it differs from the frame a test compares: a bin table or a local
/// read left from it would not read as the compared frame's.
fn lit_rig(
    ctx: &mut JobContext<'_>,
    rig: Rig,
    scene: &[Placed],
    cells: i32,
    set: Option<Set>,
) -> Rig {
    placed_rig(ctx, rig, &assets(), rows(scene, cells), cells, set)
}

/// [`lit_rig`] with the region's set `assets` and the full pass `rows`.
pub(super) fn placed_rig(
    ctx: &mut JobContext<'_>,
    mut rig: Rig,
    assets: &[UntypedHandle],
    rows: Vec<InstanceRow>,
    cells: i32,
    set: Option<Set>,
) -> Rig {
    rig.arrive(ctx, pivot(cells), assets);
    rig.pass(rows);
    let mut off = pivot(cells);
    off.offset[0] += 0.25;
    off.offset[1] += 0.1;
    rig.frame(ctx, off, false);
    rig.set = set;
    rig
}

// ---- The reference ----

/// What the reference holds a pixel to.
#[derive(Clone, Copy, Debug)]
pub(super) enum Pixel {
    /// Within the margin of an edge: not compared.
    Skip,
    /// Covered by no triangle: the clear.
    Clear,
    /// The surface the lighting reads there, and its point.
    Surface(SurfaceSample, [f32; 3]),
}

/// A triangle as the reference rasterises it: its corners in the window, each one's clip
/// `w`, and the sample and the point's distance it gives.
struct Triangle {
    window: [[f64; 2]; 3],
    w: [f64; 3],
    sample: SurfaceSample,
}

fn rotate(rotation: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    CellTransform { position: [0.0; 3], rotation }.apply(v)
}

/// Each pixel of `scene` drawn from `view` over `extent`: the surface the lighting reads at
/// its centre, as "The lit image's reference" builds it.
pub(super) fn reference(
    scene: &[Placed],
    cells: i32,
    view: &ViewData,
    extent: Extent,
) -> Vec<Pixel> {
    let (width, height) = (f64::from(extent.width), f64::from(extent.height));
    let cell = view.camera.cell;
    let eye = view.eye.map(f64::from);
    let mut triangles = Vec::new();
    for placed in scene {
        let kind = kind(placed.mesh);
        let material = (kind.made)();
        let record = MaterialRecord {
            base_colour: material.base_colour,
            emissive: material.emissive,
            alpha_cutoff: material.alpha_cutoff,
            metallic: material.metallic,
            roughness: material.roughness,
            normal_scale: material.normal_scale,
            occlusion: material.occlusion,
            textures: [0; 4],
            surface: 0,
        };
        let frame = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            .map(|axis| rotate(placed.rotation, axis));
        let input = SurfaceInput {
            base: [1.0; 4],
            normal: kind.normal.map(|b| f32::from(b) / 255.0),
            surface: [1.0; 3],
            emissive: [1.0; 3],
            frame,
        };
        let front = record.sample(&input);
        let origin = placed_at(ORIGIN, placed.at, cells).relative_to(cell);
        let transform = CellTransform { position: origin, rotation: placed.rotation };
        let mesh = quad(kind.material, kind.axes, kind.half);
        for corners in mesh.indices.as_chunks::<3>().0 {
            let points =
                [0, 1, 2].map(|i| transform.apply(mesh.vertices[corners[i] as usize].position));
            // Which face the eye sees, from the plane's normal at the first corner.
            let n = frame[2].map(f64::from);
            let to_eye: [f64; 3] = core::array::from_fn(|a| eye[a] - f64::from(points[0][a]));
            let back = n[0] * to_eye[0] + n[1] * to_eye[1] + n[2] * to_eye[2] < 0.0;
            if back && kind.axes & Pipeline::TWO_SIDED == 0 {
                continue;
            }
            let mut sample = front;
            if back {
                sample.normal = sample.normal.map(|c| -c);
            }
            let mut window = [[0.0; 2]; 3];
            let mut w = [0.0; 3];
            for (k, &p) in points.iter().enumerate() {
                let [x, y, _, cw] = view.camera.clip(p).map(f64::from);
                assert!(cw > f64::from(PROJECTION.near), "a corner before the near plane");
                window[k] = [(x / cw + 1.0) / 2.0 * width, (1.0 - y / cw) / 2.0 * height];
                w[k] = cw;
            }
            triangles.push(Triangle { window, w, sample });
        }
    }
    let mut out = Vec::with_capacity((extent.width * extent.height) as usize);
    for py in 0..extent.height {
        for px in 0..extent.width {
            let centre = [f64::from(px) + 0.5, f64::from(py) + 0.5];
            let mut nearest: Option<(f64, &Triangle)> = None;
            let mut skip = false;
            for triangle in &triangles {
                let [a, b, c] = triangle.window;
                let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                let sign = area.signum();
                // Each corner's weight, and the centre's distance in pixels from the edge
                // opposite it, positive inside.
                let edge = |p: [f64; 2], q: [f64; 2]| {
                    let e = (q[0] - p[0]) * (centre[1] - p[1]) - (q[1] - p[1]) * (centre[0] - p[0]);
                    let length = ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2)).sqrt();
                    (sign * e / area.abs(), sign * e / length)
                };
                let edges = [edge(b, c), edge(c, a), edge(a, b)];
                if edges.iter().any(|&(_, d)| d <= -MARGIN) {
                    continue;
                }
                if edges.iter().any(|&(_, d)| d < MARGIN) {
                    skip = true;
                    continue;
                }
                let inverse: f64 = (0..3).map(|k| edges[k].0 / triangle.w[k]).sum();
                let w = 1.0 / inverse;
                if nearest.is_none_or(|(near, _)| w < near) {
                    nearest = Some((w, triangle));
                }
            }
            out.push(match (skip, nearest) {
                (true, _) => Pixel::Skip,
                (false, None) => Pixel::Clear,
                (false, Some((w, triangle))) => {
                    let texel = GBufferTexel::pack(&triangle.sample, [0.0; 2], w as f32);
                    let read = texel.surface().expect("a surface");
                    let point = view.surface_point(extent, [px, py], texel.distance);
                    Pixel::Surface(read, point)
                }
            });
        }
    }
    out
}

/// The reference's bytes at each pixel, `None` where it is not compared.
pub(super) fn shaded(
    pixels: &[Pixel],
    view: &ViewData,
    header: &LightHeader,
    records: &[LightRecord],
) -> Vec<Option<[u8; 4]>> {
    pixels
        .iter()
        .map(|pixel| match pixel {
            Pixel::Skip => None,
            Pixel::Clear => Some(LIT_CLEAR),
            Pixel::Surface(read, point) => {
                Some(header.display(read.lit(*point, view, header, records)))
            }
        })
        .collect()
}

/// The greatest channel of radiance at a compared pixel, before the exposure.
fn brightest(
    pixels: &[Pixel],
    view: &ViewData,
    header: &LightHeader,
    records: &[LightRecord],
) -> f32 {
    let mut most = 0.0_f32;
    for pixel in pixels {
        if let Pixel::Surface(read, point) = pixel {
            let lit = read.lit(*point, view, header, records);
            most = lit.into_iter().fold(most, f32::max);
        }
    }
    most
}

/// The device's image against the reference's at every compared pixel, within `tolerance`
/// in each channel; the largest difference and the pixels compared.
pub(super) fn compare(
    what: &str,
    device: &[[u8; 4]],
    reference: &[Option<[u8; 4]>],
    tolerance: u8,
) -> (u8, usize) {
    let mut worst = 0;
    let mut compared = 0;
    for (at, (got, want)) in device.iter().zip(reference).enumerate() {
        let Some(want) = want else { continue };
        compared += 1;
        let off = (0..4).map(|c| got[c].abs_diff(want[c])).max().expect("four channels");
        let (x, y) = (at as u32 % EXTENT.width, at as u32 / EXTENT.width);
        assert!(off <= tolerance, "{what}: pixel ({x}, {y}) is {got:?}, the reference's {want:?}");
        worst = worst.max(off);
    }
    (worst, compared)
}

/// The header of a set.
pub(super) fn header(set: &Set, count: usize) -> LightHeader {
    LightHeader { count: count as u32, ambient: set.ambient, exposure: set.exposure }
}

/// The table read back against `LightRecord::bins` over the frame's records: each bin's
/// count the rule's, and its first `LightBin::LIGHTS` the rule's indices ascending.
pub(super) fn check_bins(what: &str, bins: &[LightBin], view: &ViewData, records: &[LightRecord]) {
    assert_eq!(bins.len(), LightBin::COUNT as usize);
    for (bin, got) in bins.iter().enumerate() {
        let want: Vec<u32> = (0..records.len() as u32)
            .filter(|&at| records[at as usize].bins(view, bin as u32))
            .collect();
        assert_eq!(got.count as usize, want.len(), "{what}: bin {bin}'s count");
        let listed = want.len().min(LightBin::LIGHTS as usize);
        assert_eq!(got.lights[..listed], want[..listed], "{what}: bin {bin}'s lights");
    }
}

// ---- The tests ----

/// The lit image of 16 lights against the reference, every compared pixel within
/// `LIT_TOLERANCE`, with the reference's own assertions: each base-colour factor a texel's
/// centre, a light outside the camera's cell, every light reaching some compared pixel, a
/// compared pixel more than `2 * LIT_TOLERANCE + 1` from its neighbour along each axis, some
/// bin shared, and no bin over `LightBin::LIGHTS`, from the table read back, which is the
/// rule's.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_lit_image_of_16_lights_is_the_reference_s() {
    run("the_lit_image_of_16_lights_is_the_reference_s", |ctx, _, rig| {
        for placed in &SCENE {
            let material = (kind(placed.mesh).made)();
            let sample = SurfaceSample {
                base_colour: [
                    material.base_colour[0],
                    material.base_colour[1],
                    material.base_colour[2],
                ],
                alpha: 1.0,
                normal: [0.0, 0.0, 1.0],
                roughness: 1.0,
                emissive: [0.0; 3],
                metallic: 0.0,
                occlusion: 1.0,
                model: SurfaceSample::STANDARD,
            };
            let base = GBufferTexel::pack(&sample, [0.0; 2], 1.0).base;
            let centres = base[..3].iter().map(|&k| texel_centre(k)).collect::<Vec<_>>();
            assert_eq!(centres, material.base_colour[..3], "{}: texel centres", placed.mesh);
            assert_eq!(material.occlusion, 1.0);
            assert!(material.roughness >= 0.25);
        }
        let lights = sixteen(0);
        let records = records(&lights);
        assert_eq!(records.len(), 16);
        let view = ViewData::orbit(pivot(0), 0.0, 0.0, BOOM, PROJECTION, EXTENT, RANGE);
        assert!(
            records.iter().any(|r| r.position.cell != view.camera.cell),
            "a light in another cell"
        );
        let pixels = reference(&SCENE, 0, &view, EXTENT);
        let mut set = Set { lights, ambient: [0.02, 0.02, 0.03], exposure: 1.0 };
        // An exposure under which no compared channel is clamped.
        set.exposure = 0.75 / brightest(&pixels, &view, &header(&set, 16), &records);
        let header = header(&set, 16);
        let want = shaded(&pixels, &view, &header, &records);
        let none = shaded(&pixels, &view, &header, &[]);
        for (at, record) in records.iter().enumerate() {
            let alone = shaded(&pixels, &view, &header, std::slice::from_ref(record));
            assert!(
                alone.iter().zip(&none).any(|(a, n)| a.is_some() && a != n),
                "light {at} reaches no compared pixel"
            );
        }
        let (width, height) = (EXTENT.width as usize, EXTENT.height as usize);
        let step = 2 * LIT_TOLERANCE + 1;
        let differs = |a: Option<[u8; 4]>, b: Option<[u8; 4]>| match (a, b) {
            (Some(a), Some(b)) => (0..3).any(|c| a[c].abs_diff(b[c]) > step),
            _ => false,
        };
        let across = (0..height)
            .any(|y| (1..width).any(|x| differs(want[y * width + x - 1], want[y * width + x])));
        let down = (1..height)
            .any(|y| (0..width).any(|x| differs(want[(y - 1) * width + x], want[y * width + x])));
        assert!(across && down, "a compared pixel differs from its neighbour along each axis");

        let mut rig = lit_rig(ctx, rig, &SCENE, 0, Some(set));
        let read = rig.frame(ctx, pivot(0), true);
        assert_eq!(read.view, view);
        check_bins("16 lights", &read.bins, &view, &records);
        assert!(read.bins.iter().all(|bin| bin.count <= LightBin::LIGHTS), "no bin over LIGHTS");
        assert!(read.bins.iter().any(|bin| bin.count >= 2), "some bin shared");
        let (worst, compared) = compare("16 lights", &read.pixels, &want, LIT_TOLERANCE);
        assert!(compared * 4 > width * height * 3, "{compared} pixels compared");
        eprintln!("16 lights: the largest difference {worst} at {compared} compared pixels");
        rig.finish();
    });
}

/// The reference scene with `LightSet::NONE`, no ambient: the lit image is the emissive
/// term alone, and the bin table holds no light.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_frame_with_no_light_is_the_emissive_term() {
    run("the_frame_with_no_light_is_the_emissive_term", |ctx, _, rig| {
        let none = LightSet::NONE;
        let set = Set { lights: Vec::new(), ambient: none.ambient, exposure: none.exposure };
        let mut rig = lit_rig(ctx, rig, &SCENE, 0, Some(set.clone()));
        let read = rig.frame(ctx, pivot(0), true);
        let pixels = reference(&SCENE, 0, &read.view, EXTENT);
        let want = shaded(&pixels, &read.view, &header(&set, 0), &[]);
        assert!(want.iter().flatten().any(|p| p[..3] != [0; 3]), "an emissive surface");
        check_bins("no light", &read.bins, &read.view, &[]);
        let (worst, compared) = compare("no light", &read.pixels, &want, LIT_TOLERANCE);
        eprintln!("no light: the largest difference {worst} at {compared} compared pixels");
        rig.finish();
    });
}

/// A frame of an empty scene, lit by the 16: the lit target is the clear at every pixel.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn an_empty_scene_s_lit_target_is_the_clear() {
    run("an_empty_scene_s_lit_target_is_the_clear", |ctx, _, rig| {
        let set = Set { lights: sixteen(0), ambient: [0.5; 3], exposure: 1.0 };
        let mut rig = lit_rig(ctx, rig, &[], 0, Some(set));
        let read = rig.frame(ctx, pivot(0), true);
        assert!(read.pixels.iter().all(|&p| p == LIT_CLEAR), "the clear at every pixel");
        rig.finish();
    });
}

/// Forty lights at one place, each a bin of 40 where it reaches: the count 40, and the
/// image the reference's over the first 31 records, which are red where the last nine are
/// blue.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn a_bin_of_40_lights_lights_by_the_first_31() {
    run("a_bin_of_40_lights_lights_by_the_first_31", |ctx, _, rig| {
        let lights: Vec<PlacedLight> = (0..40)
            .map(|k| {
                let rgb = if k < 31 { [1.0, 0.1, 0.1] } else { [0.1, 0.1, 1.0] };
                light_at([0.3, -0.2, 0.8], 0, point(rgb, 0.1, 1.5))
            })
            .collect();
        let records = records(&lights);
        let scene = &SCENE[..1];
        let view = ViewData::orbit(pivot(0), 0.0, 0.0, BOOM, PROJECTION, EXTENT, RANGE);
        let pixels = reference(scene, 0, &view, EXTENT);
        let mut set = Set { lights, ambient: [0.0; 3], exposure: 1.0 };
        let first = &records[..LightBin::LIGHTS as usize];
        set.exposure = 0.75 / brightest(&pixels, &view, &header(&set, 40), first);
        let want = shaded(&pixels, &view, &header(&set, 40), first);
        let mut rig = lit_rig(ctx, rig, scene, 0, Some(set));
        let read = rig.frame(ctx, pivot(0), true);
        check_bins("40 lights", &read.bins, &view, &records);
        assert!(read.bins.iter().all(|bin| bin.count == 0 || bin.count == 40));
        assert!(read.bins.iter().any(|bin| bin.count == 40), "a bin of 40");
        let (worst, compared) = compare("40 lights", &read.pixels, &want, LIT_TOLERANCE);
        eprintln!("40 lights: the largest difference {worst} at {compared} compared pixels");
        rig.finish();
    });
}

/// The range of [`stacked`] lights that reach one bin, and of those that reach many.
const ONE: f64 = 0.05;
const MANY: f64 = 1.5;

/// `count` lights of `range` at the centre of the bin right of and above the target's
/// centre, five metres from the eye, where a bin is a quarter of a metre across.
fn stacked(count: usize, range: f64) -> Vec<PlacedLight> {
    let half = 5.0 * f64::from(PROJECTION.fov_y / 2.0).tan();
    let aspect = f64::from(EXTENT.width) / f64::from(EXTENT.height);
    let across = half * aspect / f64::from(LightBin::COLUMNS);
    let centre = [across, half / f64::from(LightBin::ROWS), f64::from(BOOM) - 5.0];
    vec![light_at(centre, 0, point([1.0, 0.9, 0.8], 0.1, range)); count]
}

/// The bins [`stacked`] lights of `range` reach from `view`, by the host's rule.
fn reached(view: &ViewData, range: f64) -> u32 {
    let [record] = records(&stacked(1, range)).try_into().expect("one record");
    (0..LightBin::COUNT).filter(|&bin| record.bins(view, bin)).count() as u32
}

/// The report of the bins past what one holds, in one frame after another on one renderer:
/// forty lights in one bin are one, 31 are none and 32 are one, sixty-four are one still, no
/// light is none, and forty lights that reach many bins are each of those bins. Each frame's
/// report is of that frame and equals what its bin table counts, whatever the frame before
/// it overflowed, and `SceneStats` counts the frames that overflowed any, each once.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn each_frame_reports_its_own_bins_past_31_lights() {
    run("each_frame_reports_its_own_bins_past_31_lights", |ctx, _, rig| {
        let view = ViewData::orbit(pivot(0), 0.0, 0.0, BOOM, PROJECTION, EXTENT, RANGE);
        assert_eq!(reached(&view, ONE), 1, "a light inside one bin");
        let many = reached(&view, MANY);
        assert!(many > 1, "a light in many bins");

        let mut rig = lit_rig(ctx, rig, &SCENE[..1], 0, None);
        rig.open();
        let before = rig.renderer.cull_report().expect("a report").frame;
        let mut overflowed = 0;
        assert_eq!(rig.renderer.scene_stats().bin_overflow_frames, 0, "no light yet");
        let frames = [
            (40, ONE, 1),
            (31, ONE, 0),
            (32, ONE, 1),
            (31, ONE, 0),
            (64, ONE, 1),
            (0, ONE, 0),
            (40, MANY, many),
            (40, ONE, 1),
            (31, MANY, 0),
            (32, MANY, many),
        ];
        for (at, (count, range, want)) in (1..).zip(frames) {
            let what = format!("frame {at}, {count} lights of range {range}");
            let lights = stacked(count, range);
            let records = records(&lights);
            assert_eq!(records.len(), count, "{what}");
            rig.set = Some(Set { lights, ambient: [0.0; 3], exposure: 1.0 });
            let read = rig.frame(ctx, pivot(0), true);
            check_bins(&what, &read.bins, &view, &records);
            let past = read.bins.iter().filter(|bin| bin.count > LightBin::LIGHTS).count();
            rig.open();
            let report = rig.renderer.cull_report().expect("a report");
            assert_eq!(report.frame, before + at, "{what}: the report is the frame's");
            assert_eq!((report.bins_overflowed, past as u32), (want, want), "{what}");
            overflowed += u64::from(want > 0);
            let counted = rig.renderer.scene_stats().bin_overflow_frames;
            assert_eq!(counted, overflowed, "{what}: the frames that overflowed a bin");
        }
        rig.finish();
    });
}

/// Frames in flight two at a time, in the renderer's two regions in turn, each held behind a
/// point the host signals once the next is submitted, and each of another count than the one
/// before. The first two, which both overflowed, are let go before one `open`: `cull_report`
/// is the later's, with the count of its own region's report, and
/// `SceneStats::bin_overflow_frames` counts both. Each later one but the last is let go and
/// read alone, with its own count, while the other region's frame is in flight.
///
/// That wait never ends under GPU-assisted validation on a device that is not integrated, as
/// lavapipe's is not. For its post-processing of descriptor indexing the Khronos layer follows
/// each command buffer there with a submit of its own and a fence, and it returns a host's wait
/// (`Semaphore::RetireWait`) only once every such fence of the queue has signalled, the held
/// frame's among them (`QueueSubState::Retire`, `gpuav/resources/gpuav_state_trackers.cpp`,
/// under `layers/` at `vulkan-sdk-1.4.363.1`); the held frame waits for a signal this test
/// makes after the wait. So `cargo xtask gpu --gpu-assisted` turns that post-processing off for
/// this test's process (`Validators::test_settings` in `tools/xtask`), and the test is the same
/// on every run. What it would have checked of the heap slots these frames sample,
/// [`each_frame_reports_its_own_bins_past_31_lights`] has checked, whose frames draw the same
/// scene through the same passes.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn frames_in_flight_report_each_its_own_bins() {
    run("frames_in_flight_report_each_its_own_bins", |ctx, device, rig| {
        let view = ViewData::orbit(pivot(0), 0.0, 0.0, BOOM, PROJECTION, EXTENT, RANGE);
        let many = reached(&view, MANY);
        assert!(many > 1, "a light in many bins");
        let frames =
            [(40, MANY, many), (40, ONE, 1), (31, MANY, 0), (32, MANY, many), (31, ONE, 0)];
        let last = frames.len() as u64;

        let mut rig = lit_rig(ctx, rig, &SCENE[..1], 0, None);
        rig.open();
        let before = rig.renderer.cull_report().expect("a report").frame;
        let gates = device.create_timeline(0).expect("a timeline");
        let gate = |value: u64| TimelinePoint { timeline: gates, value };
        let mut send = |rig: &mut Rig, at: u64| {
            let (count, range, _) = frames[at as usize - 1];
            rig.set = Some(Set { lights: stacked(count, range), ambient: [0.0; 3], exposure: 1.0 });
            rig.gate = Some(gate(at));
            let recorded = rig.record(ctx, false).0;
            rig.send(recorded, pivot(0)).0
        };
        let in_flight = |point: TimelinePoint| {
            device.timeline_value(point.timeline).expect("the value") < point.value
        };
        // Lets every frame up to `at` go, waits for it at `point`, and reads what is reached.
        let let_go = |rig: &mut Rig, at: u64, point: TimelinePoint| {
            device.signal_timeline(gate(at)).expect("the gate's signal");
            assert!(device.wait_timeline(point, PATIENCE).expect("a wait"), "frame {at}");
            rig.open();
            let report = rig.renderer.cull_report().expect("a report");
            let want = (before + at, frames[at as usize - 1].2);
            assert_eq!((report.frame, report.bins_overflowed), want, "frame {at}'s report");
            let counted = rig.renderer.scene_stats().bin_overflow_frames;
            let want = frames[..at as usize].iter().filter(|frame| frame.2 > 0).count() as u64;
            assert_eq!(counted, want, "the frames of the first {at} that overflowed a bin");
        };

        let (first, second) = (send(&mut rig, 1), send(&mut rig, 2));
        assert!(in_flight(first) && in_flight(second), "frames 1 and 2");
        let_go(&mut rig, 2, second);

        let mut held = send(&mut rig, 3);
        for at in 3..last {
            let next = send(&mut rig, at + 1);
            assert!(in_flight(held) && in_flight(next), "frames {at} and {}", at + 1);
            let_go(&mut rig, at, held);
            held = next;
        }
        // The last frame is not read: it was in flight while the one before it was.
        device.signal_timeline(gate(last)).expect("the gate's signal");
        assert!(device.wait_timeline(held, PATIENCE).expect("a wait"), "frame {last}");
        rig.finish();
        device.destroy_timeline(gates).expect("a destroy");
    });
}

/// One light and the wall `2^25` cells along `x` from the scene's origin, the camera with
/// them, against the same pair at the origin: the lit bytes equal.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn a_light_far_from_the_origin_lights_as_at_it() {
    run_rigs("a_light_far_from_the_origin_lights_as_at_it", |executor, _, rigs: [Rig; 2]| {
        const FAR: i32 = 1 << 25;
        let mut images = Vec::new();
        for (rig, cells) in rigs.into_iter().zip([0, FAR]) {
            images.push(in_job(executor, move |ctx| {
                let light = light_at([0.5, 0.4, 1.0], cells, point([1.0, 0.9, 0.8], 2.0, 3.0));
                let set = Set { lights: vec![light], ambient: [0.01; 3], exposure: 1.0 };
                let mut rig = lit_rig(ctx, rig, &SCENE[..1], cells, Some(set));
                let read = rig.frame(ctx, pivot(cells), true);
                assert!(read.pixels.iter().any(|p| p[0] > 64), "the light reaches the wall");
                rig.finish();
                read.pixels
            }));
        }
        assert!(images[0] == images[1], "the lit bytes at 2^25 cells are the origin's");
    });
}

/// A surface 0.11 m from the eye, between the near plane and 0.125 m, which the first
/// slice holds, lit by a light beside it: the reference's image, lit.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn a_surface_nearer_than_the_first_slice_s_end_is_lit() {
    run("a_surface_nearer_than_the_first_slice_s_end_is_lit", |ctx, _, rig| {
        let at = f64::from(BOOM) - 0.11;
        let scene = [Placed { mesh: "lit/near.mesh", at: [0.0, 0.0, at], rotation: UNTURNED }];
        let lights = vec![light_at([0.01, 0.0, at + 0.05], 0, point([1.0, 1.0, 1.0], 0.02, 0.5))];
        let records = records(&lights);
        let view = ViewData::orbit(pivot(0), 0.0, 0.0, BOOM, PROJECTION, EXTENT, RANGE);
        let pixels = reference(&scene, 0, &view, EXTENT);
        let mut set = Set { lights, ambient: [0.0; 3], exposure: 1.0 };
        set.exposure = 0.75 / brightest(&pixels, &view, &header(&set, 1), &records);
        let want = shaded(&pixels, &view, &header(&set, 1), &records);
        assert!(want.iter().flatten().all(|p| p[..3] != [0; 3]), "lit at every compared pixel");
        let mut rig = lit_rig(ctx, rig, &scene, 0, Some(set));
        let read = rig.frame(ctx, pivot(0), true);
        check_bins("near", &read.bins, &view, &records);
        let (worst, compared) = compare("near", &read.pixels, &want, LIT_TOLERANCE);
        eprintln!("near: the largest difference {worst} at {compared} compared pixels");
        rig.finish();
    });
}

/// The quads whose normal textures lean along `u` and along `v`, two-sided, each drawn
/// facing the eye and turned to show its back face, lit by lights on the side the eye
/// sees: the reference's image, which reverses the back face's normal after the texel.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_leaning_quads_are_lit_on_either_face() {
    run_rigs("the_leaning_quads_are_lit_on_either_face", |executor, _, rigs: [Rig; 4]| {
        let back = about_y(180.0);
        let cases = [
            ("lean u, facing", "lit/lean-u.mesh", UNTURNED),
            ("lean u, the back face", "lit/lean-u.mesh", back),
            ("lean v, facing", "lit/lean-v.mesh", UNTURNED),
            ("lean v, the back face", "lit/lean-v.mesh", back),
        ];
        for (rig, (what, mesh, rotation)) in rigs.into_iter().zip(cases) {
            in_job(executor, move |ctx| {
                let scene = [Placed { mesh, at: [0.0; 3], rotation }];
                let lights = vec![
                    light_at([-0.8, 0.3, 1.0], 0, point([1.0, 0.8, 0.6], 1.0, 3.0)),
                    light_at([0.9, -0.4, 0.6], 0, spot([0.6, 0.8, 1.0], 2.0, 3.0, 0.4, 0.6)),
                ];
                let records = records(&lights);
                let view = ViewData::orbit(pivot(0), 0.0, 0.0, BOOM, PROJECTION, EXTENT, RANGE);
                let pixels = reference(&scene, 0, &view, EXTENT);
                let mut set = Set { lights, ambient: [0.02; 3], exposure: 1.0 };
                set.exposure = 0.75 / brightest(&pixels, &view, &header(&set, 2), &records);
                let want = shaded(&pixels, &view, &header(&set, 2), &records);
                let mut rig = lit_rig(ctx, rig, &scene, 0, Some(set));
                let read = rig.frame(ctx, pivot(0), true);
                let (worst, compared) = compare(what, &read.pixels, &want, LIT_TOLERANCE);
                eprintln!("{what}: the largest difference {worst} at {compared} compared pixels");
                rig.finish();
            });
        }
    });
}

/// Criterion 1(c): the reduced scene of 64 instances, its materials emissive alone, each
/// channel zero or one, with no light, no ambient and an exposure of one, against the
/// reference with no tolerance. The reference asserts its own scene first: every wanted
/// channel 0 or 255; each of the 64 changes a compared pixel when it is left out, so an
/// instance left out of the draw fails; and one instance partly hidden by a nearer one. No
/// two neighbours share a mesh and a material (`emissive_scene`), so two neighbours' places
/// exchanged fail too.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_emissive_scene_is_exact() {
    let scene = emissive_scene();
    assert_eq!(scene.len(), 64);
    let set = Set { lights: Vec::new(), ambient: [0.0; 3], exposure: 1.0 };
    let none = header(&set, 0);
    let view = ViewData::orbit(pivot(0), 0.0, 0.0, BOOM, PROJECTION, EXTENT, RANGE);
    let image = |scene: &[Placed]| shaded(&reference(scene, 0, &view, EXTENT), &view, &none, &[]);
    let want = image(&scene);
    assert!(want.iter().flatten().all(|p| p.iter().all(|&c| c == 0 || c == 255)));
    for at in 0..scene.len() {
        let mut without = scene.clone();
        without.remove(at);
        let changed = image(&without)
            .iter()
            .zip(&want)
            .any(|(a, b)| matches!((a, b), (Some(a), Some(b)) if a != b));
        assert!(changed, "instance {at} changes no compared pixel when it is left out");
    }
    let lit = |p: &Option<[u8; 4]>| p.is_some_and(|p| p != LIT_CLEAR);
    let (nearer, hidden) = (image(&scene[NEARER..=NEARER]), image(&scene[HIDDEN..=HIDDEN]));
    let covered = (0..want.len()).filter(|&p| lit(&hidden[p]) && lit(&nearer[p]));
    assert!(covered.clone().count() > 0, "the nearer instance covers its neighbour");
    assert!(covered.clone().all(|p| want[p].is_none() || want[p] == nearer[p]), "the nearer");
    assert!(
        (0..want.len()).any(|p| lit(&hidden[p]) && !lit(&nearer[p]) && want[p] == hidden[p]),
        "the hidden instance is seen where the nearer one is not"
    );
    run("the_emissive_scene_is_exact", move |ctx, _, rig| {
        let mut rig = lit_rig(ctx, rig, &scene, 0, Some(set));
        let read = rig.frame(ctx, pivot(0), true);
        assert_eq!(read.view, view);
        let (_, compared) = compare("emissive", &read.pixels, &want, 0);
        eprintln!("emissive: exact at {compared} compared pixels");
        rig.finish();
    });
}

/// The lit frame's plan with no target read back: the five targets and the depth
/// memoryless where the device's memoryless attachments survive the local read, as on
/// native Metal, where the gate's two validation passes refuse a memoryless attachment that
/// is stored; and each given memory where they do not, as under Vulkan on the M1.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_lit_frame_s_g_buffer_is_memoryless_where_the_device_allows() {
    run("the_lit_frame_s_g_buffer_is_memoryless_where_the_device_allows", |ctx, device, rig| {
        let set = Set { lights: sixteen(0), ambient: [0.02; 3], exposure: 0.5 };
        let mut rig = lit_rig(ctx, rig, &SCENE, 0, Some(set));
        let read = rig.frame(ctx, pivot(0), false);
        let caps = device.capabilities();
        let colour = caps.memoryless_colour && caps.memoryless_survives_local_read;
        let depth = caps.memoryless_depth && caps.memoryless_survives_local_read;
        for (at, memory) in read.memory.into_iter().enumerate() {
            let memoryless = if at < 5 { colour } else { depth };
            let want = memoryless.then_some(TransientMemory::Memoryless);
            if memoryless {
                assert_eq!(memory, want, "{at}");
            } else {
                assert!(memory.is_some() && memory != Some(TransientMemory::Memoryless), "{at}");
            }
        }
        assert_eq!(on_metal(), colour && depth, "memoryless on native Metal alone");
        eprintln!("the plan's memory for the five and the depth: {:?}", read.memory);
        rig.finish();
    });
}

/// A device of the test's backend whose pipeline cache starts from `cache`.
fn device_from(sink: &Arc<Kept>, cache: Vec<u8>) -> Arc<dyn Device> {
    let request = DeviceRequest {
        adapter: std::env::var("LACTOSE_GPU_ADAPTER").ok(),
        surface: None,
        heap_slots: HEAP_SLOTS_DEFAULT,
        samplers: SAMPLERS_DEFAULT,
        pipeline_cache: cache,
        messages: Arc::clone(sink) as _,
    };
    if on_metal() {
        #[cfg(target_os = "macos")]
        return Arc::new(lactose_rhi_metal::MetalDevice::new(request).expect("a Metal device"));
        #[cfg(not(target_os = "macos"))]
        panic!("native Metal is asked for off macOS");
    }
    Arc::new(lactose_rhi_vulkan::VulkanDevice::new(request).expect("a Vulkan device"))
}

/// `with_g_buffer` given the lighting makes 34 pipelines more than without it, at load,
/// and 100 frames after make none; read cold, on a device whose cache starts empty, and
/// warm, on one whose cache starts from the first's. The counts, the creation times and the
/// cache's hits and misses are printed. On native Metal, whose hits are known, the warm load
/// finds every stage, but under shader validation, where no cache is kept.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_pipelines_are_made_at_load_cold_and_warm() {
    const TEST: &str = "the_pipelines_are_made_at_load_cold_and_warm";
    let off = |name: &str, off: &[&str]| {
        std::env::var_os(name).is_none_or(|value| off.iter().any(|off| value == *off))
    };
    let archived = on_metal()
        && off("MTL_SHADER_VALIDATION", &["", "0"])
        && off("METAL_DEVICE_WRAPPER_TYPE", &["", "0", "1"]);
    let sink = Arc::new(Kept::default());
    let executor = executor(2);
    let mut cache = Vec::new();
    let mut counts = Vec::new();
    for (what, lights) in [("cold, unlit", None), ("cold", Some(64)), ("warm", Some(64))] {
        let start = if what == "warm" { std::mem::take(&mut cache) } else { Vec::new() };
        let device = device_from(&sink, start);
        let (renderer, before, after) = made(&device, lights, 0);
        let count = after.pipelines - before.pipelines;
        let time = after.creation - before.creation;
        eprintln!(
            "{TEST}: {what}: cache {:?}, {count} pipelines in {:.3} ms, stage hits {}, misses {}",
            after.cache,
            time.as_secs_f64() * 1e3,
            after.stage_hits - before.stage_hits,
            after.stage_misses - before.stage_misses,
        );
        counts.push(count);
        if what == "warm" && archived {
            // Every stage of the 58: two of each of 42, and one of each of the other 16.
            let hits = after.stage_hits - before.stage_hits;
            let misses = after.stage_misses - before.stage_misses;
            assert_eq!((after.cache, hits, misses), (CacheStart::Loaded, 100, 0));
        }
        drop(renderer);
        if lights.is_some() {
            // Made before the job, as `run` makes its rigs.
            let rig = Rig::new(&device, EXTENT, 64, 0);
            let held = Arc::clone(&device);
            in_job(&executor, move |ctx| {
                let set = Set { lights: sixteen(0), ambient: [0.02; 3], exposure: 0.5 };
                let mut rig = lit_rig(ctx, rig, &SCENE, 0, Some(set));
                let made = held.pipeline_stats().pipelines;
                for _ in 0..100 {
                    rig.frame(ctx, pivot(0), false);
                }
                assert_eq!(held.pipeline_stats().pipelines, made, "no pipeline after load");
                rig.finish();
            });
        }
        if what == "cold" {
            cache = device.pipeline_cache().expect("the cache's bytes");
            eprintln!("{TEST}: the cache's bytes after the cold load: {}", cache.len());
        }
        assert_eq!(Arc::strong_count(&device), 1, "the test holds the device's last reference");
    }
    // The lighting's 33 graphics pipelines and the binning's; without a pre-pass the
    // renderer holds 58 of the 59 ("The pipelines made at load").
    assert_eq!(counts, [24, 58, 58]);
    executor.shutdown();
    let texts = sink.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(texts.is_empty(), "the layer or the driver spoke: {texts:?}");
    eprintln!("{TEST}: passed");
}

/// The binning's time on native Metal, as steering: an empty scene's lit frame at 2560 by
/// 1440 with 0, 16, 256 and 1024 lights before the camera, sixty frames each, every frame
/// waited for, its GPU time read by `MetalDevice::gpu_time`. With no surface the lighting's
/// draw discards at every pixel, so the frame's time less the time with no light is the
/// binning's, and the lighting's at a cleared pixel. A measurement, not a check: it runs
/// where `LACTOSE_GPU_BINNING` is set, on native Metal without a validator, and anywhere
/// else says it skipped.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_binning_s_time_at_16_256_and_1024_lights() {
    const TEST: &str = "the_binning_s_time_at_16_256_and_1024_lights";
    let measured = std::env::var("LACTOSE_GPU_BINNING").is_ok() && on_metal();
    if !measured {
        eprintln!(
            "{TEST}: skipped, a measurement run by name on Metal with LACTOSE_GPU_BINNING set"
        );
    }
    #[cfg(target_os = "macos")]
    if measured {
        let validated = ["MTL_DEBUG_LAYER", "MTL_SHADER_VALIDATION"]
            .iter()
            .any(|name| std::env::var(name).is_ok_and(|value| value != "0"));
        assert!(!validated, "{TEST} reads native Metal with no validator");
        let sink = Arc::new(Kept::default());
        let request = DeviceRequest {
            adapter: None,
            surface: None,
            heap_slots: HEAP_SLOTS_DEFAULT,
            samplers: SAMPLERS_DEFAULT,
            pipeline_cache: Vec::new(),
            messages: Arc::clone(&sink) as _,
        };
        let metal = Arc::new(lactose_rhi_metal::MetalDevice::new(request).expect("a Metal device"));
        let device: Arc<dyn Device> = Arc::clone(&metal) as _;
        let executor = executor(2);
        let wide = Extent { width: 2560, height: 1440 };
        for count in [0_u32, 16, 256, 1024] {
            let (device, metal) = (Arc::clone(&device), Arc::clone(&metal));
            in_job(&executor, move |ctx| {
                // Lights on a grid before the camera, within its view, each of four metres.
                let lights: Vec<PlacedLight> = (0..count)
                    .map(|k| {
                        let (x, y, z) = (k % 32, (k / 32) % 8, k / 256);
                        let at = [
                            f64::from(x) * 0.3 - 4.8,
                            f64::from(y) * 0.4 - 1.6,
                            1.0 - f64::from(z),
                        ];
                        light_at(at, 0, point([1.0; 3], 1.0, 4.0))
                    })
                    .collect();
                let mut rig = Rig::new(&device, wide, 1024, 0);
                rig.arrive(ctx, pivot(0), &assets());
                rig.set = Some(Set { lights, ambient: [0.0; 3], exposure: 1.0 });
                for _ in 0..10 {
                    rig.frame(ctx, pivot(0), false);
                }
                let mut times = Vec::new();
                for _ in 0..60 {
                    rig.frame(ctx, pivot(0), false);
                    let points = rig.graph.last_frame_points().to_vec();
                    let time = metal.gpu_time(&points).expect("a reading");
                    times.push(time.unwrap_or(std::time::Duration::ZERO).as_secs_f64() * 1e3);
                }
                times.sort_by(f64::total_cmp);
                eprintln!(
                    "{TEST}: {count} lights: median {:.4} ms, least {:.4}, greatest {:.4}",
                    times[30], times[0], times[59],
                );
                rig.finish();
            });
        }
        executor.shutdown();
        drop(device);
        assert_eq!(Arc::strong_count(&metal), 1, "the test holds the device's last reference");
        drop(metal);
        let texts = sink.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(texts.is_empty(), "the driver spoke: {texts:?}");
        eprintln!("{TEST}: passed");
    }
}
