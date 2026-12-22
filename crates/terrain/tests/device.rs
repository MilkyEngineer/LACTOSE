//! The terrain on a device (`README.md`, "Proof"): the rows that need its stages to run, each
//! an ignored test that `cargo xtask gpu` runs in a process of its own under the Khronos layer
//! and, under MoltenVK, Metal's API and shader validation, and judges by decision 5.10's rule:
//! any message fails it. Its Metal step runs them again on native Metal, under Metal's
//! validation, with the cooked MSL ([`on_metal`]). The stages are `shaders/terrain/`'s and the
//! renderer's `shaders/renderer/`, which the run cooks into the directory
//! `LACTOSE_GPU_SHADERS` names.
//!
//! The terrain is registered with a renderer that has a G-buffer and the lighting, and every
//! frame is the renderer's: opened, lit, prepared, declared with the terrain's geometry among
//! the providers', recorded in a job, latched and submitted, then ended by the renderer's
//! `submitted` and the terrain's. What a frame drew is read back from its lit target and its
//! motion target and compared with **the reference** (`README.md`, "The reference"), which is
//! built on the host from the tiles and the latched view alone: the draw's triangles from
//! `clipmap`, `HeightTile::at` and `CameraData::clip`, rasterised in 64-bit floats, and each
//! pixel centre shaded by the renderer's host functions. A pixel within a quarter of a pixel
//! of an edge is not compared.
//!
//! The harness is copied from the renderer's device tests, which are its test code and
//! cannot be imported; each copied block names its source.

use std::collections::BTreeMap;
use std::f64::consts::SQRT_2;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use lactose_asset_api::{AssetVersion, UntypedHandle};
use lactose_ecs::RegionId;
use lactose_input_host::{LatestSample, RawSample};
use lactose_math::render::RenderPosition;
use lactose_math::{Scalar, Vec3};
use lactose_present_api::{Light, RenderTransform};
use lactose_renderer::graph::{
    BufferId, BufferImport, CopyPassDecl, FrameDecl, GraphDesc, ImageId, ImageImport, RenderGraph,
};
use lactose_renderer::{
    CameraLatch, CullShaders, FrameView, GBufferDesc, GBufferTexel, HeapLayout, LIT_TOLERANCE,
    LightHeader, LightRecord, LightSet, LightingShaders, MotionView, Opened, Pipeline, PlacedLight,
    Projection, RegionArrival, Renderer, RendererDesc, SceneDesc, SceneShaders, Shaders, StagePair,
    SurfaceSample, ViewData,
};
use lactose_rhi_api::{
    BufferDesc, BufferHandle, BufferImageCopy, BufferState, BufferUsage, CookedShader, Device,
    DeviceRequest, Extent, Format, HEAP_SLOTS_DEFAULT, ImageDesc, ImageHandle, ImageMemory,
    ImageState, ImageUsage, MemoryClass, Message, MessageSink, QueueRole, Rect, SAMPLERS_DEFAULT,
    Sharing, StateOn, Submit, TimelinePoint,
};
#[cfg(target_os = "macos")]
use lactose_rhi_metal::MetalDevice;
use lactose_rhi_vulkan::{Timestamps, VulkanDevice};
use lactose_task::{Executor, GraphBuilder, GraphNode, JobContext};
use lactose_terrain::{
    HeightSource, HeightTile, Terrain, TerrainDesc, TerrainSurface, clipmap, tile_asset,
};

// ---- The harness: `crates/renderer/tests/device.rs`, `Kept` to `cooked` ----

/// A sink that keeps what it is sent and prints each message in the form the run's judge
/// counts.
#[derive(Default)]
struct Kept(Mutex<Vec<String>>);

impl MessageSink for Kept {
    fn message(&self, message: &Message<'_>) {
        eprintln!("message: {message:?}");
        lock(&self.0).push(format!("{message:?}"));
    }
}

/// Whether the run asks for native Metal: `LACTOSE_GPU_BACKEND` is `metal`, as the Metal step
/// of `cargo xtask gpu` sets it. Otherwise the device is Vulkan's.
fn on_metal() -> bool {
    std::env::var("LACTOSE_GPU_BACKEND").is_ok_and(|backend| backend == "metal")
}

/// The request every device here is made from: the adapter `LACTOSE_GPU_ADAPTER` names or the
/// first, with the default heap and sampler table and no surface.
fn request(sink: &Arc<Kept>) -> DeviceRequest {
    DeviceRequest {
        adapter: std::env::var("LACTOSE_GPU_ADAPTER").ok(),
        surface: None,
        heap_slots: HEAP_SLOTS_DEFAULT,
        samplers: SAMPLERS_DEFAULT,
        pipeline_cache: Vec::new(),
        messages: Arc::clone(sink) as _,
    }
}

/// A device of the backend [`on_metal`] names.
fn make_device(sink: &Arc<Kept>) -> Arc<dyn Device> {
    if on_metal() {
        #[cfg(target_os = "macos")]
        return Arc::new(MetalDevice::new(request(sink)).expect("a Metal device"));
        #[cfg(not(target_os = "macos"))]
        panic!("native Metal is asked for off macOS");
    }
    Arc::new(VulkanDevice::new(request(sink)).expect("a Vulkan device"))
}

/// The extension of the cooked shaders of the backend [`on_metal`] names.
fn cooked_extension() -> &'static str {
    if on_metal() { "msl" } else { "spirv" }
}

/// The cooked shader `<dir>/<source>.<entry>` for the device's backend, which `cargo xtask
/// gpu` cooks from `shaders/` into the directory `LACTOSE_GPU_SHADERS` names.
fn cooked(name: &str) -> CookedShader {
    let dir = std::env::var_os("LACTOSE_GPU_SHADERS").expect("LACTOSE_GPU_SHADERS is set");
    let path = std::path::Path::new(&dir).join(format!("{name}.{}", cooked_extension()));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    CookedShader::decode(&bytes).expect("a cooked shader")
}

// ---- The job: `crates/renderer/tests/common/mod.rs`, `PATIENCE`, `executor`, `in_job` ----

/// The longest a test waits for a point or its job.
const PATIENCE: Duration = Duration::from_secs(20);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

type Body = Box<dyn FnOnce(&mut JobContext<'_>) + Send>;

struct Job(Mutex<Option<Body>>);

impl GraphNode for Job {
    fn name(&self) -> &'static str {
        "test::job"
    }

    fn units(&self) -> u32 {
        1
    }

    fn run(&self, _units: core::ops::Range<u32>, ctx: &mut JobContext<'_>) {
        let body = lock(&self.0).take().expect("one unit, run once");
        body(ctx);
    }
}

fn executor() -> Executor {
    Executor::builder().frame_workers(2).background_workers(1).build().expect("an executor")
}

/// Runs `body` as a job of `executor`'s and returns what it returned. A job that has not
/// returned within [`PATIENCE`] aborts the process with a message, so that a wait inside
/// the frame fails the test at the bound rather than at nextest's kill.
fn in_job<R: Send + 'static>(
    executor: &Executor,
    body: impl FnOnce(&mut JobContext<'_>) -> R + Send + 'static,
) -> R {
    let (done, returned) = mpsc::channel();
    let body: Body = Box::new(move |ctx| {
        // The receiver is gone only where the test thread has aborted.
        let _ = done.send(body(ctx));
    });
    let mut builder = GraphBuilder::new();
    builder.add_node(Arc::new(Job(Mutex::new(Some(body)))));
    let run = executor.run_graph(builder.build().expect("one node"));
    match returned.recv_timeout(PATIENCE) {
        Ok(out) => {
            executor.block_on(run).expect("the job runs");
            out
        }
        Err(error) => {
            eprintln!("the test's job did not return: {error}");
            std::process::abort();
        }
    }
}

// ---- The run: `crates/renderer/tests/device.rs`, `run` and `session` ----

/// Runs `body` with the test's device and an executor, then drops the last holder of the
/// device, so that every message of its destroy is sent, fails the test on any message,
/// and says it passed. Each frame is a job of its own, bounded by [`PATIENCE`]; the
/// reference is built on the test thread, outside the bound.
fn run(test: &str, body: impl FnOnce(&Arc<dyn Device>, &Executor)) {
    let sink = Arc::new(Kept::default());
    let device = make_device(&sink);
    let executor = executor();
    body(&device, &executor);
    executor.shutdown();
    assert_eq!(Arc::strong_count(&device), 1, "the test holds the device's last reference");
    drop(device);
    let texts = lock(&sink.0);
    assert!(texts.is_empty(), "the layer or the driver spoke: {texts:?}");
    eprintln!("{test}: passed");
}

