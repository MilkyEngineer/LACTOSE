//! The G-buffer's two stages on a device, in the frame without the lighting (`README.md`,
//! "The G-buffer's proof"): each of the five targets read back by a copy pass against
//! `GBufferTexel::pack` of a sample worked by hand, the leaning quads' normals on either
//! face and mirrored, the alpha test's discard, the motion target, and the lit target the
//! clear.
//!
//! **The surface** is a quad of eight metres square to the view axis, two metres from the
//! eye at the centre of cell zero, which covers the whole of a target of 64 by 64: every
//! pixel of a frame holds one sample, which the host states without a rasteriser. Its
//! materials have no texture but the defaults, or a texture of one texel.

use std::sync::Arc;

use lactose_asset_api::{AssetId, AssetRef, UntypedHandle};
use lactose_core::{StableKey, Tick};
use lactose_ecs::WorldKind;
use lactose_input_host::{LatestSample, RawSample};
use lactose_math::render::RenderPosition;
use lactose_present_api::{InstanceRow, RenderTransform};
use lactose_render_graph::{
    BufferId, BufferImport, CopyPassDecl, FrameDecl, GraphDesc, ImageId, ImageImport, RenderGraph,
};
use lactose_renderer::{
    CameraData, CameraLatch, CullShaders, FrameView, GBufferDesc, GBufferTexel, HeapLayout,
    Material, MaterialTexture, Mesh, MeshCluster, MeshLevel, MeshPart, MotionView, Opened,
    Pipeline, Projection, RegionArrival, Renderer, RendererDesc, SceneDesc, SceneShaders, Shaders,
    StagePair, SurfaceSample, Texture, TextureFormat, TextureUse, Vertex,
};
use lactose_rhi_api::{
    AddressMode, BufferDesc, BufferImageCopy, BufferState, BufferUsage, Device, Extent, Filter,
    ImageDesc, ImageHandle, ImageMemory, ImageState, ImageUsage, MemoryClass, Rect, SamplerDesc,
    Sharing,
};
use lactose_task::JobContext;

use super::cooked;
use super::cull::run;
use crate::common::{PATIENCE, REGION, TARGET, key, world_pass};
use crate::shared::field::{handle, on, plain, position};

/// The target: small, so that the frame's error in 32-bit floats is far below each bound
/// (`README.md`, "The bounds").
const EXTENT: Extent = Extent { width: 64, height: 64 };

const PROJECTION: Projection = Projection { fov_y: 1.0, near: 0.1, far: 100.0 };

/// At yaw and pitch zero the eye is this far from the pivot along `+Z`, and looks along
/// `-Z` at the quad through the pivot: the distance every drawn pixel holds.
const BOOM: f32 = 2.0;

/// What the lit target holds at every pixel of a frame without the lighting: the geometry
/// pass's clear, opaque black (`shader::CLEAR`), in `TARGET`'s bytes.
const LIT_CLEAR: [u8; 4] = [0, 0, 0, 255];

/// The bytes of a texel of the lit target, then of each of the five targets in
/// `Target`'s order.
const TEXEL_BYTES: [u64; 6] = [4, 4, 4, 8, 8, 4];

/// The normal texture's texel that leans along `u`, and the one that leans along `v`:
/// `m = (byte - 128) / 127` is about a half along the lean, and one along `n`.
const LEAN_U: [u8; 4] = [192, 128, 255, 255];
const LEAN_V: [u8; 4] = [128, 192, 255, 255];

/// The leaning materials' normal scale: not one, so that a scale applied to `m.z` moves the
/// normal.
const NORMAL_SCALE: f32 = 0.75;

/// The surface texture's texel: occlusion, roughness and metallic.
const SURFACE: [u8; 4] = [128, 200, 64, 255];

/// The factors material's base colour: each the sRGB decoding of a byte's centre, so that
/// its encoding is exact.
const FACTORS_BASE: [f32; 3] = [0.2, 0.5, 0.8];

/// A turn of half a revolution about `+Y`, which shows the eye the quad's back face.
const BACK: [f32; 4] = [0.0, 1.0, 0.0, 0.0];
const UNTURNED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

// ---- The content ----

fn texture(texel: [u8; 4]) -> Texture {
    Texture {
        format: TextureFormat::Rgba8Unorm,
        width: 1,
        height: 1,
        mips: 1,
        texels: texel.to_vec(),
    }
}

