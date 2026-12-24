//! The render side (`crates/app/README.md`, "What `lactose-app-client` wires", step 4): the
//! render graph, the renderer and the presentation schedule, with the two offscreen targets
//! the present thread samples. `tests/shown.rs`, section 1, of `lactose-app` is its sketch.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use lactose_app::TargetIndex;
use lactose_app::{
    Draw, FrameCounts, FrameTime, KindCounts, Region, RegionScene, RenderSide, Submitted, TARGETS,
};
use lactose_asset_api::{AssetId, UntypedHandle};
use lactose_core::{Error, ErrorKind, Result, StableKey};
use lactose_ecs::{PresentEmission, PresentEventKey, RegionId, WorldKind};
use lactose_input_host::LatestSample;
use lactose_math::render::RenderPosition;
use lactose_math::{Scalar, Vec3};
use lactose_present_api::{CameraRig, InstanceSink, Light, PresentFrame, RenderTransform};
use lactose_presentation::{
    BoomCollision, BoomView, CameraPose, EventSink, Orbit, PresentView, Presentation, interpolate,
};
use lactose_render_graph::{
    BufferImport, CopyPassDecl, FrameDecl, GraphDesc, ImageImport, RecordedFrame, RenderGraph,
};
use lactose_renderer::{
    BoneTransform, CameraData, CameraLatch, CullCounts, FrameStats, FrameView, InstancePlace,
    InstanceTurn, LightSet, LightStats, Opened, PlacedLight, Pool, Projection, RegionArrival,
    RegionStatus, Renderer, RendererDesc, SceneDesc, SceneInstance, SceneStats, Shaders, SlotRun,
    Vertex, ViewData,
};
use lactose_rhi_api::{
    BufferCopy, BufferDesc, BufferHandle, BufferImageCopy, BufferState, BufferUsage, Device,
    Extent, Format, ImageDesc, ImageHandle, ImageMemory, ImageState, ImageUsage, MemoryClass,
    QueuePath, QueueRole, Rect, Rule, Sharing, StateOn, TimelinePoint,
};
use lactose_task::JobContext;
use lactose_terrain::{Terrain, TerrainDesc};

use crate::characters::{CharacterStats, Characters, Handed};
use crate::extracted::Extracted;
use crate::present::HEAP;
use crate::scene::ClientScene;
use crate::shaders::CookedShaders;
use crate::stamps::{self, Stamp};

/// The offscreen targets' format: the renderer's pipelines are made for it.
pub const TARGET_FORMAT: Format = Format::Rgba8Unorm;

/// The instance slots the renderer keeps with no scene: the sketch's seven rows and room to
/// spare.
pub const INSTANCES: u32 = 64;

/// The camera's projection.
pub const PROJECTION: Projection = Projection { fov_y: 1.0, near: 0.1, far: 1000.0 };

/// The camera's distance from its pivot, in metres, while the presentation schedule names
/// none: a world with no camera rig has its pivot at the origin and its distance this.
pub const BOOM: f32 = 14.0;

/// The radius of the sphere the boom is cast with, in metres: past the farthest point of the
/// near rectangle from the eye, so that where the sphere is clear of a wall the near plane is.
/// A corner is `near * sqrt(1 + tan(fov_y / 2)^2 * (1 + aspect^2))` away, 0.150 m at 16:9 and
/// 0.225 m at 32:9: the radius holds to an aspect of about 4.
pub const BOOM_RADIUS: Scalar = Scalar::from_f64(0.25);

/// Each pixel of a readback, `TARGET_FORMAT`'s four bytes.
pub const PIXEL_BYTES: u32 = 4;

const GRAPHICS: QueueRole = QueueRole::Graphics;

/// The bound of the render side's wait for each of its last points when it is dropped.
const SETTLE: std::time::Duration = std::time::Duration::from_secs(1);

fn on<S>(state: S, queue: QueueRole) -> StateOn<S> {
    StateOn { state, queue }
}

fn reached(device: &dyn Device, point: Option<TimelinePoint>) -> Result<bool> {
    match point {
        None => Ok(true),
        Some(point) => Ok(device.timeline_value(point.timeline)? >= point.value),
    }
}

/// One offscreen target.
#[derive(Clone, Copy)]
struct Target {
    image: ImageHandle,
    extent: Extent,
    /// The point of the frame that last drew it.
    drawn: Option<TimelinePoint>,
}

/// An image a change of extent left behind, kept until nothing pending names it.
struct Retired {
    image: ImageHandle,
    drawn: Option<TimelinePoint>,
    read: Option<TimelinePoint>,
}

/// The fixed-frame mode's copies of a frame: its target's pixels and the renderer's place,
/// turn and base streams, each frame at the readback's extent into the buffers of the target
/// it drew.
struct Readback {
    extent: Extent,
    pixels: [BufferHandle; TARGETS],
    /// A buffer for each stream, in the order of [`Readback::STRIDES`]: a copy pass writes
    /// each destination by one call.
    records: [[BufferHandle; 3]; TARGETS],
    /// On a render side with rigs, a buffer for the skinning pre-pass's whole output.
    skinned: Option<[BufferHandle; TARGETS]>,
    /// The vertices of that output.
    skinned_vertices: u32,
    /// On a render side with a scene, a buffer for the cull's counters.
    counters: Option<[BufferHandle; TARGETS]>,
    /// What each target's buffers were last copied from, `None` where the last frame that
    /// drew the target was at another extent and copied nothing.
    drawn: [Option<Copied>; TARGETS],
    /// The placements extract handed the renderer.
    extracted: Extracted,
    /// The asset set of each region the renderer holds, as its admission gave it.
    held: BTreeMap<RegionId, Vec<UntypedHandle>>,
}

/// The static run of each region with a block, in ascending region order.
type Runs = Vec<(RegionId, SlotRun)>;

/// What a frame copied into its target's buffers was drawn with.
#[derive(Clone)]
struct Copied {
    view: ViewData,
    fraction: f32,
    /// What the renderer did with the frame's lights, with a scene.
    lights: Option<LightStats>,
    lines: Lines,
}

/// The lines a frame copies: the dynamic slots', then the static runs', run after run; and
/// what the frame was given to draw them by.
#[derive(Clone)]
struct Lines {
    /// The records the scatter should have written, or why they are not known.
    expected: core::result::Result<Vec<SceneInstance>, String>,
    runs: Runs,
    /// The lights the frame was lit by.
    placed: Vec<PlacedLight>,
    /// The palettes the frame was handed and what the renderer did with them, on a render
    /// side with rigs.
    crowd: Option<(Vec<CharacterPose>, SkinCounts)>,
}