// ---- The ground ----

/// The regions' side: 128 m.
const SIDE: u32 = 128;

/// The sixteen regions' cells, from `(-2, -2)` to `(1, 1)`.
fn cells() -> impl Iterator<Item = [i32; 2]> {
    (-2..2).flat_map(|z| (-2..2).map(move |x| [x, z]))
}

/// The two regions the views from above cross at level zero: either side of `z = 0`.
const NORTH: [i32; 2] = [0, 0];
const SOUTH: [i32; 2] = [0, -1];

/// The ground's height at a lattice point: `0.25 * |((x + z) mod 8) - 4| + z / 16`, the
/// modulo's answer from zero to seven. A multiple of 1/16, exact in an `f32`.
fn height(x: i32, z: i32) -> f32 {
    0.25 * ((x + z).rem_euclid(8) - 4).abs() as f32 + z as f32 / 16.0
}

type Tiles = BTreeMap<[i32; 2], HeightTile>;

/// The sixteen tiles, cut from one `HeightSource` over the ground, each held to the ground at
/// every sample.
fn ground() -> Tiles {
    let (origin, extent) = ([-256, -256], [512_u32, 512]);
    let samples = (0..=extent[1] as i32)
        .flat_map(|j| (0..=extent[0] as i32).map(move |i| height(origin[0] + i, origin[1] + j)))
        .collect();
    let source = HeightSource::new(origin, extent, samples).expect("the ground's heights");
    let mut tiles = Tiles::new();
    for cell in cells() {
        let tile = source.tile(cell, SIDE).expect("a cut").expect("a covered cell");
        let [ox, oz] = tile.origin();
        for z in oz..=oz + SIDE as i32 {
            for x in ox..=ox + SIDE as i32 {
                assert_eq!(tile.at(x, z), Some(height(x, z)), "the cut at ({x}, {z})");
            }
        }
        tiles.insert(cell, tile);
    }
    tiles
}

/// The tiles of `held` alone.
fn only(tiles: &Tiles, held: &[[i32; 2]]) -> Tiles {
    held.iter().map(|cell| (*cell, tiles[cell].clone())).collect()
}

/// The region of a cell of the sixteen.
fn region(cell: [i32; 2]) -> RegionId {
    RegionId(1 + (cell[0] + 2) as u64 + 4 * (cell[1] + 2) as u64)
}

// ---- The surface, the light and the views ----

/// The linear value whose sRGB encoding is the byte `k`'s centre:
/// `crates/renderer/tests/device/lighting.rs`, `texel_centre`. The test asserts that the
/// device's encoding of the value is the byte, so a platform's `powf` cannot move what is
/// compared.
#[allow(clippy::disallowed_methods, reason = "a test's colour, held to its byte")]
fn texel_centre(k: u8) -> f32 {
    let c = f64::from(k) / 255.0;
    let linear = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    linear as f32
}

/// The surface: a base colour whose encoding is a texel centre and a roughness of a half,
/// as "What keeps it at two" asks.
fn surface() -> TerrainSurface {
    TerrainSurface { base_colour: [160, 128, 96].map(texel_centre), roughness: 0.5 }
}

/// The sample the fragment stage packs for a face of `normal`.
fn sample(normal: [f32; 3]) -> SurfaceSample {
    let surface = surface();
    SurfaceSample {
        base_colour: surface.base_colour,
        alpha: 1.0,
        normal,
        roughness: surface.roughness,
        emissive: [0.0; 3],
        metallic: 0.0,
        occlusion: 1.0,
        model: SurfaceSample::STANDARD,
    }
}

/// The views' extent.
const EXTENT: Extent = Extent { width: 96, height: 64 };

/// A vertical field of view of 6.4 degrees, a near plane of 1 m and a far plane of 1,024 m.
const PROJECTION: Projection =
    Projection { fov_y: 6.4 * std::f32::consts::PI / 180.0, near: 1.0, far: 1024.0 };

/// The view's range: the far plane.
const RANGE: f32 = 1024.0;

/// The yaw that faces `+x`: at yaw zero the camera faces `-Z`, and a positive yaw turns
/// left.
const YAW: f32 = -std::f32::consts::FRAC_PI_2;

/// The lit target's format, the renderer's `Shaders::target` and the terrain's `lit`.
const TARGET: Format = Format::Rgba8Unorm;

/// The lit target's clear, `shader::CLEAR`, in `TARGET`'s bytes.
const LIT_CLEAR: [u8; 4] = [0, 0, 0, 255];

/// The frame's ambient.
const AMBIENT: [f32; 3] = [0.02, 0.02, 0.03];

/// The point light's colour; its place, intensity and range are [`light`]'s.
const LIGHT_COLOUR: [f64; 3] = [1.0, 0.9, 0.8];

/// A point `metres` from the origin: `crates/renderer/tests/device/cull.rs`, `position`.
fn position(metres: [f64; 3]) -> RenderPosition {
    let size = f64::from(RenderPosition::CELL_SIZE);
    let cell = metres.map(|x| (x / size).round());
    RenderPosition {
        cell: cell.map(|c| c as i32),
        offset: core::array::from_fn(|a| (metres[a] - cell[a] * size) as f32),
    }
}

/// The scale of level `level`: its spacing, `2^level` metres.
fn scale(level: u32) -> f64 {
    f64::from(1_u32 << level)
}

/// The one point light of the view of level `level`: `4 * 2^l` m above the ground the view
/// sees, at `(48.5 * 2^l, 4 * 2^l, 0.5)`, of intensity `4^l` and a range of `16 * 2^l` m,
/// which reaches every point of it.
fn light(level: u32) -> PlacedLight {
    let s = scale(level);
    let colour = LIGHT_COLOUR.map(Scalar::from_f64);
    let light = Light::point(
        Vec3::new(colour[0], colour[1], colour[2]),
        Scalar::from_f64(s * s),
        Scalar::from_f64(16.0 * s),
    );
    let position = position([48.5 * s, 4.0 * s, 0.5]);
    PlacedLight { transform: RenderTransform { position, rotation: [0.0, 0.0, 0.0, 1.0] }, light }
}

/// An orbit camera: its pivot, pitch and boom, at [`YAW`].
#[derive(Clone, Copy, Debug)]
struct Orbit {
    pivot: [f64; 3],
    pitch: f32,
    boom: f32,
}

impl Orbit {
    /// The view of level `level`: a pitch of -45 degrees, the pivot at
    /// `(0.5 + 48 * 2^l, 0, 0.5)` and a boom of `48 * 2^l * sqrt(2)` m, so the eye is at
    /// `(0.5, 48 * 2^l, 0.5)` and the clipmap's centre at `(0, 0)`.
    fn above(level: u32) -> Self {
        let s = scale(level);
        Self {
            pivot: [0.5 + 48.0 * s, 0.0, 0.5],
            pitch: -std::f32::consts::FRAC_PI_4,
            boom: (48.0 * s * SQRT_2) as f32,
        }
    }

    /// The view from below: the eye at `(0.5, -48, 0.5)`, its pivot 48 m ahead on x and a
    /// pitch of +45 degrees.
    fn below() -> Self {
        Self {
            pivot: [48.5, 0.0, 0.5],
            pitch: std::f32::consts::FRAC_PI_4,
            boom: (48.0 * SQRT_2) as f32,
        }
    }

    /// The same view with the pivot, and so the eye, moved `metres` along z.
    fn moved(self, metres: f64) -> Self {
        Self { pivot: [self.pivot[0], self.pivot[1], self.pivot[2] + metres], ..self }
    }

    fn pivot(&self) -> RenderPosition {
        position(self.pivot)
    }

    /// The view the latch gives, as the host computes it.
    fn view(&self, extent: Extent, projection: Projection) -> ViewData {
        ViewData::orbit(self.pivot(), YAW, self.pitch, self.boom, projection, extent, RANGE)
    }
}