fn uses(name: &str) -> MaterialTexture {
    let sampler = SamplerDesc {
        magnify: Filter::Nearest,
        minify: Filter::Nearest,
        mip: Filter::Nearest,
        address_u: AddressMode::ClampToEdge,
        address_v: AddressMode::ClampToEdge,
    };
    MaterialTexture { texture: AssetRef::new(AssetId::from_name(name)), sampler }
}

/// A quad of eight metres in the plane `z = 0` facing `+Z`, anticlockwise seen from it, of
/// one part of `axes` and one cluster of `material`. Its `u` grows along `+X`, or along
/// `-X` where `mirrored`, and its `v` along `+Y`.
fn quad(material: &str, axes: u32, mirrored: bool) -> Mesh {
    let corners = [(-4.0_f32, -4.0_f32), (4.0, -4.0), (4.0, 4.0), (-4.0, 4.0)];
    let vertices = corners
        .map(|(x, y)| {
            let u = (x + 4.0) / 8.0;
            let u = if mirrored { 1.0 - u } else { u };
            Vertex { position: [x, y, 0.0], normal: [0.0, 0.0, 1.0], uv: [u, (y + 4.0) / 8.0] }
        })
        .to_vec();
    Mesh {
        radius: 6.0,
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

/// The factors material: every factor of its own, and the surface texture.
fn factors() -> Material {
    let mut textures = [None; 4];
    textures[TextureUse::Surface.index()] = Some(uses("gbuffer/surface.texture"));
    Material {
        surface: 0,
        base_colour: [FACTORS_BASE[0], FACTORS_BASE[1], FACTORS_BASE[2], 1.0],
        emissive: [0.25, 1.5, 3.0],
        alpha_cutoff: 0.5,
        metallic: 0.75,
        roughness: 0.6,
        normal_scale: 1.0,
        occlusion: 1.0,
        textures,
    }
}

fn leaning(texture: &str) -> Material {
    let mut material = plain();
    material.normal_scale = NORMAL_SCALE;
    material.textures[TextureUse::Normal.index()] = Some(uses(texture));
    material
}

fn alpha(alpha: f32) -> Material {
    let mut material = plain();
    material.base_colour[3] = alpha;
    material
}

/// The meshes, each by its name, its material's name, its axes and whether its `u` is
/// mirrored.
const MESHES: [(&str, &str, u32, bool); 8] = [
    ("gbuffer/factors.mesh", "gbuffer/factors.material", 0, false),
    ("gbuffer/lean-u.mesh", "gbuffer/lean-u.material", Pipeline::TWO_SIDED, false),
    ("gbuffer/lean-u-mirrored.mesh", "gbuffer/lean-u.material", Pipeline::TWO_SIDED, true),
    ("gbuffer/lean-v.mesh", "gbuffer/lean-v.material", Pipeline::TWO_SIDED, false),
    ("gbuffer/alpha-below.mesh", "gbuffer/alpha-below.material", Pipeline::ALPHA_TESTED, false),
    ("gbuffer/alpha-at.mesh", "gbuffer/alpha-at.material", Pipeline::ALPHA_TESTED, false),
    ("gbuffer/alpha-above.mesh", "gbuffer/alpha-above.material", Pipeline::ALPHA_TESTED, false),
    ("gbuffer/alpha-below-opaque.mesh", "gbuffer/alpha-below.material", 0, false),
];

fn assets() -> Vec<UntypedHandle> {
    let mut assets = vec![
        handle("gbuffer/lean-u.texture", texture(LEAN_U)),
        handle("gbuffer/lean-v.texture", texture(LEAN_V)),
        handle("gbuffer/surface.texture", texture(SURFACE)),
        handle("gbuffer/factors.material", factors()),
        handle("gbuffer/lean-u.material", leaning("gbuffer/lean-u.texture")),
        handle("gbuffer/lean-v.material", leaning("gbuffer/lean-v.texture")),
        handle("gbuffer/alpha-below.material", alpha(0.25)),
        handle("gbuffer/alpha-at.material", alpha(0.5)),
        handle("gbuffer/alpha-above.material", alpha(0.75)),
    ];
    for (name, material, axes, mirrored) in MESHES {
        assets.push(handle(name, quad(material, axes, mirrored)));
    }
    assets
}

fn mesh(name: &str) -> AssetId {
    assert!(MESHES.iter().any(|m| m.0 == name), "a mesh of the test's");
    AssetId::from_name(name)
}

// ---- What the stages write, by hand ----

/// The sample of a material of factors alone over the default textures, with `alpha`.
fn plain_sample(alpha: f32) -> SurfaceSample {
    SurfaceSample {
        base_colour: [1.0; 3],
        alpha,
        normal: [0.0, 0.0, 1.0],
        roughness: 1.0,
        emissive: [0.0; 3],
        metallic: 0.0,
        occlusion: 1.0,
        model: SurfaceSample::STANDARD,
    }
}

/// The factors material's sample: "The standard surface" over the default base, normal and
/// emissive textures and the surface texture's texel.
fn factors_sample() -> SurfaceSample {
    let [occlusion, roughness, metallic, _] = SURFACE.map(|b| f32::from(b) / 255.0);
    let material = factors();
    SurfaceSample {
        base_colour: FACTORS_BASE,
        alpha: 1.0,
        normal: [0.0, 0.0, 1.0],
        roughness: (material.roughness * roughness).clamp(0.0, 1.0),
        emissive: material.emissive,
        metallic: (material.metallic * metallic).clamp(0.0, 1.0),
        occlusion: 1.0 + material.occlusion * (occlusion - 1.0),
        model: SurfaceSample::STANDARD,
    }
}

/// The normal "The standard surface" gives the texel `texel` in the frame `[t, b, n]`, in
/// 64-bit floats: `normalize(m.x * t - m.y * b + m.z * n)` with `m.x` and `m.y` scaled by
/// [`NORMAL_SCALE`], then reversed on a back face.
fn leaned(texel: [u8; 4], [t, b, n]: [[f64; 3]; 3], back: bool) -> [f32; 3] {
    let scale = [f64::from(NORMAL_SCALE), f64::from(NORMAL_SCALE), 1.0];
    let m = [0, 1, 2].map(|c| (f64::from(texel[c]) - 128.0) / 127.0 * scale[c]);
    let sum: [f64; 3] = core::array::from_fn(|a| m[0] * t[a] - m[1] * b[a] + m[2] * n[a]);
    let length = sum.iter().map(|x| x * x).sum::<f64>().sqrt();
    let sign = if back { -1.0 } else { 1.0 };
    sum.map(|x| (sign * x / length) as f32)
}

/// The frame of a quad facing the eye, `u` along `+X`; mirrored, `u` along `-X`; and the
/// quad turned by [`BACK`], whose front face's frame is the first turned.
const FACING: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const MIRRORED: [[f64; 3]; 3] = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const TURNED: [[f64; 3]; 3] = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];

/// How a case's normal is compared: a flat texel's word within one unit of each
/// coordinate's sixteen bits, a leaning one's decoded normal within 1/256 of each component.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lean {
    Flat,
    Leaning,
}