/// The frame recorded and not yet submitted.
struct Recorded {
    frame: RecordedFrame,
    target: TargetIndex,
    extent: Extent,
}

/// What a fixed frame drew with and what it drew: decision 5.1's dump and the image read.
///
/// It is the host's alone: [`ClientRender::last_frame`] copies every byte out of the device's
/// memory, and the assets it names are the store's, each held by its handle. So it is compared
/// after the device, the render side and the window are gone.
#[derive(Clone, Debug)]
pub struct LastFrame {
    /// The target's extent.
    pub extent: Extent,
    /// The target's pixels, row by row from the top left.
    pub pixels: Vec<[u8; 4]>,
    /// The renderer's lines the frame drew from, slot by slot below the slot table's
    /// extent, as the device's scatter wrote them. The lines above it are undefined and not
    /// read, as are a line's scale, mesh and skin, which a renderer without a scene never
    /// writes, and the base of an instance that has had none taken.
    pub records: Vec<SceneInstance>,
    /// The records the placements extract handed the renderer give, slot by slot over the
    /// same slots: what the scatter should have written, and what the reference is
    /// rasterised from (decision 5.1).
    pub expected: Vec<SceneInstance>,
    /// The camera the frame latched.
    pub camera: CameraData,
    /// The interpolation fraction.
    pub fraction: f32,
    /// What the frame drew of the GPU scene, on a render side made with one.
    pub streamed: Option<StreamedFrame>,
}

/// What a fixed frame over the GPU scene drew beside the dynamic instances: the host's alone,
/// as the [`LastFrame`] that holds it is.
#[derive(Clone, Debug)]
pub struct StreamedFrame {
    /// The view the frame latched: its camera is [`LastFrame::camera`].
    pub view: ViewData,
    /// What the frame's cull counted: copied by the frame whose pixels [`LastFrame::pixels`]
    /// are, from the counters its own draws were made from.
    pub cull: CullCounts,
    /// The frames of the run whose cull had no room for all it drew, this one among them:
    /// `SceneStats::overflow_frames` and what [`cull`](Self::cull) says of this one, whose own
    /// report no later frame has read.
    pub overflow_frames: u64,
    /// What the renderer did with the frame's lights.
    pub lights: Option<LightStats>,
    /// The lights it was handed, in their keys' order.
    pub placed: Vec<PlacedLight>,
    /// The characters it was handed, on a render side made with rigs.
    pub crowd: Option<CrowdFrame>,
    /// The regions the renderer held, in ascending order, each wholly on the device.
    pub regions: Vec<RegionLines>,
}

/// The characters of a [`StreamedFrame`]: what criterion 5(b) holds the skinning pre-pass to.
#[derive(Clone, Debug)]
pub struct CrowdFrame {
    /// Each palette the pose handed over for the frame, in its row's key order.
    pub poses: Vec<CharacterPose>,
    /// The skinning pre-pass's output as the frame left it. A character's vertices start at its
    /// line's `InstancePlace::skin`, and those no character holds are undefined.
    pub vertices: Vec<Vertex>,
    /// What the renderer did with the palettes.
    pub counts: SkinCounts,
}

/// One character of a [`CrowdFrame`].
#[derive(Clone, Debug)]
pub struct CharacterPose {
    /// Its row's key.
    pub key: StableKey,
    /// The slot of its instance, or `None` where the renderer held none.
    pub slot: Option<u32>,
    /// Its mesh.
    pub mesh: AssetId,
    /// Its palette, as the pose handed it over.
    pub bones: Vec<BoneTransform>,
}

/// What one frame did with its palettes, of `SceneStats`' counts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SkinCounts {
    /// The palettes the frame skins (`SceneStats::palettes`).
    pub palettes: u64,
    /// Those it was handed and does not (`SceneStats::palettes_dropped`).
    pub dropped: u64,
    /// The instances of a mesh with bones that no palette was ever skinned for
    /// (`SceneStats::unskinned`).
    pub unskinned: u32,
}

impl SkinCounts {
    /// What the renderer did between `before` and `after`.
    fn between(before: &SceneStats, after: &SceneStats) -> Self {
        Self {
            palettes: after.palettes - before.palettes,
            dropped: after.palettes_dropped - before.palettes_dropped,
            unskinned: after.unskinned,
        }
    }
}

/// One region of a [`StreamedFrame`].
#[derive(Clone, Debug)]
pub struct RegionLines {
    /// The region.
    pub region: RegionId,
    /// The slot of the block's first instance.
    pub first: u32,
    /// The device's line of each instance of the region's block, in the block's order. A
    /// static line has no base: `base` here is a placement of zeros.
    pub records: Vec<SceneInstance>,
    /// The region's asset set, as its admission gave it.
    pub assets: Vec<UntypedHandle>,
}

/// What the presentation schedule's events reach: nothing at milestone 2, which has no audio
/// and no effects.
struct NoEvents;

impl EventSink for NoEvents {
    fn emitted(&mut self, _: &PresentEmission) {}

    fn cancelled(&mut self, _: PresentEventKey) {}
}

/// The render side `lactose-app-client` hands `build_shown`.
pub struct ClientRender {
    graph: RenderGraph,
    renderer: Renderer,
    /// The frame recorded and not yet submitted.
    recorded: Option<Recorded>,
    /// What the binary publishes: `present` reads it for the schedule's boom, and `submit`
    /// for the boom's recheck and the latch.
    input: Arc<LatestSample>,
    /// The sample `submit` rechecked the boom for, which the latch reads. This render side
    /// alone publishes to it, so the camera is latched with the sample the boom was cast for.
    checked: LatestSample,
    schedule: Presentation,
    /// The collision of the regions the renderer holds, at the tables it holds them at.
    collision: BoomCollision,
    /// The camera the schedule last answered, its boom the schedule's; `None` before one.
    pose: Option<CameraPose>,
    fraction: f32,
    /// With a scene, the lights of the frame `present` last scheduled, ascending by key, which
    /// its draw hands the renderer; and what the renderer did with the last set handed over.
    lights: Option<Vec<PlacedLight>>,
    lit: Option<LightStats>,
    /// With a scene that has rigs, the characters of the frame `present` last scheduled, whose
    /// palettes its draw hands the renderer.
    characters: Option<Characters>,
    /// The target the last submitted frame drew.
    last: Option<TargetIndex>,
    /// With a readback, the lines the frame recorded and not yet submitted copies.
    copying: Option<Lines>,
    /// Where a run takes stamps, the latch of the frame `submit` is submitting.
    latched: Option<Instant>,
    /// Last, so that the graph that submitted the renderer's frames and then the renderer
    /// are dropped before the images and buffers are destroyed (renderer, "Errors and
    /// drops").
    images: Images,
}