// ---- The reference: `crates/renderer/tests/device/lighting.rs`, `Triangle` and `reference` ----

/// How far a compared pixel's centre is from every edge of every triangle, in pixels:
/// milestone 2's margin.
const MARGIN: f64 = 0.25;

/// A face of the draw as the reference rasterises it: its corners in the window, each one's
/// clip `w` and position before the camera's matrix, the sample it packs, and its level and
/// region.
struct Face {
    window: [[f64; 2]; 3],
    w: [f64; 3],
    points: [[f32; 3]; 3],
    sample: SurfaceSample,
    level: u32,
    region: [i32; 2],
}

/// A pixel's nearest face: its `w`, its index and each corner's weight.
type Nearest = (f64, usize, [f64; 3]);

/// The least and the greatest of three coordinates.
fn bounds(values: [f64; 3]) -> [f64; 2] {
    values.into_iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], x| {
        [if x < low { x } else { low }, if x > high { x } else { high }]
    })
}

/// What the reference holds a pixel to.
#[derive(Clone, Copy, Debug)]
enum Pixel {
    /// Within the margin of an edge: not compared.
    Skip,
    /// Covered by no face: the clear.
    Clear,
    /// The nearest face's, at the centre's `w` and the centre's weight of each corner in the
    /// window.
    Terrain { face: usize, w: f64, weights: [f64; 3] },
}

/// The draw of the tiles of a scene from a latched view, at each pixel centre.
struct Reference {
    view: ViewData,
    extent: Extent,
    faces: Vec<Face>,
    pixels: Vec<Pixel>,
}

impl Reference {
    /// The faces of the draw over `tiles` from `view`, as "The reference" builds them, and
    /// each pixel's nearest.
    fn new(tiles: &Tiles, view: &ViewData, extent: Extent, projection: Projection) -> Self {
        let (width, height) = (f64::from(extent.width), f64::from(extent.height));
        let cell = view.camera.cell;
        let mut faces = Vec::new();
        let centre = clipmap::centre(RenderPosition { cell, offset: view.eye });
        // A camera no terrain is drawn from draws no face.
        let triangles = if centre.is_some() { clipmap::VERTICES / 3 } else { 0 };
        let centre = centre.unwrap_or_default();
        for k in 0..triangles {
            let mut corners = [([0; 2], 0.0_f32); 3];
            let mut drawn = None;
            for (n, corner) in corners.iter_mut().enumerate() {
                let Some(vertex) = clipmap::vertex(centre, 3 * k + n as u32) else { break };
                let region = clipmap::cell_of(vertex.quad, SIDE);
                let Some(tile) = tiles.get(&region) else { break };
                let [x, z] = vertex.point;
                let height = tile.at(x, z).expect("the stitched point is in the quad's tile");
                *corner = (vertex.point, height);
                drawn = (n == 2).then_some((vertex.level, region));
            }
            let Some((level, region)) = drawn else { continue };
            let points = corners.map(|(point, height)| clipmap::relative(point, height, cell));
            let clips = points.map(|p| view.camera.clip(p).map(f64::from));
            // A corner before the near plane: no ground of the views is within a metre of
            // the eye's plane and in the frustum, so a face left out here could only fail the
            // comparison, never pass it.
            if clips.iter().any(|c| c[3] <= f64::from(projection.near)) {
                continue;
            }
            let window = clips
                .map(|[x, y, _, w]| [(x / w + 1.0) / 2.0 * width, (1.0 - y / w) / 2.0 * height]);
            let [a, b, c] = window;
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            // The front runs anticlockwise as displayed, which is a negative area with the
            // window's y down; a face of no area is left out.
            if area >= 0.0 {
                continue;
            }
            let ([low_x, high_x], [low_y, high_y]) =
                (bounds(window.map(|p| p[0])), bounds(window.map(|p| p[1])));
            if high_x < -1.0 || low_x > width + 1.0 || high_y < -1.0 || low_y > height + 1.0 {
                continue;
            }
            // The stage's normal: `(b - a) x (c - a)`, its x and z differences integers.
            let across = |n: usize| {
                let (p, h) = corners[n];
                let (p0, h0) = corners[0];
                [(p[0] - p0[0]) as f32, h - h0, (p[1] - p0[1]) as f32]
            };
            let (u, v) = (across(1), across(2));
            let normal =
                [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let length =
                (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
            let normal = normal.map(|c| c / length);
            let w = clips.map(|c| c[3]);
            faces.push(Face { window, w, points, sample: sample(normal), level, region });
        }
        // Whether a pixel is within the margin of an edge, and its nearest face.
        let mut nearest: Vec<(bool, Option<Nearest>)> =
            vec![(false, None); (extent.width * extent.height) as usize];
        for (index, face) in faces.iter().enumerate() {
            let [a, b, c] = face.window;
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            let sign = area.signum();
            // The pixels whose centres are within a pixel of the face's bounds: every one
            // within the margin of one of its edges.
            let span = |axis: usize, size: u32| {
                let [low, high] = bounds(face.window.map(|p| p[axis]));
                let size = f64::from(size);
                let [low, high] = [low - 1.0, high + 1.0].map(|x| if x < 0.0 { 0.0 } else { x });
                (low as u32)..(if high > size { size } else { high } as u32)
            };
            for py in span(1, extent.height) {
                for px in span(0, extent.width) {
                    let centre = [f64::from(px) + 0.5, f64::from(py) + 0.5];
                    // Each corner's weight, and the centre's distance in pixels from the edge
                    // opposite it, positive inside.
                    let edge = |p: [f64; 2], q: [f64; 2]| {
                        let e =
                            (q[0] - p[0]) * (centre[1] - p[1]) - (q[1] - p[1]) * (centre[0] - p[0]);
                        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
                        let length = (dx * dx + dy * dy).sqrt();
                        (sign * e / area.abs(), sign * e / length)
                    };
                    let edges = [edge(b, c), edge(c, a), edge(a, b)];
                    let at = &mut nearest[(py * extent.width + px) as usize];
                    if edges.iter().any(|&(_, d)| d <= -MARGIN) {
                        continue;
                    }
                    if edges.iter().any(|&(_, d)| d < MARGIN) {
                        at.0 = true;
                        continue;
                    }
                    let inverse: f64 = (0..3).map(|k| edges[k].0 / face.w[k]).sum();
                    let w = 1.0 / inverse;
                    if at.1.is_none_or(|(near, ..)| w < near) {
                        at.1 = Some((w, index, edges.map(|e| e.0)));
                    }
                }
            }
        }
        let pixels = nearest
            .into_iter()
            .map(|at| match at {
                (true, _) => Pixel::Skip,
                (false, None) => Pixel::Clear,
                (false, Some((w, face, weights))) => Pixel::Terrain { face, w, weights },
            })
            .collect();
        Self { view: *view, extent, faces, pixels }
    }

    /// The packed texel of a compared terrain pixel, of motion `motion`.
    fn texel(&self, face: usize, w: f64, motion: [f32; 2]) -> GBufferTexel {
        GBufferTexel::pack(&self.faces[face].sample, motion, w as f32)
    }

    /// The reference's bytes at each pixel under `set`, `None` where it is not compared.
    fn shaded(&self, set: &Set) -> Vec<Option<[u8; 4]>> {
        let (header, records) = set.lit();
        let view = &self.view;
        self.pixels
            .iter()
            .enumerate()
            .map(|(at, pixel)| match *pixel {
                Pixel::Skip => None,
                Pixel::Clear => Some(LIT_CLEAR),
                Pixel::Terrain { face, w, .. } => {
                    let texel = self.texel(face, w, [0.0; 2]);
                    let read = texel.surface().expect("a surface");
                    let pixel = [at as u32 % self.extent.width, at as u32 / self.extent.width];
                    let point = view.surface_point(self.extent, pixel, texel.distance);
                    Some(header.display(read.lit(point, view, &header, &records)))
                }
            })
            .collect()
    }

    /// The greatest channel of radiance at a compared terrain pixel under `lights`, before
    /// the exposure.
    fn brightest(&self, lights: &[PlacedLight]) -> f32 {
        let set = Set { lights: lights.to_vec(), exposure: 1.0 };
        let (header, records) = set.lit();
        let mut most = 0.0_f32;
        for (at, pixel) in self.pixels.iter().enumerate() {
            if let Pixel::Terrain { face, w, .. } = *pixel {
                let texel = self.texel(face, w, [0.0; 2]);
                let read = texel.surface().expect("a surface");
                let pixel = [at as u32 % self.extent.width, at as u32 / self.extent.width];
                let point = self.view.surface_point(self.extent, pixel, texel.distance);
                let lit = read.lit(point, &self.view, &header, &records);
                most = lit.into_iter().fold(most, |most, c| if c > most { c } else { most });
            }
        }
        most
    }

    /// The compared terrain pixels: each one's index, face, `w` and weights.
    fn terrain(&self) -> impl Iterator<Item = (usize, usize, f64, [f64; 3])> + '_ {
        self.pixels.iter().enumerate().filter_map(|(at, pixel)| match *pixel {
            Pixel::Terrain { face, w, weights } => Some((at, face, w, weights)),
            _ => None,
        })
    }

    /// The compared terrain pixels of each level and region.
    fn counts(&self) -> BTreeMap<(u32, [i32; 2]), usize> {
        let mut counts = BTreeMap::new();
        for (_, face, ..) in self.terrain() {
            let face = &self.faces[face];
            *counts.entry((face.level, face.region)).or_default() += 1;
        }
        counts
    }

    /// The point of a compared terrain pixel on its face, before the camera's matrix: the
    /// corners weighted for the perspective.
    fn point(&self, face: usize, w: f64, weights: [f64; 3]) -> [f32; 3] {
        let face = &self.faces[face];
        core::array::from_fn(|axis| {
            let sum: f64 =
                (0..3).map(|k| weights[k] / face.w[k] * f64::from(face.points[k][axis])).sum();
            (sum * w) as f32
        })
    }

    /// The greatest difference in a channel between a compared terrain pixel and the
    /// compared terrain pixel beside it, across and down, under `set`.
    fn neighbours(&self, set: &Set) -> (u8, u8) {
        let shaded = self.shaded(set);
        let terrain: Vec<Option<[u8; 4]>> = self
            .pixels
            .iter()
            .zip(&shaded)
            .map(|(pixel, bytes)| {
                matches!(pixel, Pixel::Terrain { .. }).then_some(*bytes).flatten()
            })
            .collect();
        let width = self.extent.width as usize;
        let off = |a: Option<[u8; 4]>, b: Option<[u8; 4]>| match (a, b) {
            (Some(a), Some(b)) => (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0),
            _ => 0,
        };
        let (mut across, mut down) = (0, 0);
        for at in 0..terrain.len() {
            if at % width > 0 {
                across = across.max(off(terrain[at - 1], terrain[at]));
            }
            if at >= width {
                down = down.max(off(terrain[at - width], terrain[at]));
            }
        }
        (across, down)
    }
}

/// A frame's light: the one point light and the exposure, with [`AMBIENT`].
#[derive(Clone)]
struct Set {
    lights: Vec<PlacedLight>,
    exposure: f32,
}

impl Set {
    /// The light of level `level`'s view, under an exposure at which no compared channel of
    /// `reference` is clamped.
    fn for_level(level: u32, reference: &Reference) -> Self {
        let lights = vec![light(level)];
        let exposure = 0.75 / reference.brightest(&lights);
        Self { lights, exposure }
    }