// ---- The rig ----

struct Rig {
    renderer: Renderer,
    graph: RenderGraph,
    input: LatestSample,
    target: ImageHandle,
    tick: u32,
    next: Option<Vec<InstanceRow>>,
}

/// What a frame read back: the lit target's bytes, then each of the five targets'.
struct Images([Vec<u8>; 6]);

impl Images {
    fn texel(&self, pixel: usize) -> GBufferTexel {
        let at = |image: usize| {
            let size = TEXEL_BYTES[image] as usize;
            &self.0[image][pixel * size..(pixel + 1) * size]
        };
        let halves = |bytes: &[u8]| -> [u16; 4] {
            core::array::from_fn(|i| u16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]]))
        };
        GBufferTexel {
            base: at(1).try_into().expect("four bytes"),
            normal: u32::from_le_bytes(at(2).try_into().expect("four bytes")),
            emissive: halves(at(3)),
            motion: halves(at(4)),
            distance: f32::from_le_bytes(at(5).try_into().expect("four bytes")),
        }
    }

    fn lit(&self, pixel: usize) -> [u8; 4] {
        self.0[0][pixel * 4..pixel * 4 + 4].try_into().expect("four bytes")
    }
}

impl Rig {
    fn new(device: &Arc<dyn Device>) -> Self {
        Self::with_lanes(device, 1)
    }