/// The images and buffers the render side made, destroyed when it is dropped: off the
/// frame-critical workers, after the present thread has stopped, when nothing pending names
/// them.
struct Images {
    device: Arc<dyn Device>,
    targets: [Option<Target>; TARGETS],
    retired: Vec<Retired>,
    readback: Option<Readback>,
}

impl Drop for Images {
    fn drop(&mut self) {
        // "Shutdown", step 4: the last points, each within a bound. Past it, or on a lost
        // device, the device refuses a destroy as pending and the object is freed with the
        // device.
        let drawn = self.targets.iter().flatten().map(|target| target.drawn);
        for point in drawn.chain(self.retired.iter().map(|retired| retired.drawn)).flatten() {
            let _ = self.device.wait_timeline(point, SETTLE);
        }
        for image in self.targets.iter().flatten().map(|target| target.image) {
            let _ = self.device.destroy_image(image);
        }
        for retired in &self.retired {
            let _ = self.device.destroy_image(retired.image);
        }
        if let Some(readback) = &self.readback {
            let scene = readback.skinned.iter().chain(&readback.counters).flatten();
            let streams = readback.records.as_flattened().iter().chain(scene);
            for buffer in readback.pixels.iter().chain(streams) {
                let _ = self.device.destroy_buffer(*buffer);
            }
        }
    }
}

impl ClientRender {
    /// The render side over `device`, with `shaders`' renderer stages, latching `input`.
    /// With `readback`, each frame at that extent also copies its target and the instance
    /// records into buffers the fixed-frame mode reads after the run ([`Self::last_frame`]).
    ///
    /// # Errors
    ///
    /// The device's, the renderer's and the graph's.
    pub fn new(
        device: &Arc<dyn Device>,
        shaders: &CookedShaders,
        input: Arc<LatestSample>,
        readback: Option<Extent>,
    ) -> Result<Self> {
        Self::make(device, shaders, None, input, readback)
    }

    /// [`Self::new`], its renderer made with the GPU scene `scene`, the G-buffer and the
    /// lighting (`Renderer::with_g_buffer`) and the terrain registered on it, so that the
    /// render side admits and releases regions as the streaming driver's scene and lights
    /// each frame with the snapshot's lights. With `scene.rigs` each frame's characters are
    /// posed and skinned too. A `readback` also copies the cull's counters, and with rigs the
    /// skinning pre-pass's output. The stages are `shaders.scene`'s.
    ///
    /// # Errors
    ///
    /// [`Self::new`]'s, `Renderer::with_g_buffer`'s and `Terrain::new`'s.
    /// `ErrorKind::InvalidData`, before anything is made, for a `scene.capacities.heap.caller`
    /// below the present side's slots ([`HEAP`](crate::HEAP)) and for `shaders` read without
    /// a scene's stages.
    pub fn with_scene(
        device: &Arc<dyn Device>,
        shaders: &CookedShaders,
        scene: &ClientScene<'_>,
        input: Arc<LatestSample>,
        readback: Option<Extent>,
    ) -> Result<Self> {
        Self::make(device, shaders, Some(scene), input, readback)
    }

    fn make(
        device: &Arc<dyn Device>,
        shaders: &CookedShaders,
        scene: Option<&ClientScene<'_>>,
        input: Arc<LatestSample>,
        readback: Option<Extent>,
    ) -> Result<Self> {
        let instances = scene.map_or(INSTANCES, |scene| scene.instances);
        let desc = RendererDesc {
            instances,
            rows: instances,
            regions: 2,
            shaders: Some(Shaders {
                scatter: &shaders.scatter,
                vertex: &shaders.vertex,
                fragment: &shaders.fragment,
                target: TARGET_FORMAT,
            }),
        };
        let renderer = match scene {
            Some(scene) => scened(device, &desc, shaders, scene)?,
            None => Renderer::new(Arc::clone(device), &desc)?,
        };
        let graph = RenderGraph::new(Arc::clone(device), &GraphDesc { jobs: 2, plans: 2 })?;
        let rigs = scene.and_then(|scene| scene.rigs);
        let characters = rigs.map(|rigs| Characters::new(rigs.clone(), readback.is_some()));
        let readback = match readback {
            Some(extent) => {
                let statics = scene.map_or(0, |scene| scene.capacities.static_instances);
                let skinned = scene.filter(|_| rigs.is_some());
                let skinned = skinned.map(|scene| scene.capacities.skinned_vertices);
                let culled = scene.is_some();
                Some(Readback::new(&**device, extent, instances, statics, skinned, culled)?)
            }
            None => None,
        };
        Ok(Self {
            graph,
            renderer,
            recorded: None,
            input,
            checked: LatestSample::new(),
            schedule: Presentation::new(),
            collision: BoomCollision::new(),
            pose: None,
            fraction: 0.0,
            lights: scene.map(|_| Vec::new()),
            lit: None,
            characters,
            last: None,
            copying: None,
            latched: None,
            images: Images {
                device: Arc::clone(device),
                targets: [None; TARGETS],
                retired: Vec::new(),
                readback,
            },
        })
    }

    /// The device the render side draws on.
    #[must_use]
    pub fn device(&self) -> &Arc<dyn Device> {
        self.graph.device()
    }

    /// The renderer, for a read of what it holds: its regions, its counters and pools, and
    /// the terrain registered on it (`Renderer::feature`).
    #[must_use]
    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    /// What the renderer did with the lights of the last frame drawn: `None` before one and
    /// without a scene.
    #[must_use]
    pub fn light_stats(&self) -> Option<LightStats> {
        self.lit
    }

    /// What was done with the characters of the frames so far: `None` for a render side made
    /// without rigs.
    #[must_use]
    pub fn character_stats(&self) -> Option<CharacterStats> {
        self.characters.as_ref().map(Characters::stats)
    }