    fn lit(&self) -> (LightHeader, Vec<LightRecord>) {
        let records: Vec<LightRecord> = self.lights.iter().filter_map(LightRecord::of).collect();
        assert_eq!(records.len(), self.lights.len(), "every light is recorded");
        let header =
            LightHeader { count: records.len() as u32, ambient: AMBIENT, exposure: self.exposure };
        (header, records)
    }
}

/// The device's image against the reference's at every compared pixel, within
/// `LIT_TOLERANCE` in each channel: `crates/renderer/tests/device/lighting.rs`, `compare`.
/// The largest difference and the pixels compared.
fn compare(what: &str, device: &[[u8; 4]], reference: &[Option<[u8; 4]>]) -> (u8, usize) {
    let mut worst = 0;
    let mut compared = 0;
    for (at, (got, want)) in device.iter().zip(reference).enumerate() {
        let Some(want) = want else { continue };
        compared += 1;
        let off = (0..4).map(|c| got[c].abs_diff(want[c])).max().expect("four channels");
        let (x, y) = (at as u32 % EXTENT.width, at as u32 / EXTENT.width);
        assert!(
            off <= LIT_TOLERANCE,
            "{what}: pixel ({x}, {y}) is {got:?}, the reference's {want:?}"
        );
        worst = worst.max(off);
    }
    (worst, compared)
}

/// A half float's bits as an integer that orders as the value does:
/// `crates/renderer/tests/device/gbuffer.rs`, `ordered`.
fn ordered(bits: u16) -> i32 {
    let magnitude = i32::from(bits & 0x7fff);
    if bits & 0x8000 != 0 { -magnitude } else { magnitude }
}

// ---- The rig: `crates/renderer/tests/device/lighting.rs`, `made` and `Rig` ----

/// The renderer's G-buffer targets' index of the motion target.
const MOTION: usize = 3;

/// The bytes of a texel of the lit target and of the motion target.
const TEXEL_BYTES: [u64; 2] = [4, 8];

/// The heap slots a rig's scene takes: its two default textures. The device has one heap,
/// so the rigs of one test, which live at once, each take the slots after the rigs before it.
const RIG_SLOTS: u32 = 2;

/// The terrain's two stages, the vertex stage first.
fn stages() -> [CookedShader; 2] {
    ["terrain/terrain.vs_main", "terrain/terrain.fs_main"].map(cooked)
}

/// A description of the sixteen regions' terrain over `stages`, with `staging` slots.
fn desc(stages: &[CookedShader; 2], staging: u32) -> TerrainDesc<'_> {
    TerrainDesc {
        side: SIDE,
        capacity: 16,
        table: 4,
        staging,
        stages: StagePair { vertex: &stages[0], fragment: &stages[1] },
        lit: TARGET,
        surface: surface(),
    }
}

/// A renderer with a G-buffer and the lighting, with the terrain of `terrain` registered
/// where one is given, the `rig`th of the rigs that live at once on `device`.
fn made(device: &Arc<dyn Device>, terrain: Option<&TerrainDesc<'_>>, rig: u32) -> Renderer {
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
    let [dv, df, fv, ff, bin, lv, lf] = [
        "renderer/depth_only.vs_main",
        "renderer/depth_only.fs_main",
        "renderer/forward.vs_main",
        "renderer/forward.fs_main",
        "renderer/bin.cs_main",
        "renderer/lighting.vs_main",
        "renderer/lighting.fs_main",
    ]
    .map(cooked);
    let shaders =
        Shaders { scatter: &scatter, vertex: &vertex, fragment: &fragment, target: TARGET };
    let desc = RendererDesc { instances: 8, rows: 16, regions: 2, shaders: Some(shaders) };
    let cull = CullShaders { reset: &reset, cull: &cull, finish: &finish, compact: &compact };
    let shaders = SceneShaders { tag: &tag, vacate: &vacate, skin: None, cull: Some(cull) };
    // The scene holds nothing: the terrain is the frame's one surface.
    let scene = SceneDesc {
        static_instances: 1,
        mesh_records: 3,
        clusters: 1,
        vertices: 4,
        index_bytes: 24,
        skin_vertices: 0,
        materials: 2,
        textures: RIG_SLOTS,
        texture_bytes: 64,
        entries: 64,
        triangles: [128; Pipeline::COUNT],
        skinned_vertices: 0,
        palette_bones: 0,
        arrival_bytes: 1 << 16,
        texture_lanes: 1,
        heap: HeapLayout { caller: rig * RIG_SLOTS + Terrain::HEAP_SLOTS, transients: 0 },
        shaders: Some(shaders),
    };
    let pair = |vertex, fragment| StagePair { vertex, fragment };
    let lighting = LightingShaders {
        depth_only: pair(&dv, &df),
        forward: pair(&fv, &ff),
        bin: &bin,
        lighting: pair(&lv, &lf),
    };
    let g_buffer = GBufferDesc { g_buffer: pair(&gv, &gf), lighting: Some(lighting), lights: 4 };
    let mut renderer =
        Renderer::with_g_buffer(Arc::clone(device), &desc, &scene, &g_buffer).expect("a renderer");
    if let Some(terrain) = terrain {
        let terrain = Terrain::new(Arc::clone(device), terrain).expect("a terrain");
        renderer.add_feature(Box::new(terrain));
    }
    renderer
}