    /// A rig whose scene carries `lanes` textures of each mip count a frame.
    fn with_lanes(device: &Arc<dyn Device>, lanes: u32) -> Self {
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
        let shaders =
            Shaders { scatter: &scatter, vertex: &vertex, fragment: &fragment, target: TARGET };
        let desc = RendererDesc { instances: 4, rows: 20, regions: 2, shaders: Some(shaders) };
        let cull = CullShaders { reset: &reset, cull: &cull, finish: &finish, compact: &compact };
        let shaders = SceneShaders { tag: &tag, vacate: &vacate, skin: None, cull: Some(cull) };
        let meshes = MESHES.len() as u32;
        let scene = SceneDesc {
            static_instances: 1,
            mesh_records: meshes * 3,
            clusters: meshes,
            vertices: meshes * 4,
            index_bytes: meshes * 6 * 4,
            skin_vertices: 0,
            materials: 6,
            // The two defaults and the test's three.
            textures: 5,
            texture_bytes: 64,
            entries: 16,
            triangles: [8; Pipeline::COUNT],
            skinned_vertices: 0,
            palette_bones: 0,
            arrival_bytes: 1 << 16,
            texture_lanes: lanes,
            heap: HeapLayout { caller: 0, transients: 0 },
            shaders: Some(shaders),
        };
        let g_buffer = GBufferDesc {
            g_buffer: StagePair { vertex: &gv, fragment: &gf },
            lighting: None,
            lights: 0,
        };
        let renderer = Renderer::with_g_buffer(Arc::clone(device), &desc, &scene, &g_buffer)
            .expect("a renderer");
        let graph = RenderGraph::new(Arc::clone(device), &GraphDesc { jobs: 2, plans: 4 })
            .expect("a graph");
        let target = device
            .create_image(&ImageDesc {
                label: "target",
                format: TARGET,
                extent: EXTENT,
                mips: 1,
                layers: 1,
                usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
                memory: ImageMemory::Own,
                sharing: Sharing::Exclusive,
            })
            .expect("a target");
        Self { renderer, graph, input: LatestSample::new(), target, tick: 0, next: None }
    }

    fn device(&self) -> &Arc<dyn Device> {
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

    fn write(&mut self) {
        let Some(rows) = self.next.take() else { return };
        self.tick += 1;
        world_pass(&self.renderer, WorldKind::Server, Tick(self.tick), true, &rows);
    }

    /// A frame prepared and then torn, as a frame whose submit failed is.
    fn torn(&mut self) {
        self.open();
        self.write();
        self.renderer.prepare().expect("the frame prepares");
        self.renderer.torn();
    }

    /// Admits the test's region and carries frames until nothing is pending.
    fn arrive(&mut self, ctx: &mut JobContext<'_>, assets: &[UntypedHandle]) {
        self.renderer
            .admit(&RegionArrival { region: REGION, assets })
            .expect("the region is admitted");
        for frame in 0.. {
            if self.renderer.scene_stats().pending == 0 && frame > 0 {
                return;
            }
            self.frame(ctx, origin(), false);
            assert!(frame < 64, "the region arrives within 64 frames");
        }
    }

    /// A frame at fraction one with the camera's pivot at `pivot`, at yaw and pitch zero;
    /// the lit target and the five read back where `read` is set. Returns the camera the
    /// latch wrote.
    fn frame(
        &mut self,
        ctx: &mut JobContext<'_>,
        pivot: RenderPosition,
        read: bool,
    ) -> (CameraData, Option<Images>) {
        self.open();
        self.write();
        self.renderer.prepare().expect("the frame prepares");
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
            ready: None,
        });
        let view = FrameView { target, extent: EXTENT, fraction: 1.0 };
        let declared = self.renderer.declare(&mut decl, &view).expect("the frame declares");
        let scene = declared.scene.expect("a frame with a scene");
        let g_buffer = scene.g_buffer.expect("a frame with a G-buffer");
        let device = Arc::clone(self.device());
        let mut backs = Vec::new();
        if read {
            let mut sources = vec![target];
            sources.extend(g_buffer.targets);
            let mut copies: Vec<(ImageId, BufferId)> = Vec::new();
            for (&source, bytes) in sources.iter().zip(TEXEL_BYTES) {
                let size = u64::from(EXTENT.width * EXTENT.height) * bytes;
                let buffer = device
                    .create_buffer(&BufferDesc {
                        label: "read back",
                        size,
                        usage: BufferUsage::COPY_DESTINATION,
                        memory: MemoryClass::Readback,
                        sharing: Sharing::Exclusive,
                    })
                    .expect("a readback");
                let id = decl.import_buffer(&BufferImport {
                    label: "read back",
                    buffer,
                    sharing: Sharing::Exclusive,
                    initial: on(BufferState::Undefined),
                    last: on(BufferState::HostRead),
                    ready: None,
                });
                backs.push((buffer, size));
                copies.push((source, id));
            }
            let destinations: Vec<BufferId> = copies.iter().map(|copy| copy.1).collect();
            decl.copy_pass(
                &CopyPassDecl {
                    label: "read back",
                    image_sources: &sources,
                    image_destinations: &[],
                    buffer_sources: &[],
                    buffer_destinations: &destinations,
                },
                move |pass| {
                    let rect = Rect { x: 0, y: 0, extent: EXTENT };
                    let all = BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect };
                    for &(source, destination) in &copies {
                        pass.copy_image_to_buffer(source, destination, &[all]);
                    }
                },
            );
        }
        let compiled = self.graph.compile(decl).expect("the frame compiles");
        let recorded = self.graph.record(compiled, ctx).expect("the frame records");
        self.input.publish(RawSample { yaw: 0.0, pitch: 0.0, ..RawSample::IDLE });
        let latch = CameraLatch { pivot, input: &self.input, boom: BOOM, projection: PROJECTION };
        let camera = self.renderer.latch(&latch).expect("the latch").data;
        let point = self.graph.submit(recorded).expect("the frame submits");
        self.renderer.submitted(point);
        assert!(device.wait_timeline(point, PATIENCE).expect("a wait"), "the frame");
        if !read {
            return (camera, None);
        }
        let bytes: Vec<Vec<u8>> = backs
            .into_iter()
            .map(|(buffer, size)| {
                let mut out = Vec::new();
                device.invalidate_buffer(buffer, 0, size).expect("the invalidate");
                device
                    .read_buffer(buffer, 0, size, &mut |bytes| out.extend_from_slice(bytes))
                    .expect("a read");
                device.destroy_buffer(buffer).expect("a destroy");
                out
            })
            .collect();
        (camera, Some(Images(bytes.try_into().expect("six images"))))
    }

    fn finish(self) {
        let device = Arc::clone(self.device());
        let Self { renderer, graph, target, .. } = self;
        drop(graph);
        drop(renderer);
        device.destroy_image(target).expect("a destroy");
    }
}