    /// What the last submitted frame drew with and what it drew, once its point is reached:
    /// `None` without a readback, before any frame was submitted, or where the last frame's
    /// extent was not the readback's. Called after `Shown::stop`, off the workers.
    ///
    /// # Errors
    ///
    /// The device's; `Cancelled` where the frame's point is not reached within a second; and
    /// `InvalidData` where the placements extract handed the renderer are not known at the
    /// last frame, naming why, where a region came or went after it, and where one held has
    /// bytes no frame has carried.
    pub fn last_frame(&self) -> Result<Option<LastFrame>> {
        let (Some(readback), Some(target)) = (&self.images.readback, self.last) else {
            return Ok(None);
        };
        let at = target.index();
        let (Some(drawn), Some(copied)) =
            (self.images.targets[at].and_then(|target| target.drawn), &readback.drawn[at])
        else {
            return Ok(None);
        };
        let expected = copied.lines.expected.clone().map_err(|why| {
            Error::new(ErrorKind::InvalidData, format!("the extracted placements: {why}"))
        })?;
        let device = self.device();
        if !device.wait_timeline(drawn, std::time::Duration::from_secs(1))? {
            return Err(Error::new(ErrorKind::Cancelled, "the last frame's point was not reached"));
        }
        let mut pixels = Vec::new();
        read(&**device, readback.pixels[at], readback.pixel_bytes(), |bytes| {
            pixels.extend(bytes.as_chunks::<4>().0.iter().copied());
        })?;
        let statics: usize = copied.lines.runs.iter().map(|(_, run)| run.count as usize).sum();
        let lines = expected.len() + statics;
        let mut streams: [Vec<u8>; 3] = Default::default();
        for (((buffer, stride), lines), bytes) in readback.records[at]
            .into_iter()
            .zip(Readback::STRIDES)
            .zip([lines, lines, expected.len()])
            .zip(&mut streams)
        {
            let size = lines as u64 * u64::from(stride);
            if size > 0 {
                read(&**device, buffer, size, |lent| bytes.extend_from_slice(lent))?;
            }
        }
        // A static line has no base on the device.
        streams[2].resize(lines * SceneInstance::BASE_BYTES as usize, 0);
        let mut records = Readback::lines(&streams);
        let statics = records.split_off(expected.len());
        let streamed = match &readback.counters {
            Some(counters) => {
                let mut cull = None;
                read(&**device, counters[at], u64::from(CullCounts::BYTES), |bytes| {
                    cull = bytes.first_chunk().map(CullCounts::from_bytes);
                })?;
                let cull = cull.expect("a read lends the bytes it was asked for");
                Some(self.streamed(readback, at, copied, cull, statics)?)
            }
            None => None,
        };
        let (extent, camera, fraction) = (readback.extent, copied.view.camera, copied.fraction);
        Ok(Some(LastFrame { extent, pixels, records, expected, camera, fraction, streamed }))
    }

    /// What the frame `copied` of target `at` drew of the GPU scene, `cull` its counters and
    /// `lines` its static lines, run after run. The regions the renderer holds now are the ones
    /// the frame drew, whole, or the call is refused: a frame that drew a part of a region has
    /// nothing to be held to.
    fn streamed(
        &self,
        readback: &Readback,
        at: usize,
        copied: &Copied,
        cull: CullCounts,
        lines: Vec<SceneInstance>,
    ) -> Result<StreamedFrame> {
        let invalid = |what: String| Error::new(ErrorKind::InvalidData, what);
        if static_runs(&self.renderer) != copied.lines.runs {
            return Err(invalid("a region came or went after the last frame".to_owned()));
        }
        let terrain = self.renderer.feature::<Terrain>();
        let mut lines = lines.into_iter();
        let mut regions = Vec::new();
        for (region, status) in self.renderer.regions() {
            let tile = terrain.and_then(|terrain| terrain.region(region));
            let pending = status.pending + tile.map_or(0, |tile| tile.pending);
            if pending > 0 {
                let region = region.0;
                return Err(invalid(format!("region {region} has {pending} bytes to come")));
            }
            let assets = readback.held.get(&region).cloned().unwrap_or_default();
            let (first, count) =
                status.block.map_or((0, 0), |run| (run.first.index(), run.count as usize));
            let records = lines.by_ref().take(count).collect();
            regions.push(RegionLines { region, first, records, assets });
        }
        let crowd = match (&readback.skinned, &copied.lines.crowd) {
            (Some(skinned), Some((poses, counts))) => {
                let mut vertices = Vec::with_capacity(readback.skinned_vertices as usize);
                read(&**self.device(), skinned[at], readback.skinned_bytes(), |bytes| {
                    vertices.extend(bytes.as_chunks::<32>().0.iter().map(Vertex::from_bytes));
                })?;
                Some(CrowdFrame { poses: poses.clone(), vertices, counts: *counts })
            }
            _ => None,
        };
        let Copied { view, lights, .. } = *copied;
        let placed = copied.lines.placed.clone();
        let memory = self.renderer.memory();
        let mut ranges = cull.reserved.iter().zip(&memory.compacted);
        let over = u64::from(cull.entries) > memory.pool(Pool::Entries).capacity
            || ranges.any(|(&asked, range)| u64::from(asked) > range.capacity);
        let overflow_frames = self.renderer.scene_stats().overflow_frames + u64::from(over);
        Ok(StreamedFrame { view, cull, overflow_frames, lights, placed, crowd, regions })
    }