/// What a frame is drawn with.
#[derive(Clone, Copy)]
struct Shot {
    orbit: Orbit,
    /// The point the target's import waits for, if the frame is held.
    held: Option<TimelinePoint>,
    /// The target the frame draws into: a frame held in flight shares none with the frame
    /// after it.
    back: usize,
    /// Whether the lit target and the motion target are read back.
    read: bool,
}

impl Shot {
    /// A frame from `orbit` into target 0, read back.
    fn read(orbit: Orbit) -> Self {
        Self { orbit, held: None, back: 0, read: true }
    }

    /// A frame from `orbit` into target 0, not read back.
    fn plain(orbit: Orbit) -> Self {
        Self { read: false, ..Self::read(orbit) }
    }
}

/// A frame submitted: its point, its latched view, and its readbacks.
struct Sent {
    point: TimelinePoint,
    view: ViewData,
    backs: Vec<(BufferHandle, u64)>,
}

/// What a frame read back: its view, the lit target's pixels and the motion target's
/// halves.
struct Read {
    view: ViewData,
    pixels: Vec<[u8; 4]>,
    motion: Vec<[u16; 4]>,
}

struct Rig {
    renderer: Renderer,
    graph: RenderGraph,
    input: LatestSample,
    targets: [ImageHandle; 2],
    extent: Extent,
    projection: Projection,
    set: Set,
}

impl Rig {
    fn new(
        device: &Arc<dyn Device>,
        terrain: Option<&TerrainDesc<'_>>,
        rig: u32,
        extent: Extent,
        projection: Projection,
    ) -> Self {
        let renderer = made(device, terrain, rig);
        let graph = RenderGraph::new(Arc::clone(device), &GraphDesc { jobs: 2, plans: 4 })
            .expect("a graph");
        let targets = [0, 1].map(|_| {
            device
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
                .expect("a target")
        });
        let set = Set { lights: Vec::new(), exposure: 1.0 };
        Self { renderer, graph, input: LatestSample::new(), targets, extent, projection, set }
    }

    fn device(&self) -> &Arc<dyn Device> {
        self.renderer.device()
    }

    fn terrain(&mut self) -> &mut Terrain {
        self.renderer.feature_mut::<Terrain>().expect("the terrain is registered")
    }

    /// Admits the region of `cell` with its tile of `tiles`.
    fn arrive(&mut self, tiles: &Tiles, cell: [i32; 2]) {
        let version = AssetVersion::from_bits(1).expect("non-zero");
        let tile = tiles[&cell].clone();
        let handle = UntypedHandle::new(tile_asset(region(cell)).id(), version, tile);
        let arrival = RegionArrival { region: region(cell), assets: &[handle] };
        self.terrain().admit(&arrival).expect("the tile is admitted");
    }

    /// The bytes no submitted frame has carried yet of the tile of `cell`'s region.
    fn pending(&mut self, cell: [i32; 2]) -> u64 {
        self.terrain().region(region(cell)).expect("the region is held").pending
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

    /// The next frame opened, lit, prepared, declared with the lit target and the motion
    /// target copied out where `shot` reads them, compiled and recorded; then `between`
    /// called, the camera latched, and the frame submitted and ended by the renderer's
    /// `submitted` and the terrain's.
    fn frame<R>(
        &mut self,
        ctx: &mut JobContext<'_>,
        shot: Shot,
        between: impl FnOnce(&mut Self) -> R,
    ) -> (Sent, R) {
        self.open();
        let set = &self.set;
        let lights = LightSet { lights: &set.lights, ambient: AMBIENT, exposure: set.exposure };
        self.renderer.lights(&lights).expect("the lights are handed over");
        self.renderer.prepare().expect("the frame prepares");
        self.renderer.set_range(RANGE).expect("the range");
        let mut decl = FrameDecl::new(1);
        let last = if shot.read { ImageState::CopySource } else { ImageState::ColourAttachment };
        let target = decl.import_image(&ImageImport {
            label: "target",
            image: self.targets[shot.back],
            mips: 1,
            layers: 1,
            sharing: Sharing::Exclusive,
            initial: on(ImageState::Undefined),
            last: on(last),
            handoff: None,
            ready: shot.held,
        });
        let extent = self.extent;
        let view = FrameView { target, extent, fraction: 1.0 };
        let declared = self.renderer.declare(&mut decl, &view).expect("the frame declares");
        let g_buffer = declared.scene.and_then(|scene| scene.g_buffer).expect("a G-buffer");
        let device = Arc::clone(self.device());
        let mut backs = Vec::new();
        if shot.read {
            let sources = [target, g_buffer.targets[MOTION]];
            let mut copies: Vec<(ImageId, BufferId)> = Vec::new();
            for (source, bytes) in sources.into_iter().zip(TEXEL_BYTES) {
                let size = u64::from(extent.width * extent.height) * bytes;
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
                    let rect = Rect { x: 0, y: 0, extent };
                    let all = BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect };
                    for &(source, destination) in &copies {
                        pass.copy_image_to_buffer(source, destination, &[all]);
                    }
                },
            );
        }
        let compiled = self.graph.compile(decl).expect("the frame compiles");
        let recorded = self.graph.record(compiled, ctx).expect("the frame records");
        let between = between(self);
        let Orbit { pitch, boom, .. } = shot.orbit;
        self.input.publish(RawSample { yaw: YAW, pitch, ..RawSample::IDLE });
        let pivot = shot.orbit.pivot();
        let latch = CameraLatch { pivot, input: &self.input, boom, projection: self.projection };
        let camera = self.renderer.latch(&latch).expect("the latch").data;
        let point = self.graph.submit(recorded).expect("the frame submits");
        self.renderer.submitted(point);
        if let Some(terrain) = self.renderer.feature_mut::<Terrain>() {
            terrain.submitted(point);
        }
        let view = shot.orbit.view(extent, self.projection);
        assert_eq!(view.camera, camera, "the view is the latched camera's");
        (Sent { point, view, backs }, between)
    }

    fn finish(self) {
        let device = Arc::clone(self.device());
        let Self { renderer, graph, targets, .. } = self;
        drop(graph);
        drop(renderer);
        for target in targets {
            device.destroy_image(target).expect("a destroy");
        }
    }
}

fn on<S>(state: S) -> StateOn<S> {
    StateOn { state, queue: QueueRole::Graphics }
}

/// A rig and the executor its frames are recorded in, each frame a job of its own.
struct Gpu<'e> {
    rig: Arc<Mutex<Rig>>,
    executor: &'e Executor,
}

impl<'e> Gpu<'e> {
    fn new(executor: &'e Executor, rig: Rig) -> Self {
        Self { rig: Arc::new(Mutex::new(rig)), executor }
    }

    fn rig(&self) -> MutexGuard<'_, Rig> {
        lock(&self.rig)
    }

    fn device(&self) -> Arc<dyn Device> {
        Arc::clone(self.rig().device())
    }

    /// A frame of `shot`, submitted.
    fn send(&self, shot: Shot) -> Sent {
        self.send_with(shot, |_| ()).0
    }

    /// A frame of `shot`, with `between` called after it is recorded and before its latch.
    fn send_with<R: Send + 'static>(
        &self,
        shot: Shot,
        between: impl FnOnce(&mut Rig) -> R + Send + 'static,
    ) -> (Sent, R) {
        let rig = Arc::clone(&self.rig);
        in_job(self.executor, move |ctx| lock(&rig).frame(ctx, shot, between))
    }

    /// Waits for a frame and reads back what it copied out.
    fn read(&self, sent: Sent) -> Read {
        let device = self.device();
        assert!(device.wait_timeline(sent.point, PATIENCE).expect("a wait"), "the frame");
        let mut bytes: Vec<Vec<u8>> = sent
            .backs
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
        let (pixels, motion) = match bytes.len() {
            0 => (Vec::new(), Vec::new()),
            _ => {
                let motion = bytes.pop().expect("the motion");
                let pixels = bytes.pop().expect("the pixels");
                let motion = motion
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|b| core::array::from_fn(|i| u16::from_le_bytes([b[2 * i], b[2 * i + 1]])))
                    .collect();
                (pixels.as_chunks::<4>().0.to_vec(), motion)
            }
        };
        Read { view: sent.view, pixels, motion }
    }

    /// A frame of `shot`, waited for and read back.
    fn frame(&self, shot: Shot) -> Read {
        let sent = self.send(shot);
        self.read(sent)
    }

    /// Frames from `orbit` until no held region's tile is pending: how many.
    fn settle(&self, orbit: Orbit, held: &[[i32; 2]]) -> u32 {
        for frame in 1.. {
            self.frame(Shot::plain(orbit));
            let mut rig = self.rig();
            if held.iter().all(|&cell| rig.pending(cell) == 0) {
                return frame;
            }
            assert!(frame < 16, "the tiles are carried within 16 frames");
        }
        unreachable!()
    }

    fn finish(self) {
        let rig = Arc::try_unwrap(self.rig).ok().expect("the rig's one holder");
        rig.into_inner().unwrap_or_else(PoisonError::into_inner).finish();
    }
}