fn origin() -> RenderPosition {
    position([0.0; 3])
}

fn row(n: u64, mesh: AssetId, at: [f64; 3], rotation: [f32; 4], jump: bool) -> InstanceRow {
    let key: StableKey = key(n);
    InstanceRow {
        key,
        mesh: AssetRef::new(mesh),
        transform: RenderTransform { position: position(at), rotation },
        no_interpolate: jump,
    }
}

// ---- The comparison ----

/// A case's sample and motion, or `None` where the stage discards.
type Expected = Option<(SurfaceSample, [f32; 2])>;

/// The largest difference a frame's pixels had from the expected texel, by field: units
/// of a byte, of a half float, of a sixteen-bit normal coordinate, the decoded normal's
/// largest component, and units in the last place of the distance.
#[derive(Default, Debug)]
struct Worst {
    base: u32,
    halves: u32,
    normal_bits: u32,
    normal: f32,
    distance: u32,
}

/// A half float's bits as an integer ordered as its value.
fn ordered(bits: u16) -> i32 {
    let magnitude = i32::from(bits & 0x7fff);
    if bits & 0x8000 != 0 { -magnitude } else { magnitude }
}

fn decoded(word: u32) -> [f32; 3] {
    let texel = GBufferTexel { normal: word, distance: 1.0, ..GBufferTexel::CLEARED };
    texel.surface().expect("a surface").normal
}