    /// The image of `draw.target` at `draw.extent`, and whether it is new. A retired image is
    /// destroyed once the frame that last drew it and the present thread's last read of it
    /// have both completed, which `timeline_value` says without a wait; the device refuses
    /// the destroy while a heap slot holds the image, and the present side's slot lets go at
    /// the first call that names another image for the index, or at `close`.
    ///
    /// A retired image whose points cannot be read or whose destroy fails with an error other
    /// than a refusal as pending stays retired, and the first such error is returned once
    /// every retired image was tried. The old image of `draw.target` is retired before the
    /// new one is made, so a failed make leaves the slot empty, and the next frame that
    /// draws the target makes it as new.
    fn target(&mut self, draw: Draw) -> Result<(ImageHandle, bool)> {
        let device = Arc::clone(self.graph.device());
        let mut kept = Vec::new();
        let mut failed = None;
        for retired in self.images.retired.drain(..) {
            let done = reached(&*device, retired.drawn)
                .and_then(|drawn| Ok(drawn && reached(&*device, retired.read)?))
                .and_then(|done| {
                    if done {
                        device.destroy_image(retired.image).map(|()| true)
                    } else {
                        Ok(false)
                    }
                });
            match done {
                Ok(true) => {}
                Ok(false) => kept.push(retired),
                Err(error) => {
                    if Rule::of(&error) != Some(Rule::Pending) {
                        failed.get_or_insert(error);
                    }
                    kept.push(retired);
                }
            }
        }
        self.images.retired = kept;
        if let Some(error) = failed {
            return Err(error);
        }
        let slot = &mut self.images.targets[draw.target.index()];
        if let Some(target) = *slot
            && target.extent == draw.extent
        {
            return Ok((target.image, false));
        }
        if let Some(old) = slot.take() {
            // `draw.ready` is the present thread's last read of the old image.
            self.images.retired.push(Retired {
                image: old.image,
                drawn: old.drawn,
                read: draw.ready,
            });
        }
        let image = device.create_image(&ImageDesc {
            label: "target",
            format: TARGET_FORMAT,
            extent: draw.extent,
            mips: 1,
            layers: 1,
            usage: ImageUsage::COLOUR.union(ImageUsage::SAMPLED).union(ImageUsage::COPY_SOURCE),
            memory: ImageMemory::Own,
            sharing: Sharing::Exclusive,
        })?;
        *slot = Some(Target { image, extent: draw.extent, drawn: None });
        Ok((image, true))
    }

    /// Ends the prepared frame as torn. The placements extract handed the renderer are
    /// not known from then on: the renderer forgets them, and extract writes them again.
    fn torn(&mut self) {
        self.renderer.torn();
        if let Some(terrain) = self.renderer.feature_mut::<Terrain>() {
            terrain.torn();
        }
        self.copying = None;
        if let Some(readback) = &mut self.images.readback {
            readback.extracted.break_for("a torn frame");
        }
    }

    /// Declares, compiles and records the frame against a shared borrow of the renderer,
    /// which ends when the recorded frame is returned.
    fn recorded_frame(
        renderer: &Renderer,
        graph: &mut RenderGraph,
        ctx: &mut JobContext<'_>,
        target: &ImageImport<'_>,
        view: (Extent, f32),
        readback: Option<(&Readback, usize, &Runs)>,
    ) -> Result<RecordedFrame> {
        let (extent, fraction) = view;
        let mut decl = FrameDecl::new(1);
        let image = decl.import_image(target);
        let declared =
            renderer.declare(&mut decl, &FrameView { target: image, extent, fraction })?;
        if let Some((readback, at, runs)) = readback.filter(|read| read.0.extent == extent) {
            // After the triangles and before the hand-off: the image read is the one the
            // graph rendered, never one taken back from the present role (rhi-api,
            // "States"). Each buffer's last use completed before this frame began, since
            // the fixed-frame mode waits for every frame's point.
            let host = |buffer, label| BufferImport {
                label,
                buffer,
                sharing: Sharing::Exclusive,
                initial: on(BufferState::Undefined, GRAPHICS),
                last: on(BufferState::HostRead, GRAPHICS),
                ready: None,
            };
            let pixels = decl.import_buffer(&host(readback.pixels[at], "pixels"));
            let records =
                readback.records[at].map(|buffer| decl.import_buffer(&host(buffer, "records")));
            // The lines below the slot table's extent, every one written by a scatter, of the
            // place, turn and base streams, each into a buffer of its own; those above it are
            // undefined. After them each static run's, of the two streams a static instance
            // has lines in. A stream with no line to copy is not declared.
            let dynamic = (0, renderer.slots().extent());
            let statics = || runs.iter().map(|(_, run)| (run.first.index(), run.count));
            let mut copies: Vec<_> =
                [(declared.places, true), (declared.turns, true), (declared.bases, false)]
                    .into_iter()
                    .zip(records)
                    .zip(Readback::STRIDES)
                    .filter_map(|(((from, has_statics), to), stride)| {
                        let mut destination_offset = 0;
                        let copies: Vec<_> = core::iter::once(dynamic)
                            .chain(statics().filter(|_| has_statics))
                            .filter(|&(_, count)| count > 0)
                            .map(|(first, count)| {
                                let source_offset = u64::from(first) * u64::from(stride);
                                let size = u64::from(count) * u64::from(stride);
                                let copy = BufferCopy { source_offset, destination_offset, size };
                                destination_offset += size;
                                copy
                            })
                            .collect();
                        (!copies.is_empty()).then_some((from, to, copies))
                    })
                    .collect();
            // The pre-pass's output, as the frame's draws read it.
            if let (Some(skinned), Some(scene)) = (&readback.skinned, &declared.scene) {
                let to = decl.import_buffer(&host(skinned[at], "skinned"));
                let size = readback.skinned_bytes();
                let whole = BufferCopy { source_offset: 0, destination_offset: 0, size };
                copies.push((scene.skinned, to, vec![whole]));
            }
            // The cull's counters, as its finish made the frame's draws from them.
            let culled = declared.scene.as_ref().and_then(|scene| scene.cull.as_ref());
            if let (Some(counters), Some(cull)) = (&readback.counters, culled) {
                let to = decl.import_buffer(&host(counters[at], "counters"));
                let size = u64::from(CullCounts::BYTES);
                let whole = BufferCopy { source_offset: 0, destination_offset: 0, size };
                copies.push((cull.counters, to, vec![whole]));
            }
            let sources: Vec<_> = copies.iter().map(|copy| copy.0).collect();
            let mut destinations = vec![pixels];
            destinations.extend(copies.iter().map(|copy| copy.1));
            decl.copy_pass(
                &CopyPassDecl {
                    label: "read back",
                    image_sources: &[image],
                    image_destinations: &[],
                    buffer_sources: &sources,
                    buffer_destinations: &destinations,
                },
                move |pass| {
                    let rect = Rect { x: 0, y: 0, extent };
                    pass.copy_image_to_buffer(
                        image,
                        pixels,
                        &[BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect }],
                    );
                    for (from, to, copies) in &copies {
                        pass.copy_buffer(*from, *to, copies);
                    }
                },
            );
        }
        let compiled = graph.compile(decl)?;
        graph.record(compiled, ctx)
    }
}