/// The frame of `orbit` against the reference over `tiles` under `set`: the lit target
/// compared at every compared pixel. The reference, its bytes and the pixels compared.
fn compared(
    what: &str,
    gpu: &Gpu<'_>,
    tiles: &Tiles,
    orbit: Orbit,
    set: &Set,
) -> (Reference, Read, usize) {
    let view = orbit.view(EXTENT, PROJECTION);
    let reference = Reference::new(tiles, &view, EXTENT, PROJECTION);
    let want = reference.shaded(set);
    gpu.rig().set = set.clone();
    let read = gpu.frame(Shot::read(orbit));
    assert_eq!(read.view, view);
    let (worst, compared) = compare(what, &read.pixels, &want);
    eprintln!("{what}: the largest difference {worst} at {compared} compared pixels");
    (reference, read, compared)
}

/// How far the motion across a render cell may be from the host's, in NDC, beyond one in a half
/// float's last place: 2^-18. The host's moved point and the stage's two clip positions, a
/// cell apart, round independently, so near zero they differ by many half-float units; 2^-18,
/// about five times the largest such difference seen, is under two ten-thousandths of a pixel
/// (1.83e-4 on x and 1.22e-4 on y at 96 by 64).
const ACROSS_CELLS: f64 = 1.0 / 262_144.0;

/// A half float's bits as its value.
fn half(bits: u16) -> f64 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = (bits >> 10) & 0x1f;
    let mantissa = f64::from(bits & 0x3ff);
    // 2^24 and 2^25, so each product is exact.
    sign * match exponent {
        0 => mantissa / 16_777_216.0,
        _ => (1024.0 + mantissa) * f64::from(1_u32 << exponent) / 33_554_432.0,
    }
}

/// The frame of `orbit` after a frame of `before`'s view: its motion target against
/// `MotionView::motion` of each compared pixel's point from `before`'s camera, within one in
/// a half float's last place on each axis, or across a render cell within [`ACROSS_CELLS`].
/// It prints the largest difference in the last place, and the largest in NDC of those held
/// to [`ACROSS_CELLS`].
///
/// The reference's points are relative to the later camera's cell, and each is moved by the
/// cells' difference before the earlier camera's matrix takes it, so a motion across a render
/// cell is the host's too.
fn motion_compared(what: &str, gpu: &Gpu<'_>, tiles: &Tiles, before: &ViewData, orbit: Orbit) {
    let after = orbit.view(EXTENT, PROJECTION);
    let read = gpu.frame(Shot::read(orbit));
    assert_eq!(read.view, after, "{what}: the latched view");
    let reference = Reference::new(tiles, &after, EXTENT, PROJECTION);
    let by: [f32; 3] = core::array::from_fn(|axis| {
        let cells = after.camera.cell[axis] - before.camera.cell[axis];
        cells as f32 * RenderPosition::CELL_SIZE
    });
    let slack = if by == [0.0; 3] { 0.0 } else { ACROSS_CELLS };
    let mut worst = 0;
    let mut farthest: f64 = 0.0;
    let mut checked = 0;
    for (at, face, w, weights) in reference.terrain() {
        let point = reference.point(face, w, weights);
        let earlier = core::array::from_fn(|axis| point[axis] + by[axis]);
        let host = MotionView::motion(after.camera.clip(point), before.camera.clip(earlier));
        let want = reference.texel(face, w, host).motion;
        let got = read.motion[at];
        assert!(ordered(want[0]).abs() > 1, "{what}: the host's motion at {at} is not zero");
        for axis in 0..2 {
            let off = ordered(got[axis]).abs_diff(ordered(want[axis]));
            let apart = (half(got[axis]) - half(want[axis])).abs();
            assert!(
                off <= 1 || apart <= slack,
                "{what}: pixel {at}'s motion {got:?}, the host's {want:?}"
            );
            worst = worst.max(off);
            if off > 1 && apart > farthest {
                farthest = apart;
            }
        }
        checked += 1;
    }
    assert!(checked >= 1500, "{what}: {checked} motions compared");
    eprintln!(
        "{what}: the motion's largest difference {worst} in the last place, {farthest:e} in NDC, \
         at {checked} compared pixels"
    );
}

/// The compared terrain pixels of `region` at `level`.
fn count(reference: &Reference, level: u32, region: [i32; 2]) -> usize {
    reference.counts().get(&(level, region)).copied().unwrap_or(0)
}

// ---- The tests ----