/// Compares every pixel of `images` with the texel the stage writes for `expected`'s sample
/// and motion at the quad's distance, or with the cleared pixel where `expected` is `None`,
/// within "The bounds"; the lit target the clear at every pixel.
fn compare(what: &str, images: &Images, expected: Expected, lean: Lean) -> Worst {
    let mut worst = Worst::default();
    for pixel in 0..(EXTENT.width * EXTENT.height) as usize {
        assert_eq!(images.lit(pixel), LIT_CLEAR, "{what}: the lit target at pixel {pixel}");
        let texel = images.texel(pixel);
        let Some((sample, motion)) = expected else {
            assert_eq!(texel, GBufferTexel::CLEARED, "{what}: a discarded pixel {pixel}");
            continue;
        };
        let packed = GBufferTexel::pack(&sample, motion, BOOM);
        let at = format!("{what}: pixel {pixel}, {texel:?} against {packed:?}");
        let ulps = texel.distance.to_bits().abs_diff(packed.distance.to_bits());
        assert!(ulps <= 4, "{at}: the distance");
        worst.distance = worst.distance.max(ulps);
        for c in 0..4 {
            let off = u32::from(texel.base[c].abs_diff(packed.base[c]));
            assert!(off <= 1, "{at}: base channel {c}");
            worst.base = worst.base.max(off);
        }
        let halves = texel.emissive.iter().chain(&texel.motion[..3]);
        for (got, want) in halves.zip(packed.emissive.iter().chain(&packed.motion[..3])) {
            let off = ordered(*got).abs_diff(ordered(*want));
            assert!(off <= 1, "{at}: a half float");
            worst.halves = worst.halves.max(off);
        }
        assert_eq!(texel.motion[3], packed.motion[3], "{at}: the model");
        match lean {
            Lean::Flat => {
                for shift in [0, 16] {
                    let coordinate = |word: u32| (word >> shift) & 0xffff;
                    let off = coordinate(texel.normal).abs_diff(coordinate(packed.normal));
                    assert!(off <= 1, "{at}: the normal's coordinate at bit {shift}");
                    worst.normal_bits = worst.normal_bits.max(off);
                }
            }
            Lean::Leaning => {
                let got = decoded(texel.normal);
                for (axis, want) in sample.normal.iter().enumerate() {
                    let off = (got[axis] - want).abs();
                    assert!(off <= 1.0 / 256.0, "{at}: the normal {got:?} along {axis}");
                    worst.normal = worst.normal.max(off);
                }
            }
        }
    }
    eprintln!("{what}: {worst:?}");
    worst
}

/// The motion of the quad's point at `now` under `camera` against the point at `before`
/// under `earlier`, as the host's `MotionView::motion` has it.
fn motion(camera: &CameraData, now: [f32; 3], earlier: &CameraData, before: [f32; 3]) -> [f32; 2] {
    MotionView::motion(camera.clip(now), earlier.clip(before))
}

// ---- The tests ----

#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn each_target_holds_the_stage_s_sample_packed() {
    run("each_target_holds_the_stage_s_sample_packed", |ctx, device| {
        let mut rig = Rig::new(device);
        rig.arrive(ctx, &assets());
        let lean = |texel, frame, back| {
            let mut sample = plain_sample(1.0);
            sample.normal = leaned(texel, frame, back);
            Some((sample, [0.0; 2]))
        };
        let cases: [(&str, &str, [f32; 4], Expected, Lean); 10] = [
            (
                "factors",
                "gbuffer/factors.mesh",
                UNTURNED,
                Some((factors_sample(), [0.0; 2])),
                Lean::Flat,
            ),
            ("lean u", "gbuffer/lean-u.mesh", UNTURNED, lean(LEAN_U, FACING, false), Lean::Leaning),
            (
                "lean u, mirrored",
                "gbuffer/lean-u-mirrored.mesh",
                UNTURNED,
                lean(LEAN_U, MIRRORED, false),
                Lean::Leaning,
            ),
            ("lean v", "gbuffer/lean-v.mesh", UNTURNED, lean(LEAN_V, FACING, false), Lean::Leaning),
            (
                "lean u, the back face",
                "gbuffer/lean-u.mesh",
                BACK,
                lean(LEAN_U, TURNED, true),
                Lean::Leaning,
            ),
            (
                "lean v, the back face",
                "gbuffer/lean-v.mesh",
                BACK,
                lean(LEAN_V, TURNED, true),
                Lean::Leaning,
            ),
            ("alpha below its cut-off", "gbuffer/alpha-below.mesh", UNTURNED, None, Lean::Flat),
            (
                "alpha at its cut-off",
                "gbuffer/alpha-at.mesh",
                UNTURNED,
                Some((plain_sample(0.5), [0.0; 2])),
                Lean::Flat,
            ),
            (
                "alpha above its cut-off",
                "gbuffer/alpha-above.mesh",
                UNTURNED,
                Some((plain_sample(0.75), [0.0; 2])),
                Lean::Flat,
            ),
            (
                "alpha below its cut-off, not alpha-tested",
                "gbuffer/alpha-below-opaque.mesh",
                UNTURNED,
                Some((plain_sample(0.25), [0.0; 2])),
                Lean::Flat,
            ),
        ];
        let mut all = Worst::default();
        for (n, (what, name, rotation, expected, lean)) in cases.into_iter().enumerate() {
            // A new instance each case, still under a still camera: its motion is zero.
            rig.pass(vec![row(n as u64 + 1, mesh(name), [0.0; 3], rotation, true)]);
            let (_, images) = rig.frame(ctx, origin(), true);
            let worst = compare(what, &images.expect("a read"), expected, lean);
            all.base = all.base.max(worst.base);
            all.halves = all.halves.max(worst.halves);
            all.normal_bits = all.normal_bits.max(worst.normal_bits);
            all.normal = all.normal.max(worst.normal);
            all.distance = all.distance.max(worst.distance);
        }
        eprintln!("the largest differences: {all:?}");
        rig.finish();
    });
}