/// The renderer of a render side with a scene: the G-buffer's, with the terrain registered
/// (`crates/terrain/README.md`, "What the client calls", item 1).
fn scened(
    device: &Arc<dyn Device>,
    desc: &RendererDesc<'_>,
    shaders: &CookedShaders,
    scene: &ClientScene<'_>,
) -> Result<Renderer> {
    let caller = scene.capacities.heap.caller;
    if usize::try_from(caller).is_ok_and(|caller| caller < HEAP.len()) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!(
                "a scene's heap.caller of {caller} is below the present side's {} slots",
                HEAP.len()
            ),
        ));
    }
    let stages = shaders.scene.as_ref().ok_or_else(|| {
        Error::new(ErrorKind::InvalidData, "the shaders were read without a scene's stages")
    })?;
    let capacities = SceneDesc { shaders: Some(stages.scene()), ..scene.capacities };
    let g_buffer = stages.g_buffer(scene.lights);
    let mut renderer = Renderer::with_g_buffer(Arc::clone(device), desc, &capacities, &g_buffer)?;
    let terrain = &scene.terrain;
    let terrain = TerrainDesc {
        side: terrain.side,
        capacity: terrain.capacity,
        table: terrain.table,
        staging: terrain.staging,
        stages: stages.terrain.pair(),
        lit: TARGET_FORMAT,
        surface: terrain.surface,
    };
    let terrain = Terrain::new(Arc::clone(renderer.device()), &terrain)?;
    renderer.add_feature(Box::new(terrain));
    Ok(renderer)
}

/// The static runs `renderer` holds: the lines a frame draws from beside the dynamic slots'.
fn static_runs(renderer: &Renderer) -> Runs {
    let run = |(region, status): (_, RegionStatus)| Some((region, status.block?));
    renderer.regions().filter_map(run).collect()
}

impl Readback {
    /// The buffers of a readback at `extent` of a renderer with `instances` dynamic slots
    /// and `statics` static ones, of a pre-pass's output of `skinned` vertices, and of the
    /// counters of a cull where `culled`.
    fn new(
        device: &dyn Device,
        extent: Extent,
        instances: u32,
        statics: u32,
        skinned: Option<u32>,
        culled: bool,
    ) -> Result<Self> {
        let buffer = |label, size| {
            device.create_buffer(&BufferDesc {
                label,
                size,
                usage: BufferUsage::COPY_DESTINATION,
                memory: MemoryClass::Readback,
                sharing: Sharing::Exclusive,
            })
        };
        let pixel_bytes =
            u64::from(extent.width) * u64::from(extent.height) * u64::from(PIXEL_BYTES);
        let streams = || -> Result<[BufferHandle; 3]> {
            let [place, turn, base] = Self::STRIDES.map(u64::from);
            let instances = u64::from(instances);
            let lines = instances + u64::from(statics);
            let (places, turns, bases) = (lines * place, lines * turn, instances * base);
            Ok([buffer("places", places)?, buffer("turns", turns)?, buffer("bases", bases)?])
        };
        let skinned_vertices = skinned.unwrap_or(0);
        let output = || buffer("skinned", skinned_bytes(skinned_vertices));
        let skinned = skinned.map(|_| Ok::<_, Error>([output()?, output()?])).transpose()?;
        let counts = || buffer("counters", u64::from(CullCounts::BYTES));
        let counters = culled.then(|| Ok::<_, Error>([counts()?, counts()?])).transpose()?;
        Ok(Self {
            extent,
            pixels: [buffer("pixels", pixel_bytes)?, buffer("pixels", pixel_bytes)?],
            records: [streams()?, streams()?],
            skinned,
            skinned_vertices,
            counters,
            drawn: core::array::from_fn(|_| None),
            extracted: Extracted::new(),
            held: BTreeMap::new(),
        })
    }

    fn pixel_bytes(&self) -> u64 {
        u64::from(self.extent.width) * u64::from(self.extent.height) * u64::from(PIXEL_BYTES)
    }

    fn skinned_bytes(&self) -> u64 {
        skinned_bytes(self.skinned_vertices)
    }

    /// The strides of the place, turn and base streams.
    const STRIDES: [u32; 3] =
        [InstancePlace::BYTES, InstanceTurn::BYTES, SceneInstance::BASE_BYTES];

    /// The slots' lines from the bytes read back of the place, turn and base streams.
    fn lines([places, turns, bases]: &[Vec<u8>; 3]) -> Vec<SceneInstance> {
        let word = |bytes: &[u8], i: usize| {
            u32::from_le_bytes([bytes[4 * i], bytes[4 * i + 1], bytes[4 * i + 2], bytes[4 * i + 3]])
        };
        // A base is a placement of the ring's row: cell, offset, rotation.
        let base = |bytes: &[u8]| RenderTransform {
            position: RenderPosition {
                cell: core::array::from_fn(|i| word(bytes, i).cast_signed()),
                offset: core::array::from_fn(|i| f32::from_bits(word(bytes, 3 + i))),
            },
            rotation: core::array::from_fn(|i| f32::from_bits(word(bytes, 6 + i))),
        };
        places
            .as_chunks::<64>()
            .0
            .iter()
            .zip(turns.as_chunks::<32>().0)
            .zip(bases.as_chunks::<40>().0)
            .map(|((place, turn), bytes)| SceneInstance {
                place: InstancePlace::from_bytes(place),
                turn: InstanceTurn::from_bytes(turn),
                base: base(bytes),
            })
            .collect()
    }
}

/// The bytes of a pre-pass's output of `vertices` vertices.
fn skinned_bytes(vertices: u32) -> u64 {
    u64::from(vertices) * u64::from(Vertex::BYTES)
}

fn read(
    device: &dyn Device,
    buffer: BufferHandle,
    len: u64,
    mut take: impl FnMut(&[u8]),
) -> Result<()> {
    device.invalidate_buffer(buffer, 0, len)?;
    device.read_buffer(buffer, 0, len, &mut |bytes| take(bytes))
}

fn counts_of(stats: &FrameStats) -> FrameCounts {
    let of = |kind| KindCounts {
        lost: stats.lost(kind),
        dropped: stats.dropped_in(kind),
        unplaced: stats.unplaced_in(kind),
    };
    FrameCounts {
        server: of(WorldKind::Server),
        client: of(WorldKind::Client),
        prediction: of(WorldKind::Prediction),
    }
}