/// `README.md`, "The reference", the frames from above at levels 0, 1 and 2 against the
/// reference, each with its counts and the neighbours' assertion; the motion of a second
/// frame at each level, and of a frame whose camera has crossed into the next render cell,
/// against `MotionView::motion`; the hole; and the frame from below,
/// byte for byte the frame of a renderer with no terrain.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_terrain_drawn_is_the_reference() {
    run("the_terrain_drawn_is_the_reference", |device, executor| {
        let surface = surface();
        let base = GBufferTexel::pack(&sample([0.0, 1.0, 0.0]), [0.0; 2], 1.0).base;
        assert_eq!(
            base[..3].iter().map(|&k| texel_centre(k)).collect::<Vec<_>>(),
            surface.base_colour
        );
        assert!(surface.roughness >= 0.25);
        let tiles = ground();
        let stages = stages();
        let gpu =
            Gpu::new(executor, Rig::new(device, Some(&desc(&stages, 16)), 0, EXTENT, PROJECTION));
        let bare = Gpu::new(executor, Rig::new(device, None, 1, EXTENT, PROJECTION));
        {
            let mut rig = gpu.rig();
            for cell in cells() {
                rig.arrive(&tiles, cell);
            }
        }
        let all: Vec<[i32; 2]> = cells().collect();
        let frames = gpu.settle(Orbit::above(0), &all);
        assert!(frames >= 2, "the first frame copies the empty table alone");
        let step = 2 * LIT_TOLERANCE + 1;
        let mut least = u8::MAX;
        let mut level_zero = None;
        for level in 0..3 {
            let orbit = Orbit::above(level);
            let view = orbit.view(EXTENT, PROJECTION);
            let centre =
                clipmap::centre(RenderPosition { cell: view.camera.cell, offset: view.eye });
            assert_eq!(centre, Some([0, 0]), "level {level}: the centre");
            let reference = Reference::new(&tiles, &view, EXTENT, PROJECTION);
            let set = Set::for_level(level, &reference);
            let what = format!("level {level}");
            let counts = reference.counts();
            eprintln!(
                "{what}: the light at {:?} of intensity {} and range {}, ambient {AMBIENT:?}, \
                 exposure {}",
                [48.5 * scale(level), 4.0 * scale(level), 0.5],
                scale(level) * scale(level),
                16.0 * scale(level),
                set.exposure,
            );
            eprintln!("{what}: compared terrain pixels by level and region {counts:?}");
            assert!(counts.keys().all(|(at, _)| *at == level), "{what}: ground of its level alone");
            let regions: Vec<[i32; 2]> = counts.keys().map(|(_, region)| *region).collect();
            assert_eq!(regions.len(), 2, "{what}: two regions");
            assert!(regions.iter().all(|region| region[1] == -1 || region[1] == 0));
            let total: usize = counts.values().sum();
            assert!(total >= 1500, "{what}: {total} compared terrain pixels");
            for (key, &n) in &counts {
                assert!(n >= 300, "{what}: {n} compared terrain pixels of {key:?}");
            }
            let (across, down) = reference.neighbours(&set);
            eprintln!(
                "{what}: the neighbours' greatest difference across {across}, down {down}, against {step}"
            );
            assert!(across > step && down > step, "{what}: a neighbour differs along each axis");
            least = least.min(across).min(down);
            let (reference, read, _) = compared(&what, &gpu, &tiles, orbit, &set);
            // The second frame, moved along z: its motion target against the host's motion
            // of each compared pixel's point from the first frame's camera.
            let moved = orbit.moved(0.1 * scale(level));
            let after = moved.view(EXTENT, PROJECTION);
            let centre =
                clipmap::centre(RenderPosition { cell: after.camera.cell, offset: after.eye });
            assert_eq!(centre, Some([0, 0]), "{what}: the moved view's centre");
            motion_compared(&what, &gpu, &tiles, &view, moved);
            if level == 0 {
                level_zero = Some((reference, read, set));
            }
        }
        eprintln!("the neighbours' least greatest difference {least}, against {step}");
        // A motion across a render cell: the pivot, and so the camera's cell, moved over the
        // boundary between cells 0 and 1 on z, where the earlier position the stage computes
        // is relative to the earlier camera's cell, not to this frame's.
        let start = Orbit { pivot: [48.5, 0.0, 31.95], ..Orbit::above(0) };
        let view = start.view(EXTENT, PROJECTION);
        let crossed = start.moved(0.1);
        let after = crossed.view(EXTENT, PROJECTION);
        assert_eq!([view.camera.cell[2], after.camera.cell[2]], [0, 1], "the move crosses a cell");
        assert_eq!(view.camera.cell[..2], after.camera.cell[..2]);
        gpu.frame(Shot::plain(start));
        motion_compared("across a cell", &gpu, &tiles, &view, crossed);
        // The hole: region (0, -1) released, every pixel of no face the clear, and region
        // (0, 0)'s pixels what they were.
        let (full, before, set) = level_zero.expect("level 0's frame");
        assert!(gpu.rig().terrain().release(region(SOUTH)));
        let mut held = tiles.clone();
        held.remove(&SOUTH);
        let (hole, read, _) = compared("the hole", &gpu, &held, Orbit::above(0), &set);
        let clear = hole.pixels.iter().filter(|pixel| matches!(pixel, Pixel::Clear)).count();
        eprintln!("the hole: {clear} clear pixels compared");
        assert!(clear >= 1000, "the hole: {clear} clear pixels compared");
        let mut kept = 0;
        for (at, face, ..) in full.terrain() {
            if full.faces[face].region == NORTH && matches!(hole.pixels[at], Pixel::Terrain { .. })
            {
                assert_eq!(
                    read.pixels[at], before.pixels[at],
                    "the hole: region (0, 0)'s pixel {at}"
                );
                kept += 1;
            }
        }
        assert!(kept >= 300, "the hole: {kept} pixels of region (0, 0)");
        // From below: every face wound away, and the frame the frame with no terrain.
        let below = Orbit::below();
        let view = below.view(EXTENT, PROJECTION);
        let reference = Reference::new(&tiles, &view, EXTENT, PROJECTION);
        assert!(reference.faces.is_empty(), "from below, every face is wound away");
        gpu.rig().set = set.clone();
        bare.rig().set = set;
        let with = gpu.frame(Shot::read(below));
        let without = bare.frame(Shot::read(below));
        assert!(with.pixels == without.pixels, "from below, the frame with no terrain");
        gpu.finish();
        bare.finish();
    });
}

/// A tile admitted before the provider's first frame is drawn from the second; one admitted
/// later from the frame that carries it; a released one from none.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn a_tile_is_drawn_from_the_frame_that_carries_it() {
    run("a_tile_is_drawn_from_the_frame_that_carries_it", |device, executor| {
        let tiles = ground();
        let stages = stages();
        let gpu =
            Gpu::new(executor, Rig::new(device, Some(&desc(&stages, 16)), 0, EXTENT, PROJECTION));
        let orbit = Orbit::above(0);
        let view = orbit.view(EXTENT, PROJECTION);
        let both = only(&tiles, &[NORTH, SOUTH]);
        let set = Set::for_level(0, &Reference::new(&both, &view, EXTENT, PROJECTION));
        gpu.rig().arrive(&tiles, NORTH);
        // The provider's first frame draws nothing.
        let (first, ..) = compared("the first frame", &gpu, &Tiles::new(), orbit, &set);
        assert!(first.terrain().next().is_none());
        assert!(gpu.rig().pending(NORTH) > 0, "the first frame carries no tile");
        // The second carries the tile, and draws it.
        let (second, ..) = compared("the second frame", &gpu, &only(&tiles, &[NORTH]), orbit, &set);
        assert_eq!(gpu.rig().pending(NORTH), 0, "the second frame carries the tile");
        assert!(count(&second, 0, NORTH) >= 300);
        // A tile admitted later: drawn from the frame that carries it.
        gpu.rig().arrive(&tiles, SOUTH);
        assert!(gpu.rig().pending(SOUTH) > 0);
        let (third, ..) = compared("the frame that carries it", &gpu, &both, orbit, &set);
        assert_eq!(gpu.rig().pending(SOUTH), 0, "the frame carries the tile");
        assert!(count(&third, 0, SOUTH) >= 300);
        // A released tile: drawn from no frame.
        assert!(gpu.rig().terrain().release(region(NORTH)));
        let (fourth, ..) =
            compared("the frame after the release", &gpu, &only(&tiles, &[SOUTH]), orbit, &set);
        assert_eq!(count(&fourth, 0, NORTH), 0);
        assert_eq!(gpu.rig().terrain().stats().carried, 2);
        gpu.finish();
    });
}

/// The held frame (`README.md`, "No frame in flight reads a write"): a frame whose copy reads
/// the one staging slot is held behind its target's import, a second tile admitted that
/// would reuse the slot, the frame ended and the next declared, and only then the hold
/// released. The held frame draws the heights staged for it, and the second tile waits for
/// the slot until the held frame's point.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn a_pending_frame_copies_its_staging_slot_as_staged() {
    run("a_pending_frame_copies_its_staging_slot_as_staged", |device, executor| {
        let tiles = ground();
        let stages = stages();
        let gpu =
            Gpu::new(executor, Rig::new(device, Some(&desc(&stages, 1)), 0, EXTENT, PROJECTION));
        let orbit = Orbit::above(0);
        let view = orbit.view(EXTENT, PROJECTION);
        let north = only(&tiles, &[NORTH]);
        let both = only(&tiles, &[NORTH, SOUTH]);
        let set = Set::for_level(0, &Reference::new(&both, &view, EXTENT, PROJECTION));
        gpu.rig().set = set.clone();
        // The provider's first frame, then the tile staged in the one slot.
        gpu.frame(Shot::plain(orbit));
        gpu.rig().arrive(&tiles, NORTH);
        let timeline = device.create_timeline(0).expect("a timeline");
        let gate = TimelinePoint { timeline, value: 1 };
        let south = only(&tiles, &[SOUTH]);
        let (held, waited) =
            gpu.send_with(Shot { held: Some(gate), ..Shot::read(orbit) }, move |rig| {
                rig.arrive(&south, SOUTH);
                rig.terrain().stats().waited
            });
        assert_eq!(waited, 1, "the second tile waits for the one slot");
        let next = gpu.send(Shot { back: 1, ..Shot::plain(orbit) });
        let value = device.timeline_value(held.point.timeline).expect("the value");
        assert!(value < held.point.value, "the gate holds the frame until the next is declared");
        device.signal_timeline(gate).expect("the gate's signal");
        let read = gpu.read(held);
        let reference = Reference::new(&north, &read.view, EXTENT, PROJECTION);
        let (worst, pixels) = compare("the held frame", &read.pixels, &reference.shaded(&set));
        eprintln!("the held frame: the largest difference {worst} at {pixels} compared pixels");
        assert!(count(&reference, 0, NORTH) >= 300);
        gpu.read(next);
        // Read after the device's answer, so that a slot freed early fails on what the held
        // frame drew: the frame declared while the slot was read carried nothing of the
        // second tile.
        assert!(gpu.rig().pending(SOUTH) > 0, "the next frame carries nothing of the second tile");
        device.destroy_timeline(timeline).expect("the timeline's destroy");
        // Once the held frame's point is reached, the second tile is staged and carried.
        let frames = gpu.settle(orbit, &[NORTH, SOUTH]);
        eprintln!("the second tile carried {frames} frames after the held frame's point");
        let (after, ..) = compared("after the held frame", &gpu, &both, orbit, &set);
        assert!(count(&after, 0, SOUTH) >= 300);
        gpu.finish();
    });
}