#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_motion_target_holds_the_host_s_motion() {
    run("the_motion_target_holds_the_host_s_motion", |ctx, device| {
        let still = |n| row(n, mesh("gbuffer/factors.mesh"), [0.0; 3], UNTURNED, true);
        let sample = Some(factors_sample());
        let with = |motion| sample.map(|s| (s, motion));

        // The renderer's first frame, which carries its instance's mesh and material whole,
        // with the two default textures in two lanes: its own camera is the one before, and
        // the motion zero.
        let mut first = Rig::with_lanes(device, 2);
        let name = "gbuffer/alpha-above.mesh";
        let material = "gbuffer/alpha-above.material";
        let mesh_of = quad(material, Pipeline::ALPHA_TESTED, false);
        let assets_of = [handle(material, alpha(0.75)), handle(name, mesh_of)];
        first
            .renderer
            .admit(&RegionArrival { region: REGION, assets: &assets_of })
            .expect("the region is admitted");
        first.pass(vec![row(1, mesh(name), [0.0; 3], UNTURNED, true)]);
        let (_, images) = first.frame(ctx, position([0.1, 0.0, 0.0]), true);
        assert_eq!(first.renderer.scene_stats().pending, 0, "the first frame carries all");
        let expected = Some((plain_sample(0.75), [0.0; 2]));
        compare("the renderer's first frame", &images.expect("a read"), expected, Lean::Flat);
        first.finish();

        // Made after `first` is dropped: the two renderers' scenes write the same heap slots,
        // and a renderer's drop clears its own.
        let mut rig = Rig::new(device);
        rig.arrive(ctx, &assets());

        // An instance moved a tenth of a metre right in the image plane between two
        // ticks, under a still camera.
        rig.pass(vec![still(1)]);
        rig.frame(ctx, origin(), false);
        rig.pass(vec![row(1, mesh("gbuffer/factors.mesh"), [0.1, 0.0, 0.0], UNTURNED, false)]);
        let (camera, images) = rig.frame(ctx, origin(), true);
        let moved = motion(&camera, [0.1, 0.0, 0.0], &camera, [0.0; 3]);
        assert!(moved[0] > 0.01 && moved[1] == 0.0, "the instance moved right: {moved:?}");
        compare("an instance moved", &images.expect("a read"), with(moved), Lean::Flat);

        // A still instance under a camera moved a tenth of a metre right.
        rig.pass(vec![still(2)]);
        let (before, _) = rig.frame(ctx, origin(), false);
        let pivot = position([0.1, 0.0, 0.0]);
        let (camera, images) = rig.frame(ctx, pivot, true);
        let moved = motion(&camera, [0.0; 3], &before, [0.0; 3]);
        assert!(moved[0] < -0.01 && moved[1] == 0.0, "the camera moved right: {moved:?}");
        compare("a camera moved", &images.expect("a read"), with(moved), Lean::Flat);

        // The first frame after `torn`, from a camera moved since the frame before the
        // torn one: the camera before is the frame's own, and the motion zero.
        rig.frame(ctx, origin(), false);
        rig.torn();
        rig.pass(vec![still(3)]);
        let (_, images) = rig.frame(ctx, pivot, true);
        compare("the first frame after torn", &images.expect("a read"), with([0.0; 2]), Lean::Flat);
        rig.finish();
    });
}