/// The GPU scene's entry for the streaming driver's scene turn (`lactose-app`'s README,
/// "Streaming", *The scene*), forwarded to the terrain and the renderer: `admit` answers the
/// bytes of both, and a region is held by both or by neither (`crates/terrain/README.md`,
/// "What the client calls", items 2 and 3). A render side made with [`ClientRender::new`] has
/// no scene and refuses every admission as `Renderer::admit` does. The render side makes one
/// renderer and never makes another, so the scene's epoch never moves.
impl RegionScene for ClientRender {
    fn admit(&mut self, region: RegionId, assets: &[UntypedHandle]) -> Result<u64> {
        let arrival = RegionArrival { region, assets };
        let tile = match self.renderer.feature_mut::<Terrain>() {
            Some(terrain) => terrain.admit(&arrival)?,
            None => 0,
        };
        match self.renderer.admit(&arrival) {
            Ok(admission) => {
                if let Some(readback) = &mut self.images.readback {
                    readback.held.insert(region, assets.to_vec());
                }
                // The region is drawn all the same, and no boom is held to it.
                if let Err(failure) = self.collision.admit(region, assets) {
                    tracing::warn!(
                        target: crate::LOG_TARGET,
                        region = region.0,
                        ?failure,
                        "a region's collision cannot be read: no boom is held to it"
                    );
                }
                Ok(admission.bytes + tile)
            }
            Err(error) => {
                if let Some(terrain) = self.renderer.feature_mut::<Terrain>() {
                    terrain.release(region);
                }
                Err(error)
            }
        }
    }

    fn release(&mut self, region: RegionId) -> Result<()> {
        self.renderer.release(region)?;
        self.collision.release(region);
        if let Some(terrain) = self.renderer.feature_mut::<Terrain>() {
            terrain.release(region);
        }
        if let Some(readback) = &mut self.images.readback {
            readback.held.remove(&region);
        }
        Ok(())
    }

    fn epoch(&self) -> u64 {
        0
    }
}

impl RenderSide for ClientRender {
    fn present_queue(&self) -> QueuePath {
        self.graph.device().capabilities().queues.present
    }

    fn open(&mut self, ctx: &mut JobContext<'_>) -> Result<Region> {
        loop {
            match self.renderer.open()? {
                Opened::Ready => return Ok(Region::Ready),
                // The frame asks again at its next frame: nothing here waits.
                Opened::Wait(point) => return Ok(Region::Wait(point)),
                // After torn frames alone: a frame with no pass still signals a point. This
                // is the one submit outside `submit`, which is why the frame calls `open`
                // with no present call in flight where the roles share a queue.
                Opened::Unsubmitted => {
                    let empty = self.graph.compile(FrameDecl::new(1))?;
                    let recorded = self.graph.record(empty, ctx)?;
                    let point = self.graph.submit(recorded)?;
                    self.ended(point);
                }
            }
        }
    }

    fn sink(&mut self) -> Box<dyn InstanceSink> {
        let sink = self.renderer.sink();
        match &mut self.images.readback {
            Some(readback) => Box::new(readback.extracted.recording(sink)),
            None => Box::new(sink),
        }
    }

    fn present(
        &mut self,
        ctx: &mut JobContext<'_>,
        frame: &PresentFrame<'_>,
        time: FrameTime,
    ) -> Result<()> {
        // The frame's job starts here: what runs before it in the job is the acquire of
        // the snapshot's pair alone (`lactose-app`'s `frame_job`).
        if let Some(start) = stamps::now() {
            stamps::stamp(Stamp::Job { thread: stamps::thread(), start });
        }
        // The camera follows the first rig of the newer snapshot, in key order: the walk's
        // one. With none the schedule names no camera, and the frame keeps its own.
        let focus = frame.newer().rows::<CameraRig>().next().map(|(key, _)| key);
        let orbit = Orbit::of(&self.input.read());
        let boom = Some(BoomView { collision: &self.collision, orbit, radius: BOOM_RADIUS });
        let view = PresentView { fraction: time.fraction, focus, boom, remote: None };
        let output = self.schedule.frame(frame, &view, &mut NoEvents);
        self.pose = output.camera.or(self.pose);
        self.fraction = time.fraction;
        // Handed to the renderer by the frame's draw, the one place between the renderer's
        // `open` and its `prepare`. The rows come in ascending key order, which is the order
        // the renderer keeps ("Lights").
        if let Some(lights) = &mut self.lights {
            lights.clear();
            lights.extend(frame.newer().rows::<Light>().filter_map(|(key, light)| {
                let placed = interpolate(frame, key, time.fraction)?;
                Some(PlacedLight { transform: RenderTransform::from_sim(&placed), light })
            }));
        }
        // On the pair and at the fraction the frame's instances are drawn from, and handed to
        // the renderer where the lights are.
        if let Some(characters) = &mut self.characters {
            characters.pose(ctx, frame, time.fraction);
        }
        Ok(())
    }

    fn draw(&mut self, ctx: &mut JobContext<'_>, draw: Draw) -> Result<FrameCounts> {
        let drawn = self.drawn(ctx, draw);
        if let Some(at) = stamps::now() {
            stamps::stamp(Stamp::Drew(at));
        }
        drawn
    }

    fn submit(&mut self) -> Result<Submitted> {
        let entered = stamps::now();
        let submitted = self.submitted();
        if let (Some(entered), Some(latched), Ok(submitted)) =
            (entered, self.latched.take(), &submitted)
        {
            let returned = Instant::now();
            let point = submitted.point.value;
            stamps::stamp(Stamp::Submit { entered, latched, returned, point });
        }
        submitted
    }
}