// ---- The draw's time (verification row 307) ----

/// The extent and projection of the timed frames: a wide view of the ground from level
/// zero's eye, which reaches every level.
const TIMED_EXTENT: Extent = Extent { width: 1920, height: 1080 };
const TIMED_PROJECTION: Projection = Projection { fov_y: 1.0, near: 0.5, far: 1024.0 };

/// The GPU time of one frame of `shot`, or `None` where the device gave no reading.
type Timer<'a> = dyn Fn(&Gpu<'_>, Shot) -> Option<Duration> + 'a;

/// Times `rounds` frames after `warm`, of a renderer with no terrain and then of one with the
/// sixteen regions' terrain resident, and prints each one's median, least and greatest.
fn timed(device: &Arc<dyn Device>, executor: &Executor, warm: u32, rounds: u32, time: &Timer<'_>) {
    let tiles = ground();
    let stages = stages();
    let desc = desc(&stages, 16);
    let orbit = Orbit::above(0);
    for terrain in [false, true] {
        let rig = Rig::new(device, terrain.then_some(&desc), 0, TIMED_EXTENT, TIMED_PROJECTION);
        let gpu = Gpu::new(executor, rig);
        gpu.rig().set = Set { lights: vec![light(0)], exposure: 1.0 };
        if terrain {
            let all: Vec<[i32; 2]> = cells().collect();
            for &cell in &all {
                gpu.rig().arrive(&tiles, cell);
            }
            gpu.settle(orbit, &all);
        }
        for _ in 0..warm {
            time(&gpu, Shot::plain(orbit));
        }
        let mut times: Vec<f64> = (0..rounds)
            .filter_map(|_| time(&gpu, Shot::plain(orbit)))
            .map(|time| time.as_secs_f64() * 1e3)
            .collect();
        times.sort_by(f64::total_cmp);
        let what = if terrain { "with the terrain" } else { "without it" };
        match (times.first(), times.last()) {
            (Some(least), Some(greatest)) => eprintln!(
                "the frame {what}: median {:.4} ms, least {least:.4}, greatest {greatest:.4}, \
                 {} readings",
                times[times.len() / 2],
                times.len(),
            ),
            _ => eprintln!("the frame {what}: no reading"),
        }
        gpu.finish();
    }
}

/// The two timestamps once both are written: `crates/app-client/tests/gpu.rs`, `written`.
fn written(stamps: &Timestamps) -> Vec<Option<u64>> {
    let started = std::time::Instant::now();
    loop {
        let read = stamps.read().expect("the timestamps' read");
        if stamps.valid_bits() == 0 || read.iter().all(Option::is_some) {
            return read;
        }
        assert!(started.elapsed() < PATIENCE, "the timestamps of a completed submit: {read:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The draw's time in the frame: the frame's GPU time with the terrain against the same
/// frame without it, at 1920 by 1080 from level zero's eye with a vertical field of view of
/// one radian. On native Metal by `MetalDevice::gpu_time` of the frame's points; under
/// Vulkan by timestamps submitted on the graphics queue before the frame and after it, never
/// inside a pass. A measurement: it prints and asserts nothing of the times. Run by name
/// with `LACTOSE_GPU_TERRAIN_TIME` set and no validation for the figure; under `cargo xtask
/// gpu` it runs short, and its figure is discarded.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_draw_s_time_in_the_frame() {
    const TEST: &str = "the_draw_s_time_in_the_frame";
    let measured = std::env::var("LACTOSE_GPU_TERRAIN_TIME").is_ok();
    let (warm, rounds) = if measured { (10, 60) } else { (1, 3) };
    let mut validators: Vec<&str> = [
        "MTL_DEBUG_LAYER",
        "MTL_SHADER_VALIDATION",
        "VK_INSTANCE_LAYERS",
        "VK_LOADER_LAYERS_ENABLE",
    ]
    .into_iter()
    .filter(|name| std::env::var(name).is_ok_and(|value| !value.is_empty() && value != "0"))
    .collect();
    // `cargo xtask gpu` loads the Khronos layer as the one manifest of an implicit path.
    let implicit = std::env::var_os("VK_IMPLICIT_LAYER_PATH")
        .is_some_and(|dir| std::fs::read_dir(dir).is_ok_and(|mut files| files.next().is_some()));
    if implicit {
        validators.push("VK_IMPLICIT_LAYER_PATH");
    }
    let backend = if on_metal() { "native Metal" } else { "Vulkan" };
    eprintln!("{TEST}: {backend}, {rounds} frames after {warm}, the validators set {validators:?}");
    let sink = Arc::new(Kept::default());
    let executor = executor();
    if on_metal() {
        #[cfg(not(target_os = "macos"))]
        panic!("native Metal is asked for off macOS");
        #[cfg(target_os = "macos")]
        {
            let metal = Arc::new(MetalDevice::new(request(&sink)).expect("a Metal device"));
            let device: Arc<dyn Device> = Arc::clone(&metal) as _;
            let time = |gpu: &Gpu<'_>, shot: Shot| {
                gpu.frame(shot);
                let points = gpu.rig().graph.last_frame_points().to_vec();
                metal.gpu_time(&points).expect("a reading")
            };
            timed(&device, &executor, warm, rounds, &time);
            drop(device);
            assert_eq!(Arc::strong_count(&metal), 1, "the test holds the device's last reference");
        }
    } else {
        let vulkan = Arc::new(VulkanDevice::new(request(&sink)).expect("a Vulkan device"));
        let stamps = vulkan.create_timestamps(QueueRole::Graphics, 2).expect("the timestamps");
        eprintln!("{TEST}: the graphics queue's timestamps keep {} bits", stamps.valid_bits());
        let device: Arc<dyn Device> = Arc::clone(&vulkan) as _;
        let time = |gpu: &Gpu<'_>, shot: Shot| {
            let timeline = device.create_timeline(0).expect("a timeline");
            let [start, end] = [1, 2].map(|value| TimelinePoint { timeline, value });
            let stamp = |index: u32| {
                let mut encoder =
                    device.create_encoder(QueueRole::Graphics, "terrain time").expect("an encoder");
                stamps.write(&mut *encoder, index).expect("the timestamp");
                [encoder]
            };
            let mut first = stamp(0);
            let (sent, first) = gpu.send_with(shot, move |rig| {
                let submit = Submit { encoders: &mut first, waits: &[], signals: &[start] };
                rig.device().submit(QueueRole::Graphics, submit).expect("the first timestamp");
                first
            });
            let mut last = stamp(1);
            let submit = Submit { encoders: &mut last, waits: &[], signals: &[end] };
            device.submit(QueueRole::Graphics, submit).expect("the second timestamp");
            gpu.read(sent);
            assert!(device.wait_timeline(end, PATIENCE).expect("a wait"), "the second timestamp");
            let read = written(&stamps);
            // An encoder's drop waits for its submit, which is reached.
            drop((first, last));
            device.destroy_timeline(timeline).expect("the timeline's destroy");
            match (read[0], read[1]) {
                (Some(start), Some(end)) => Some(stamps.elapsed(start, end)),
                _ => None,
            }
        };
        timed(&device, &executor, warm, rounds, &time);
        drop(stamps);
        drop(device);
        assert_eq!(Arc::strong_count(&vulkan), 1, "the test holds the device's last reference");
    }
    executor.shutdown();
    let texts = lock(&sink.0);
    assert!(texts.is_empty(), "the layer or the driver spoke: {texts:?}");
    eprintln!("{TEST}: passed");
}