impl ClientRender {
    /// [`RenderSide::draw`]'s body: the trait's method stamps its return.
    fn drawn(&mut self, ctx: &mut JobContext<'_>, draw: Draw) -> Result<FrameCounts> {
        // Nothing is prepared yet: an error here ends no frame.
        let (image, new) = self.target(draw)?;
        // The `Client` world's pass ended inside `Simulation::run_passes`, before this job
        // began, so the batch begins after it (renderer, "Writers").
        {
            let writer = self.renderer.remote();
            let write = |rows: &[_]| stamps::closure("writer", || writer.write(rows));
            lactose_presentation::upload(ctx, self.schedule.remote(), write);
        }
        // The frame's lights, with the ambient and the exposure of a frame that has none: an
        // empty set is `LightSet::NONE`.
        if let Some(lights) = &self.lights {
            self.lit = Some(self.renderer.lights(&LightSet { lights, ..LightSet::NONE })?);
        }
        // The frame's palettes: the renderer resolves the last it is given for an instance, at
        // `prepare` (renderer, "Skinning"), and a frame that does not draw hands none over.
        let before = self.renderer.scene_stats();
        if let Some(characters) = &mut self.characters {
            characters.hand_over(&mut self.renderer)?;
        }
        if let Some(readback) = &mut self.images.readback {
            readback.extracted.before_prepare();
        }
        let stats = match self.renderer.prepare() {
            Ok(stats) => stats,
            Err(error) => {
                // A device's error left the frame prepared, to be ended here; after a
                // refusal `torn` does nothing (renderer, "Errors and drops").
                self.torn();
                return Err(error);
            }
        };
        let copying = self.images.readback.as_mut().map(|readback| {
            let extracted = &mut readback.extracted;
            if stats.any_lost() || stats.dropped > 0 || stats.unplaced > 0 || stats.duplicates > 0 {
                extracted
                    .break_for(format!("a frame lost, dropped or did not place rows: {stats:?}"));
            }
            let expected = extracted
                .records(self.renderer.slots())
                .ok_or_else(|| extracted.broken().unwrap_or_default().to_owned());
            let handed = self.characters.as_ref().and_then(Characters::handed);
            let crowd = handed.map(|handed| {
                let slots = self.renderer.slots();
                let pose = |handed: &Handed| CharacterPose {
                    key: handed.key,
                    slot: slots.get(handed.kind, handed.key).map(|slot| slot.index()),
                    mesh: handed.mesh,
                    bones: handed.bones.clone(),
                };
                let counts = SkinCounts::between(&before, &self.renderer.scene_stats());
                (handed.iter().map(pose).collect(), counts)
            });
            let runs = static_runs(&self.renderer);
            Lines { expected, runs, placed: self.lights.clone().unwrap_or_default(), crowd }
        });
        // Taken from `Undefined` in a submit that waits for the present thread's last read
        // of this image, and handed on to the present role (rhi-api, "The present thread";
        // graph, "Imports"). A new image has no read to wait for.
        let import = ImageImport {
            label: "target",
            image,
            mips: 1,
            layers: 1,
            sharing: Sharing::Exclusive,
            initial: on(ImageState::Undefined, GRAPHICS),
            last: on(ImageState::ColourAttachment, GRAPHICS),
            handoff: Some(on(ImageState::SampledRead, QueueRole::Present)),
            ready: if new { None } else { draw.ready },
        };
        let at = draw.target.index();
        let readback = self.images.readback.as_ref().zip(copying.as_ref());
        let readback = readback.map(|(readback, lines)| (readback, at, &lines.runs));
        match Self::recorded_frame(
            &self.renderer,
            &mut self.graph,
            ctx,
            &import,
            (draw.extent, self.fraction),
            readback,
        ) {
            Ok(frame) => {
                self.recorded = Some(Recorded { frame, target: draw.target, extent: draw.extent });
                self.copying = copying;
                Ok(counts_of(&stats))
            }
            Err(error) => {
                // The frame was prepared and will not be submitted.
                self.torn();
                Err(error)
            }
        }
    }

    /// Ends the frame submitted at `point`, for the renderer and the terrain: each frees what
    /// the frame read once the point is reached.
    fn ended(&mut self, point: TimelinePoint) {
        self.renderer.submitted(point);
        if let Some(terrain) = self.renderer.feature_mut::<Terrain>() {
            terrain.submitted(point);
        }
    }

    /// [`RenderSide::submit`]'s body, which sets `latched` where a run takes stamps: the
    /// trait's method stamps the call with it.
    fn submitted(&mut self) -> Result<Submitted> {
        let Recorded { frame, target, extent } = self
            .recorded
            .take()
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "no frame is recorded"))?;
        let copying = self.copying.take();
        // The latch's age is counted from here: the input is read next, once, and the age
        // holds the boom's recheck.
        self.latched = stamps::now();
        let sample = self.input.read();
        let (pivot, boom) = match &self.pose {
            Some(pose) => (pose.pivot, self.collision.boom(pose, Orbit::of(&sample), BOOM_RADIUS)),
            None => (RenderPosition::from_sim(Vec3::ZERO), BOOM),
        };
        // The latch reads a slot, and the shared one may hold a newer sample by then than the
        // boom was cast for.
        self.checked.publish(sample);
        let latch = CameraLatch { pivot, input: &self.checked, boom, projection: PROJECTION };
        let latched = match self.renderer.latch(&latch) {
            Ok(latched) => latched,
            Err(error) => {
                self.torn();
                return Err(error);
            }
        };
        debug_assert_eq!(
            [latched.yaw, latched.pitch].map(f32::to_bits),
            [sample.yaw, sample.pitch].map(f32::to_bits),
            "the camera is latched with the sample the boom was cast for"
        );
        let point = match self.graph.submit(frame) {
            Ok(point) => point,
            Err(error) => {
                self.torn();
                return Err(error);
            }
        };
        self.ended(point);
        let at = target.index();
        let slot = self.images.targets[at].as_mut().expect("`draw` made the target");
        slot.drawn = Some(point);
        let image = slot.image;
        if let Some(readback) = &mut self.images.readback {
            // A frame at another extent copied nothing into the target's buffers.
            readback.drawn[at] = copying.filter(|_| extent == readback.extent).map(|lines| {
                // The latch's own view: the camera bit for bit, and the eye.
                let (yaw, pitch, range) = (latched.yaw, latched.pitch, ViewData::RANGE_MAX);
                let view = ViewData::orbit(pivot, yaw, pitch, boom, PROJECTION, extent, range);
                debug_assert_eq!(view.camera, latched.data, "the latch computes `orbit`'s");
                Copied { view, fraction: self.fraction, lights: self.lit, lines }
            });
        }
        self.last = Some(target);
        // The next frame's region. After a `submitted` every held region has a point, so
        // `Unsubmitted` cannot be the answer; an error is the next frame's `open`'s to
        // report.
        let region = match self.renderer.open() {
            Ok(Opened::Ready) => Region::Ready,
            Ok(Opened::Wait(point)) => Region::Wait(point),
            Ok(Opened::Unsubmitted) | Err(_) => Region::Wait(point),
        };
        Ok(Submitted { image, point, region })
    }
}
