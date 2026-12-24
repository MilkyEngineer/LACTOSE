//! The renderer: what it is made with, and the steps a frame takes through it.

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use lactose_core::{Error, ErrorKind, Result};
use lactose_ecs::WorldKind;
use lactose_render_graph::{
    BufferAccess, BufferId, BufferImport, BufferUse, ColourUse, ComputePassDecl, ComputeRecorder,
    CopyPassDecl, DepthUse, FrameDecl, ImageId, ImageImport, PassId, RenderPassDecl,
    TransientImage,
};
use lactose_rhi_api::{
    BufferCopy, BufferDesc, BufferHandle, BufferImageCopy, BufferState, BufferUsage,
    ComputePipelineHandle, Device, Extent, GraphicsPipelineHandle, HeapSlot, ImageDesc,
    ImageHandle, ImageState, IndexedIndirectArgs, Load, MemoryClass, QueueRole, Rect, SamplerDesc,
    SamplerIndex, Sharing, StateOn, TimelinePoint, Viewport,
};

use crate::batch::Builder;
use crate::camera::{CameraData, CameraLatch, LatchedCamera};
use crate::cull::{self, CullInputs, CullWork, ViewData};
use crate::feature::{FeatureView, RenderFeature};
use crate::gbuffer::{
    self, GBufferDesc, GBufferFrame, GBufferObjects, GeometryDraws, GeometryInputs, LightingDraw,
    LightingFrame, MotionView,
};
use crate::light::{LightBin, LightHeader, LightRecord, LightingObjects};
use crate::pipeline::{self, DEPTH, Pipelines};
use crate::records::{InstancePlace, InstanceTurn, SceneInstance, TagEntry};
use crate::resident::{LANE_MIPS, Pack, Scene, SkinRun, Table};
use crate::scatter::{BatchRange, ScatterBatch, ScatterEntry, StagingRow};
use crate::scene::{PoolUse, SceneDesc, SceneFrame};
use crate::shader::{CLEAR, SCATTER_GROUP, SKIN_GROUP, Shaders, TRIANGLE};
use crate::slots::SlotTable;
use crate::staging::{
    ExtractSink, REGIONS_MAX, RemoteWriter, Staging, Unsealed, Use, kind_index, next_generation,
};

/// The target of the renderer's events: a frame's dropped rows and lost kinds at debug
/// level, and an error from a destroy in the renderer's drop.
pub const LOG_TARGET: &str = "cheddar";

/// What a renderer is made with.
#[derive(Clone, Copy, Debug)]
pub struct RendererDesc<'a> {
    /// The most instances held at once, at least one: the slots of the slot table and
    /// the dynamic lines of the place, turn and base streams.
    pub instances: u32,
    /// The rows one region of the staging ring holds, at least one: every row the writers
    /// write between two [`prepare`](Renderer::prepare)s, with the room each pass's
    /// `begin`, `end` and removed keys take (`README.md`, "Regions"). A region that holds
    /// one full pass of every world shown and the remote upload never drops a row.
    pub rows: u32,
    /// The regions of the ring, at least two: one open to the writers, and one for each
    /// frame the device may still be reading. Each has a camera buffer of its own.
    pub regions: u32,
    /// The cooked shaders, or `None` for a renderer that stages and prepares and declares
    /// nothing: what a cost test of the ring is made with, with no shader cooked.
    pub shaders: Option<Shaders<'a>>,
}

/// Whether a region is open to the writers.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Opened {
    /// A region is open: the writers of the next frame may run.
    Ready,
    /// No region is free. One comes free when this point is reached: the point of the
    /// held region whose frame was submitted longest ago. The caller waits for it,
    /// `Device::wait_timeline`, off the frame-critical workers, and calls
    /// [`Renderer::open`] again.
    Wait(TimelinePoint),
    /// No region is free and no point frees one yet: each is sealed for the frame that
    /// is prepared and not ended, or held by a torn frame that no submitted frame has
    /// followed. One comes free at the point of the next
    /// [`Renderer::submitted`]: the prepared frame's, or, with no frame prepared, that
    /// of a frame the caller submits with nothing of the renderer's in it. Returned only
    /// after a torn frame.
    Unsubmitted,
}

/// What a frame's [`prepare`](Renderer::prepare) took from the region and did to the
/// slot table. Counts, for a test, a trace and the frame's own decisions. None is a
/// timing, and each saturates at `u32::MAX`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct FrameStats {
    /// The rows extract's passes wrote into the region.
    pub pass_rows: u32,
    /// The rows the remote batches wrote into the region, those of every batch that was
    /// not applied included: such a batch, whichever the reason, is counted here alone
    /// (`README.md`, "Slots").
    pub remote_rows: u32,
    /// The rows a writer could not write: the region was full, no region was open, or
    /// the device refused the write; never a written row. Those of each kind's extract
    /// passes are also counted by [`dropped_in`](Self::dropped_in); the remote batch's are
    /// counted here alone, since the next frame's batch writes every remote instance
    /// again. Below saturation it is at least the sum of `dropped_in` over the kinds,
    /// in every frame. A pass lost with no region open can still be reported lost a frame
    /// before some of its dropped rows are counted, the early report "Writers" allows, and
    /// never a frame after: `models::a_kinds_rows_are_never_taken_before_its_loss`.
    pub dropped: u32,
    /// The rows left out of the batch because a later row of their pass or batch named
    /// the same instance. Zero unless a writer broke its contract.
    pub duplicates: u32,
    /// The rows left out of the batch because their instance was new and every slot was
    /// held. Those of each kind's extract passes are also counted by
    /// [`unplaced_in`](Self::unplaced_in); the remote batch's are counted here alone.
    pub unplaced: u32,
    /// The slots given to new instances.
    pub allocated: u32,
    /// The slots freed.
    pub freed: u32,
    /// The entries of the frame's batch.
    pub entries: u32,
    /// The instances that hold a slot after the frame's batch.
    pub live: u32,
    /// The kinds lost in the frame, as bits. Read through [`lost`](Self::lost).
    lost: u8,
    /// The dropped rows of each kind's extract passes, by [`kind_index`]. Read through
    /// [`dropped_in`](Self::dropped_in).
    dropped_by_kind: [u32; 3],
    /// The unplaced rows of each kind's extract passes, by [`kind_index`]. Read through
    /// [`unplaced_in`](Self::unplaced_in).
    unplaced_by_kind: [u32; 3],
}

impl FrameStats {
    /// Whether `kind` was *lost* in the frame: a pass of that kind could not leave its
    /// `begin`, its `end` or a removed key in the region, or began while no region was
    /// open, so the renderer applied nothing of the kind's passes and freed every slot
    /// the kind held. The kind shows nothing until a full pass, which the frame gets with
    /// `ExtractState::set_sink`; a client's replicated world is shown again by the next
    /// remote batch (`README.md`, "Writers").
    #[must_use]
    pub const fn lost(&self, kind: WorldKind) -> bool {
        self.lost & kind_bit(kind) != 0
    }

    /// Whether any kind was lost in the frame.
    #[must_use]
    pub const fn any_lost(&self) -> bool {
        self.lost != 0
    }

    /// The rows of `kind`'s extract passes that were dropped. Extract writes a dropped
    /// row again only at its settling write, when it changes, or at a full pass, so a
    /// frame that finds this above zero brings a full pass of the world of `kind` about
    /// with `ExtractState::set_sink` (`README.md`, "Writers").
    #[must_use]
    pub const fn dropped_in(&self, kind: WorldKind) -> u32 {
        self.dropped_by_kind[kind_index(kind)]
    }

    /// The rows of `kind`'s extract passes that were left out because every slot was
    /// held. Their instances are not drawn until extract writes them again, so a frame
    /// that finds this above zero brings a full pass of the world of `kind` about, as for
    /// [`dropped_in`](Self::dropped_in).
    #[must_use]
    pub const fn unplaced_in(&self, kind: WorldKind) -> u32 {
        self.unplaced_by_kind[kind_index(kind)]
    }
}

/// The bit of [`FrameStats`]'s lost kinds that stands for `kind`.
const fn kind_bit(kind: WorldKind) -> u8 {
    1 << kind_index(kind)
}

/// What a frame's [`declare`](Renderer::declare) is given.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FrameView {
    /// The colour target, which the caller imported into the declaration: an image of
    /// the format [`Shaders::target`] names. The triangle pass clears it.
    pub target: ImageId,
    /// The target's extent: the frame's one extent, which is also the viewport's, the
    /// depth image's and, at the latch, the camera's aspect ratio. Each side is above
    /// zero and at most `Capabilities::viewport_extent`.
    pub extent: Extent,
    /// Where between its two placements each instance is drawn, from zero, the previous
    /// one, to one, the current one: the presentation frame's fraction.
    pub fraction: f32,
}

/// What a frame's [`declare`](Renderer::declare) added to the declaration, by its ids: for
/// a pass the caller declares after it, such as a test's copy of the streams into a
/// readback.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DeclaredFrame {
    /// The place stream, an [`InstancePlace`] line for each slot, which the frame leaves
    /// in `BufferState::ShaderRead` on the graphics queue, as it does the turn and base
    /// streams. Each of the three is made with `BufferUsage::COPY_SOURCE`, so a copy pass
    /// may read it once a scatter has written it: in a frame whose `SlotTable::extent` is
    /// above zero.
    pub places: BufferId,
    /// The turn stream, an [`InstanceTurn`] line for each slot.
    pub turns: BufferId,
    /// The base stream, a placement of [`SceneInstance::BASE_BYTES`] for each dynamic
    /// slot, which the scatter alone reads and writes.
    pub bases: BufferId,
    /// The frame's camera buffer, which the latch writes.
    pub camera: BufferId,
    /// The depth image the triangle pass wrote.
    pub depth: ImageId,
    /// The scatter pass, or `None` in a frame whose batch is empty, which declares none.
    pub scatter: Option<PassId>,
    /// The triangle pass.
    pub triangles: PassId,
    /// What the frame added for the GPU scene, or `None` on a renderer with none
    /// (`README.md`, "The scene").
    pub scene: Option<SceneFrame>,
}

/// The minimal renderer of one device (the milestone 2 plan, decision 5.4).
///
/// A frame goes through it in this order, each step one call: [`open`](Self::open), then
/// the writers ([`sink`](Self::sink)'s passes and [`remote`](Self::remote)'s batch), then
/// [`prepare`](Self::prepare), [`declare`](Self::declare), the caller's compile and
/// record, [`latch`](Self::latch), the caller's submit, and [`submitted`](Self::submitted)
/// or [`torn`](Self::torn). The next frame's `open` may come any time after `prepare`
/// (`README.md`, "A frame, by step").
///
/// `Send + Sync + 'static`, so that it sits in a world's resource or behind a `dyn`
/// object. Every call that changes it takes `&mut self`, one thread at a time by the
/// borrow, with no lock, but [`declare`](Self::declare): that takes `&self`, so that its
/// recorders may borrow the renderer, and stores the frame's extent in one atomic word,
/// which is also the mark that the prepared frame is declared (`README.md`,
/// "Concurrency").
///
/// Its drop waits for nothing and destroys its buffers and pipelines. It is dropped off
/// the frame-critical workers, as a device's objects are, after the graph that submitted
/// its frames, whose drop waited for every submit it made; an object a submit still uses
/// is leaked, not destroyed (`README.md`, "Errors and drops").
pub struct Renderer {
    /// The device every call reaches.
    device: Arc<dyn Device>,
    /// What the renderer shares with the writers.
    staging: Arc<Staging>,
    /// The slot table.
    slots: SlotTable,
    /// The prepared frame's declared extent, `width << 32 | height`, or zero while it is
    /// not declared: `declare` refuses a side of zero, so zero is free to mean that.
    /// `declare` sets it with one `Relaxed` compare-exchange from zero, and `prepare`
    /// clears it; every call but `declare` reaches it through `&mut self`, which orders it
    /// after every `declare`.
    declared: AtomicU64,
    /// The prepared frame's declared fraction, as its bits: set by `declare` beside
    /// `declared`, and read by `latch` under `&mut self`.
    fraction: AtomicU32,
    /// The providers, in registration order.
    features: Vec<Box<dyn RenderFeature>>,
    /// The regions' buffers but their rows, which `staging` holds, and their states.
    regions: Vec<Region>,
    /// The open generation of the region opened last.
    generation: u32,
    /// The frame prepared and not yet ended.
    frame: Option<Prepared>,
    /// The batch of the frame last prepared.
    entries: Vec<ScatterEntry>,
    /// Its dispatches.
    dispatches: Vec<BatchRange>,
    /// What applies a sealed region to the slot table.
    builder: Builder,
    /// The place, turn and base streams, in `MemoryClass::Device`.
    streams: Streams,
    /// The built-in triangle's vertices.
    vertices: BufferHandle,
    /// The built-in triangle's indices.
    indices: BufferHandle,
    /// The pipelines, where the renderer was made with shaders.
    pipelines: Option<Pipelines>,
    /// Whether the next frame declared imports the streams from `Undefined`: the
    /// renderer's first, and the first after a torn frame.
    fresh: bool,
    /// How many frames were submitted, which orders the held regions.
    submitted: u64,
    /// How many frames were prepared: the number of the last one.
    pub(crate) prepared: u64,
    /// The number of the last prepared frame whose region's point was reached.
    completed: u64,
    /// The most slots or entries one dispatch of the scatter's pass covers.
    per_dispatch: u32,
    /// The GPU scene, where `Renderer::with_scene` made one.
    pub(crate) scene: Option<Box<Scene>>,
    /// The G-buffer, where `Renderer::with_g_buffer` made one.
    g_buffer: Option<GBufferObjects>,
    /// The lighting, where `Renderer::with_g_buffer` was given its stages.
    pub(crate) lighting: Option<LightingObjects>,
    /// The bytes of every buffer the renderer made, by `MemoryClass`: `Device`, `Upload`
    /// and `Readback`.
    pub(crate) class_bytes: [u64; 3],
    /// The dynamic slots' pool but its `used`, which is the slot table's: its peak and its
    /// refusals, the rows left out for want of a slot, counted at each `prepare`.
    pub(crate) dynamic: PoolUse,
}

/// The three buffers with a line for a slot (`README.md`, "The scene").
#[derive(Clone, Copy, Debug)]
struct Streams {
    /// `D + S` lines of [`InstancePlace`].
    places: BufferHandle,
    /// `D + S` lines of [`InstanceTurn`].
    turns: BufferHandle,
    /// `D` placements.
    bases: BufferHandle,
}

/// One region of the ring, as the renderer holds it.
struct Region {
    /// The frame's batch: room for `instances + 2 * rows` entries.
    entries: BufferHandle,
    /// The draw's arguments.
    args: BufferHandle,
    /// The camera.
    camera: BufferHandle,
    state: RegionState,
    /// The number of the frame last prepared in it.
    frame: u64,
}

/// Where a region is in its cycle (`README.md`, "Regions").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RegionState {
    Free,
    Open,
    Sealed,
    /// Submitted with `point`, the `order`th frame submitted.
    Held {
        point: TimelinePoint,
        order: u64,
    },
    /// Left by a torn frame, until the next `submitted`.
    Torn,
}

/// The frame prepared and not yet ended.
#[derive(Clone, Copy, Debug)]
struct Prepared {
    /// Its region.
    region: u32,
    /// Whether its batch and arguments reached the device: a frame whose `prepare` failed
    /// is not declared, and is ended with `torn`.
    uploaded: bool,
    /// Whether it was latched.
    latched: bool,
}

/// `state` on the graphics queue, the one queue every buffer of the renderer is used on.
const fn on_graphics<S>(state: S) -> StateOn<S> {
    StateOn { state, queue: QueueRole::Graphics }
}

/// Imports `buffer` into `frame` on the graphics queue, from `initial` to `last`.
fn import_buffer(
    frame: &mut FrameDecl<'_>,
    label: &'static str,
    buffer: BufferHandle,
    initial: BufferState,
    last: BufferState,
) -> BufferId {
    frame.import_buffer(&BufferImport {
        label,
        buffer,
        sharing: Sharing::Exclusive,
        initial: on_graphics(initial),
        last: on_graphics(last),
        ready: None,
    })
}

fn invalid(message: &'static str) -> Error {
    Error::new(ErrorKind::InvalidData, message)
}

/// The most entries a batch of a renderer of `instances` instances and `rows` rows a region
/// holds, `instances + 2 * rows`: a free of every slot after a torn frame, and a row and a
/// free for each row. A [`BatchRange`] names an entry by a `u32`, so a description past
/// `u32::MAX` is refused, before any buffer is made.
fn batch_bound(instances: u32, rows: u32) -> Result<u32> {
    let batch = u64::from(instances) + 2 * u64::from(rows);
    u32::try_from(batch).map_err(|_| {
        invalid("a renderer's batch, `instances + 2 * rows` entries, is at most `u32::MAX`")
    })
}

impl Renderer {
    /// A renderer for `device`: the ring's regions, a camera buffer for each, the
    /// place, turn and base streams, the built-in triangle's vertices and indices, and, with
    /// `desc.shaders`, the scatter's pipeline and the triangle pass's. Region zero is
    /// open when it returns, so the writers may run before the first
    /// [`open`](Self::open).
    ///
    /// Every pipeline the renderer uses is made here and none in a frame (architecture
    /// section 12.5, "All are created at load"), so that once it has returned
    /// `Device::pipeline_cache` holds them and `Device::pipeline_stats` counts them; the
    /// client binary writes the cache file, and the renderer opens none.
    ///
    /// # Errors
    ///
    /// `ErrorKind::InvalidData` where `desc.instances` or `desc.rows` is zero or
    /// `desc.regions` is less than two or more than 65,535, the most the open word's
    /// region index holds (`README.md`, "Concurrency"), where the batch's bound,
    /// `desc.instances + 2 * desc.rows` entries, is past `u32::MAX`, the most a
    /// [`BatchRange`] names (`README.md`, "Regions"), checked before any buffer is made,
    /// and for a cooked shader whose
    /// reflection is not the interface's (its stage, the bytes of its push block, its
    /// heap, its constants, its inputs and outputs), naming the shader and the field
    /// (`README.md`, "Pipelines and shaders"); what the device returns for a buffer or a
    /// pipeline it cannot make.
    /// After an error nothing it made is left on the device. The scatter's workgroup, which
    /// the cooked format carries, is held to
    /// [`SCATTER_GROUP`](crate::shader::SCATTER_GROUP): `new` refuses any other.
    pub fn new(device: Arc<dyn Device>, desc: &RendererDesc<'_>) -> Result<Self> {
        Self::make(device, desc, None, None)
    }

    /// [`new`](Self::new), with `scene` what `Renderer::with_scene` adds, and with
    /// `g_buffer` what `Renderer::with_g_buffer` adds to that: every check of each before
    /// any object is made, and nothing left made after an error.
    pub(crate) fn make(
        device: Arc<dyn Device>,
        desc: &RendererDesc<'_>,
        scene: Option<&SceneDesc<'_>>,
        g_buffer: Option<&GBufferDesc<'_>>,
    ) -> Result<Self> {
        if desc.instances == 0 || desc.rows == 0 {
            return Err(invalid("a renderer holds at least one instance and one row"));
        }
        if !(2..=REGIONS_MAX).contains(&desc.regions) {
            return Err(invalid("a renderer has from 2 to 65,535 regions"));
        }
        let batch = u64::from(batch_bound(desc.instances, desc.rows)?);
        if let Some(shaders) = &desc.shaders {
            pipeline::check(shaders)?;
        }
        let statics = match scene {
            Some(scene) => crate::scene::check(&*device, desc, scene)?,
            None => 0,
        };
        if let (Some(scene), Some(g_buffer)) = (scene, g_buffer) {
            gbuffer::check(&*device, desc, scene, g_buffer)?;
        }
        let mut made = Made::new(&*device);
        let address = BufferUsage::DEVICE_ADDRESS;
        let upload = MemoryClass::Upload;
        let mut rows = Vec::new();
        let mut regions = Vec::new();
        for _ in 0..desc.regions {
            let size = u64::from(desc.rows) * u64::from(StagingRow::BYTES);
            rows.push(made.buffer("cheddar::rows", size, address, upload)?);
            let size = batch * u64::from(ScatterEntry::BYTES);
            let entries = made.buffer("cheddar::entries", size, address, upload)?;
            let size = u64::from(IndexedIndirectArgs::BYTES);
            let args = made.buffer("cheddar::args", size, BufferUsage::INDIRECT, upload)?;
            let size = match (scene, g_buffer) {
                (Some(_), Some(_)) => MotionView::VIEW_BYTES,
                (Some(_), None) => ViewData::BYTES,
                (None, _) => CameraData::BYTES,
            };
            let size = u64::from(size);
            let camera = made.buffer("cheddar::camera", size, address, upload)?;
            regions.push(Region { entries, args, camera, state: RegionState::Free, frame: 0 });
        }
        regions[0].state = RegionState::Open;
        let mut usage = address.union(BufferUsage::COPY_SOURCE);
        if scene.is_some() {
            // The arrivals pass copies a block's lines into the place and turn streams.
            usage = usage.union(BufferUsage::COPY_DESTINATION);
        }
        let lines =
            |stride: u32| (u64::from(desc.instances) + u64::from(statics)) * u64::from(stride);
        let device_class = MemoryClass::Device;
        let streams = Streams {
            places: made.buffer(
                "cheddar::places",
                lines(InstancePlace::BYTES),
                usage,
                device_class,
            )?,
            turns: made.buffer(
                "cheddar::turns",
                lines(InstanceTurn::BYTES),
                usage,
                device_class,
            )?,
            bases: made.buffer(
                "cheddar::bases",
                u64::from(desc.instances) * u64::from(SceneInstance::BASE_BYTES),
                usage,
                device_class,
            )?,
        };
        let bytes: Vec<u8> = TRIANGLE.as_flattened().iter().flat_map(|v| v.to_le_bytes()).collect();
        let vertices = made.buffer("cheddar::vertices", bytes.len() as u64, address, upload)?;
        made.fill(vertices, &bytes)?;
        let bytes: Vec<u8> = [0_u32, 1, 2].iter().flat_map(|i| i.to_le_bytes()).collect();
        let indices =
            made.buffer("cheddar::indices", bytes.len() as u64, BufferUsage::INDEX, upload)?;
        made.fill(indices, &bytes)?;
        let pipelines = match &desc.shaders {
            Some(shaders) => {
                let pipelines = pipeline::make(&*device, shaders)?;
                made.compute.push(pipelines.scatter);
                made.graphics.push(pipelines.triangles);
                Some(pipelines)
            }
            None => None,
        };
        let groups = device.capabilities().compute_groups[0].max(1);
        let per_dispatch = groups.min(u32::MAX / SCATTER_GROUP) * SCATTER_GROUP;
        // Before the scene's objects, which write the heap's slots: an error after those
        // would leave a slot naming an image that could not then be destroyed.
        let lighting = match (g_buffer, &desc.shaders) {
            (Some(GBufferDesc { lighting: Some(stages), lights, .. }), Some(shaders)) => {
                let pipelines = pipeline::make_lighting(&*device, stages, shaders.target)?;
                made.graphics.extend(pipelines.depth_only);
                made.graphics.extend(pipelines.forward);
                made.graphics.push(pipelines.lighting);
                made.compute.push(pipelines.bin);
                let size = u64::from(LightHeader::BYTES)
                    + u64::from(*lights) * u64::from(LightRecord::BYTES);
                let mut buffers = Vec::with_capacity(regions.len());
                for _ in &regions {
                    buffers.push(made.buffer("cheddar::lights", size, address, upload)?);
                }
                let size = LightBin::TABLE_BYTES;
                let usage = address.union(BufferUsage::COPY_SOURCE);
                let bins = made.buffer("cheddar::bins", size, usage, MemoryClass::Device)?;
                Some(LightingObjects {
                    depth_only: pipelines.depth_only,
                    forward: pipelines.forward,
                    lighting: pipelines.lighting,
                    bin: pipelines.bin,
                    buffers,
                    bins,
                    capacity: *lights,
                    given: None,
                    pool: PoolUse { capacity: u64::from(*lights), ..PoolUse::default() },
                })
            }
            _ => None,
        };
        let g_buffer = match (g_buffer, &desc.shaders) {
            (Some(g_buffer), Some(shaders)) => {
                let pipelines =
                    pipeline::make_g_buffer(&*device, &g_buffer.g_buffer, shaders.target)?;
                made.graphics.extend(pipelines);
                let lit = shaders.target;
                Some(GBufferObjects { pipelines, lit, kept: None, latched: None })
            }
            _ => None,
        };
        let scene = match scene {
            Some(scene) => {
                // The rows and the batch of each region: a frame with a scene declares
                // both whatever the writers left.
                let mut primed = rows.clone();
                primed.extend(regions.iter().map(|region| region.entries));
                Some(Box::new(crate::scene::make(&mut made, desc, scene, batch, &primed)?))
            }
            None => None,
        };
        let class_bytes = made.keep();

        let staging = Arc::new(Staging::new(Arc::clone(&device), desc.rows, &rows));
        Ok(Self {
            device,
            staging,
            slots: SlotTable::new(desc.instances),
            declared: AtomicU64::new(0),
            fraction: AtomicU32::new(0),
            features: Vec::new(),
            regions,
            generation: 1,
            frame: None,
            entries: Vec::new(),
            dispatches: Vec::new(),
            builder: Builder::new(per_dispatch),
            streams,
            vertices,
            indices,
            pipelines,
            fresh: true,
            submitted: 0,
            prepared: 0,
            completed: 0,
            per_dispatch,
            scene,
            g_buffer,
            lighting,
            class_bytes,
            dynamic: PoolUse { capacity: u64::from(desc.instances), ..PoolUse::default() },
        })
    }

    /// The device the renderer was made for.
    #[must_use]
    pub fn device(&self) -> &Arc<dyn Device> {
        &self.device
    }

    /// The open region, where one is.
    pub(crate) fn open_region(&self) -> Option<u32> {
        // Below `REGIONS_MAX`, which `new` holds the ring to.
        self.regions.iter().position(|region| region.state == RegionState::Open).map(|at| at as u32)
    }

    /// A sink for one world's extract: `ExtractState::set_sink` takes it in a box. Each
    /// world shown holds one of its own; all of them write this renderer's open region.
    #[must_use]
    pub fn sink(&self) -> ExtractSink {
        ExtractSink::new(Arc::clone(&self.staging))
    }

    /// The writer of the frame's remote batch, with the batch opened. The caller makes
    /// it after the frame's `Client` pass has ended and drops it before
    /// [`prepare`](Self::prepare), which the borrow holds it to. The batch takes no count
    /// of the open word, so a writer passed to `mem::forget` leaves the renderer
    /// preparable: its batch has no end note and is left out whole, its rows counted in
    /// [`FrameStats::remote_rows`] alone (`README.md`, "Slots").
    pub fn remote(&mut self) -> RemoteWriter<'_> {
        RemoteWriter::new(&self.staging)
    }

    /// Registers a provider. Its passes are declared in every frame from the next
    /// [`declare`](Self::declare) on, after the renderer's own and after those of the
    /// providers registered before it. Milestone 2 registers none.
    pub fn add_feature(&mut self, feature: Box<dyn RenderFeature>) {
        self.features.push(feature);
    }

    /// The first provider registered whose type is `T`, or `None` where none is: what a
    /// report reads of a provider, its memory by pool among it. Providers are looked at
    /// in registration order; a second of one type is declared as any provider is and is
    /// never returned here.
    #[must_use]
    pub fn feature<T: RenderFeature>(&self) -> Option<&T> {
        self.features.iter().find_map(|feature| {
            let any: &dyn Any = &**feature;
            any.downcast_ref()
        })
    }

    /// [`feature`](Self::feature), to change it: how the binary that registered a
    /// provider calls what the provider adds to the trait, a region's arrival at it and
    /// the end of a frame among them, with nothing shared between the two.
    ///
    /// The borrow is the renderer's own, so the call is the render side's job's, as
    /// [`add_feature`](Self::add_feature) is, and none is made while a declared frame's
    /// recorders still borrow the renderer (`README.md`, "Features").
    #[must_use]
    pub fn feature_mut<T: RenderFeature>(&mut self) -> Option<&mut T> {
        self.features.iter_mut().find_map(|feature| {
            let any: &mut dyn Any = &mut **feature;
            any.downcast_mut()
        })
    }

    /// Opens a free region to the writers, or says which point frees one.
    ///
    /// A region is free when it was never sealed, or when the point its frame was
    /// [`submitted`](Self::submitted) with is reached, which the call learns by reading
    /// the timeline's value and never by waiting. With a region already open it returns
    /// [`Opened::Ready`] and changes nothing. The caller makes it before the writers of a
    /// frame run, so that the region a pass writes is free before the pass begins
    /// (`crates/present-api/README.md`, "What a pass gives the sink"), and waits for the
    /// point of an [`Opened::Wait`] outside any pass it measures. It may come any time
    /// after the frame's [`prepare`](Self::prepare), the frame ended or not.
    ///
    /// # Errors
    ///
    /// What `Device::timeline_value` returns.
    pub fn open(&mut self) -> Result<Opened> {
        if self.regions.iter().any(|region| region.state == RegionState::Open) {
            return Ok(Opened::Ready);
        }
        let mut reached = Vec::new();
        for (index, region) in (0..).zip(&mut self.regions) {
            if let RegionState::Held { point, order } = region.state
                && self.device.timeline_value(point.timeline)? >= point.value
            {
                region.state = RegionState::Free;
                // Every frame of the renderer is submitted to one queue in order.
                self.completed = self.completed.max(region.frame);
                reached.push((order, index));
            }
        }
        if let Some(scene) = &mut self.scene {
            scene.open(&*self.device, self.completed)?;
            // In the order the frames were submitted in.
            reached.sort_unstable();
            for (_, index) in reached {
                scene.read_report(&*self.device, index)?;
            }
        }
        if let Some(index) = self.regions.iter().position(|r| r.state == RegionState::Free) {
            self.generation = next_generation(self.generation);
            self.regions[index].state = RegionState::Open;
            // Below `REGIONS_MAX`, which `new` holds the ring to.
            let region = index as u32;
            self.staging.open(Use { region, generation: self.generation });
            return Ok(Opened::Ready);
        }
        let oldest = self
            .regions
            .iter()
            .filter_map(|region| match region.state {
                RegionState::Held { point, order } => Some((order, point)),
                _ => None,
            })
            .min_by_key(|&(order, _)| order);
        Ok(oldest.map_or(Opened::Unsubmitted, |(_, point)| Opened::Wait(point)))
    }

    /// Seals the open region and builds the frame's batch from what the writers left in
    /// it: applies each pass's frees and rows to the slot table, kind by kind in the order
    /// of `WorldKind`'s variants and in the order they began within a kind, and then the
    /// region's last remote batch, where it is whole, no note of a `Client` pass lies after
    /// its opening and the `Client` kind is not lost; writes the batch's entries and the
    /// draw's arguments to the region's buffers, and flushes what the frame's submit will
    /// read. After it no region is open until the next [`open`](Self::open), and the frame
    /// is not declared (`README.md`, "Slots").
    ///
    /// # Errors
    ///
    /// `ErrorKind::InvalidData` when no region is open, when a sink's pass is open, or
    /// when the frame prepared before this one has not been ended by
    /// [`submitted`](Self::submitted) or [`torn`](Self::torn): nothing is sealed and
    /// nothing changes. What the device returns for a write or a flush, after which the
    /// frame is ended with [`torn`](Self::torn).
    pub fn prepare(&mut self) -> Result<FrameStats> {
        if self.frame.is_some() {
            return Err(invalid("the frame prepared before this one is not ended"));
        }
        let sealed = self.staging.seal().map_err(|why| match why {
            Unsealed::NotOpen => invalid("no region is open"),
            Unsealed::PassOpen => invalid("a sink's pass is open"),
        })?;
        let at = sealed.at.region;
        self.regions[at as usize].state = RegionState::Sealed;
        *self.declared.get_mut() = 0;
        self.frame = Some(Prepared { region: at, uploaded: false, latched: false });
        self.prepared += 1;
        self.regions[at as usize].frame = self.prepared;
        if let Some(lighting) = &mut self.lighting
            && let Err(error) = lighting.seal(&*self.device, at)
        {
            // The scene has not taken the sealed frame's palettes, and a later `open`
            // gives the next frame's to the same list.
            if let Some(scene) = &mut self.scene {
                scene.drop_given();
            }
            return Err(error);
        }
        let built = self.builder.build(
            &mut self.slots,
            self.staging.entries(&sealed),
            &sealed.counts,
            &mut self.entries,
            &mut self.dispatches,
        );
        let saturate = |count: u64| u32::try_from(count).unwrap_or(u32::MAX);
        let stats = FrameStats {
            pass_rows: saturate(built.pass_rows),
            remote_rows: saturate(built.remote_rows),
            dropped: saturate(sealed.counts.dropped),
            duplicates: saturate(built.duplicates),
            unplaced: saturate(built.unplaced),
            allocated: saturate(built.allocated),
            freed: saturate(built.freed),
            entries: saturate(self.entries.len() as u64),
            live: self.slots.live(),
            lost: built.lost,
            dropped_by_kind: sealed.counts.dropped_by_kind.map(saturate),
            unplaced_by_kind: built.unplaced_by_kind.map(saturate),
        };
        if stats.dropped != 0 || stats.unplaced != 0 || stats.any_lost() {
            tracing::debug!(
                target: LOG_TARGET,
                dropped = stats.dropped,
                unplaced = stats.unplaced,
                lost = stats.lost,
                "a frame's region dropped or left out rows, or lost a kind"
            );
        }
        self.dynamic.peak = self.dynamic.peak.max(u64::from(stats.live));
        self.dynamic.refused += u64::from(stats.unplaced);
        if let Some(scene) = &mut self.scene {
            scene.prepare(&*self.device, &self.slots, &self.entries)?;
        }
        self.upload(at, sealed.len)?;
        if let Some(frame) = &mut self.frame {
            frame.uploaded = true;
        }
        Ok(stats)
    }

    /// Writes the batch's entries and the draw's arguments to region `at`, and flushes them
    /// and the region's first `rows` rows.
    fn upload(&self, at: u32, rows: u32) -> Result<()> {
        let region = &self.regions[at as usize];
        let device = &*self.device;
        if !self.entries.is_empty() {
            let len = self.entries.len() as u64 * u64::from(ScatterEntry::BYTES);
            let mut fill = |bytes: &mut [u8]| {
                let (chunks, _) = bytes.as_chunks_mut::<{ ScatterEntry::BYTES as usize }>();
                for (out, entry) in chunks.iter_mut().zip(&self.entries) {
                    *out = entry.to_bytes();
                }
            };
            device.write_buffer(region.entries, 0, len, &mut fill)?;
            device.flush_buffer(region.entries, 0, len)?;
        }
        // With a block held, every line to the end of its run: the dynamic ones and the
        // static ones (`README.md`, "A frame with a scene").
        let statics = self.scene.as_ref().map_or(0, |scene| scene.static_extent());
        let instance_count =
            if statics > 0 { self.slots.capacity() + statics } else { self.slots.extent() };
        let args = IndexedIndirectArgs {
            index_count: 3,
            instance_count,
            first_index: 0,
            base_vertex: 0,
            first_instance: 0,
        }
        .to_bytes();
        let len = u64::from(IndexedIndirectArgs::BYTES);
        device.write_buffer(region.args, 0, len, &mut |bytes| bytes.copy_from_slice(&args))?;
        device.flush_buffer(region.args, 0, len)?;
        if rows != 0 {
            let len = u64::from(rows) * u64::from(StagingRow::BYTES);
            device.flush_buffer(self.staging.buffer(at), 0, len)?;
        }
        if let Some(scene) = &self.scene {
            scene.upload(device, at)?;
        }
        Ok(())
    }

    /// The slot table, as the last [`prepare`](Self::prepare) left it.
    #[must_use]
    pub fn slots(&self) -> &SlotTable {
        &self.slots
    }

    /// The batch of the frame last prepared: empty before the first, and after
    /// [`torn`](Self::torn).
    #[must_use]
    pub fn batch(&self) -> ScatterBatch<'_> {
        ScatterBatch::new(&self.entries, &self.dispatches)
    }

    /// Declares the prepared frame's passes into `frame`: the scatter, where the batch
    /// has an entry, then the triangle pass, which clears the target and draws only
    /// where `SlotTable::extent` is above zero, then each provider's passes in
    /// registration order. The caller imported `view.target` and may declare passes of
    /// its own before and after (`README.md`, "The scatter" and "The triangle pass").
    ///
    /// The recorders borrow the renderer for `'f`, which ends when the frame is
    /// recorded, so nothing changes the renderer between this call and the end of
    /// `RenderGraph::record` but this call's own store: once its arguments are checked,
    /// it stores `view.extent` in the renderer's declared word with one compare-exchange
    /// from zero, which is also the mark that the frame is declared, and only then adds
    /// its passes. So a prepared frame is declared once, and of two calls at once exactly
    /// one succeeds (`README.md`, "Concurrency").
    ///
    /// # Errors
    ///
    /// `ErrorKind::InvalidData` when no frame is prepared, when the prepared frame was
    /// already declared, for a renderer made without shaders or with a scene made without
    /// its shaders, and for a `view.extent`
    /// with a side of zero or beyond the device's `Capabilities::viewport_extent`.
    /// `frame` and the declared word are then as they were.
    pub fn declare<'f>(
        &'f self,
        frame: &mut FrameDecl<'f>,
        view: &FrameView,
    ) -> Result<DeclaredFrame> {
        let Some(prepared) = self.frame else { return Err(invalid("no frame is prepared")) };
        if !prepared.uploaded {
            return Err(invalid(
                "the prepared frame's `prepare` failed, so it is ended with `torn`",
            ));
        }
        let Some(pipelines) = self.pipelines else {
            return Err(invalid("a renderer made without shaders declares nothing"));
        };
        let scene = self.scene.as_deref();
        let stages = match scene.map(|scene| scene.objects.stages) {
            Some(None) => {
                return Err(invalid(
                    "a renderer made without the scene's shaders declares nothing",
                ));
            }
            Some(stages) => stages,
            None => None,
        };
        let [width, height] = self.device.capabilities().viewport_extent;
        let extent = view.extent;
        if extent.width == 0 || extent.height == 0 || extent.width > width || extent.height > height
        {
            return Err(invalid("the frame's extent has a side of zero or beyond the viewport's"));
        }
        let word = u64::from(extent.width) << 32 | u64::from(extent.height);
        if self.declared.compare_exchange(0, word, Ordering::Relaxed, Ordering::Relaxed).is_err() {
            return Err(invalid("the prepared frame is already declared"));
        }
        self.fraction.store(view.fraction.to_bits(), Ordering::Relaxed);

        let region = &self.regions[prepared.region as usize];
        let mut import =
            |label, buffer, initial, last| import_buffer(frame, label, buffer, initial, last);
        use BufferState::{CopySource, Index, Indirect, ShaderRead, Undefined};
        // With a scene, every buffer is imported in every frame, from `Undefined`, which
        // keeps its bytes: one plan from the first frame on (`README.md`, "A frame with a
        // scene").
        let initial = if self.fresh || scene.is_some() { Undefined } else { ShaderRead };
        let places = import("cheddar::places", self.streams.places, initial, ShaderRead);
        let turns = import("cheddar::turns", self.streams.turns, initial, ShaderRead);
        let bases = import("cheddar::bases", self.streams.bases, initial, ShaderRead);
        let camera = import("cheddar::camera", region.camera, Undefined, ShaderRead);
        let scattered = scene.is_some() || !self.entries.is_empty();
        let reads_rows = scene.is_some()
            || self.entries.iter().any(|entry| entry.flags & ScatterEntry::FREE == 0);
        let entries =
            scattered.then(|| import("cheddar::entries", region.entries, Undefined, ShaderRead));
        let rows = reads_rows.then(|| {
            import("cheddar::rows", self.staging.buffer(prepared.region), Undefined, ShaderRead)
        });
        // A frame with a G-buffer draws in the geometry pass, and has no triangle pass.
        let triangle_pass = self.g_buffer.is_none();
        let drawn = (triangle_pass && (scene.is_some() || self.slots.extent() > 0)).then(|| {
            let vertices = import("cheddar::vertices", self.vertices, Undefined, ShaderRead);
            let indices = import("cheddar::indices", self.indices, Undefined, Index);
            let args = import("cheddar::args", region.args, Undefined, Indirect);
            (vertices, indices, args)
        });
        let imported = scene.map(|scene| {
            let buffers = scene.regions_buffers[prepared.region as usize];
            let tags = import("cheddar::tags", buffers.tags, Undefined, ShaderRead);
            let arrival = import("cheddar::arrival", buffers.arrival, Undefined, CopySource);
            let [meshes, clusters, vertices, indices, skins, materials] = scene.objects.tables;
            let tables = [
                import("cheddar::meshes", meshes, Undefined, ShaderRead),
                import("cheddar::clusters", clusters, Undefined, ShaderRead),
                import("cheddar::vertex-pool", vertices, Undefined, ShaderRead),
                import("cheddar::index-pool", indices, Undefined, ShaderRead),
                import("cheddar::skins", skins, Undefined, ShaderRead),
                import("cheddar::materials", materials, Undefined, ShaderRead),
            ];
            let skinned = import("cheddar::skinned", scene.objects.skinned, Undefined, ShaderRead);
            let pack = scene.pack.as_ref().expect("a prepared frame of a scene has its pack");
            (scene, pack, tags, arrival, tables, skinned)
        });
        // The region's palettes, in every frame of a renderer with the pre-pass's stage.
        let palettes = imported.and_then(|(scene, ..)| {
            scene.objects.skin?;
            let buffer = scene.regions_buffers[prepared.region as usize].palettes;
            Some(import("cheddar::palettes", buffer, Undefined, ShaderRead))
        });
        let lanes = imported.map(|(scene, pack, ..)| lanes(frame, scene, pack));
        let depth = frame.transient_image(&TransientImage {
            label: "cheddar::depth",
            format: DEPTH,
            extent,
            mips: 1,
            layers: 1,
        });

        let read = |buffer| BufferUse { buffer, access: BufferAccess::Read };
        let pack = imported.map(|(_, pack, ..)| pack);
        let tags = imported.map(|(_, _, tags, ..)| tags);
        let scatter = entries.map(|entries| {
            let write = |buffer| BufferUse { buffer, access: BufferAccess::Write };
            let mut buffers = vec![read(entries), write(places), write(turns), write(bases)];
            buffers.extend(rows.map(read));
            buffers.extend(tags.map(read));
            let pass = ComputePassDecl {
                label: "cheddar::scatter",
                sampled: &[],
                buffers: &buffers,
                slots: &[],
            };
            let dispatches = &self.dispatches;
            let per = self.per_dispatch;
            frame.compute_pass(&pass, move |recorder| {
                // The vacate over every slot first, so a placement is made over it.
                let first = pack.is_some_and(|pack| pack.first);
                if let (Some(pack), Some([_, vacate]), true) = (pack, stages, first) {
                    recorder.bind_pipeline(vacate);
                    vacate_runs(recorder, places, per, &pack.vacates[..1]);
                }
                if !dispatches.is_empty() {
                    recorder.bind_pipeline(pipelines.scatter);
                }
                for range in dispatches {
                    recorder.push_address(0, places, 0);
                    recorder.push_address(8, turns, 0);
                    recorder.push_address(16, bases, 0);
                    match rows {
                        Some(rows) => recorder.push_address(24, rows, 0),
                        None => recorder.push_bytes(24, &[0; 8]),
                    }
                    let first = u64::from(range.first) * u64::from(ScatterEntry::BYTES);
                    recorder.push_address(32, entries, first);
                    let mut tail = [0; 8];
                    tail[..4].copy_from_slice(&range.count.to_le_bytes());
                    recorder.push_bytes(40, &tail);
                    recorder.dispatch([range.count.div_ceil(SCATTER_GROUP), 1, 1]);
                }
                let (Some(pack), Some([tag, vacate]), Some(tags)) = (pack, stages, tags) else {
                    return;
                };
                if !pack.tags.is_empty() {
                    recorder.bind_pipeline(tag);
                    tag_runs(recorder, places, tags, per, &pack.tags);
                }
                let released = &pack.vacates[usize::from(first)..];
                if !released.is_empty() {
                    recorder.bind_pipeline(vacate);
                    vacate_runs(recorder, places, per, released);
                }
            })
        });
        let arrivals =
            imported.zip(lanes).map(|((scene, pack, _, arrival, tables, skinned), lanes)| {
                let [meshes, clusters, vertices, indices, skins, materials] = tables;
                let mut destinations =
                    vec![meshes, clusters, vertices, indices, skins, materials, places, turns];
                // The geometry pass names the pre-pass's output in every frame, where no
                // pre-pass may run to write it: the seed is its first write ("Nothing is read
                // undefined").
                if !triangle_pass {
                    destinations.push(skinned);
                }
                let mut copies = Vec::new();
                for (at, &destination) in destinations.iter().enumerate() {
                    let mut regions = pack.copies.get(at).cloned().unwrap_or_default();
                    let seeded = at < Table::SEEDED || at == Table::COUNT;
                    // The seed: four zero bytes from past what the frame packs.
                    if pack.first && seeded && regions.is_empty() {
                        let source_offset = u64::from(scene.arrival_bytes());
                        regions.push(BufferCopy { source_offset, destination_offset: 0, size: 4 });
                    }
                    if !regions.is_empty() {
                        copies.push((destination, regions));
                    }
                }
                let images: Vec<ImageId> = lanes.iter().map(|&(lane, _)| lane).collect();
                let pass = CopyPassDecl {
                    label: "cheddar::arrivals",
                    image_sources: &[],
                    image_destinations: &images,
                    buffer_sources: &[arrival],
                    buffer_destinations: &destinations,
                };
                frame.copy_pass(&pass, move |recorder| {
                    for (destination, regions) in &copies {
                        recorder.copy_buffer(arrival, *destination, regions);
                    }
                    for &(lane, regions) in &lanes {
                        if !regions.is_empty() {
                            recorder.copy_buffer_to_image(arrival, lane, regions);
                        }
                    }
                })
            });

        // The pre-pass, between the arrivals, which write its inputs, and every pass that
        // reads its output. Its dispatches write disjoint ranges, so none needs to wait for
        // another; the RHI orders them all the same (`lactose-rhi-api`'s README, "States").
        let skin =
            imported.zip(palettes).and_then(|((scene, pack, _, _, tables, skinned), palettes)| {
                let stage = scene.objects.skin?;
                let [_, _, vertices, _, skins, _] = tables;
                let write = BufferUse { buffer: skinned, access: BufferAccess::Write };
                let buffers = [read(vertices), read(skins), read(palettes), write];
                let pass = ComputePassDecl {
                    label: "cheddar::skin",
                    sampled: &[],
                    buffers: &buffers,
                    slots: &[],
                };
                let groups = (self.per_dispatch / SCATTER_GROUP).min(u32::MAX / SKIN_GROUP);
                let per = groups * SKIN_GROUP;
                let buffers = SkinBuffers { vertices, skins, palettes, skinned };
                Some(frame.compute_pass(&pass, move |recorder| {
                    if !pack.skins.is_empty() {
                        recorder.bind_pipeline(stage);
                        skin_runs(recorder, buffers, per, &pack.skins);
                    }
                }))
            });

        let groups = self.per_dispatch / SCATTER_GROUP;
        let culled = imported.and_then(|(scene, _, _, _, tables, _)| {
            let objects = scene.objects.cull?;
            let stages = scene.objects.cull_stages?;
            let report = scene.regions_buffers[prepared.region as usize].report?;
            let [meshes, clusters, _, indices, ..] = tables;
            let inputs = CullInputs { camera, places, meshes, clusters, indices };
            let dynamic = (0, self.slots.extent());
            let statics = (self.slots.capacity(), scene.static_extent());
            let runs = [dynamic, statics];
            let work =
                CullWork { stages, runs, groups, fraction: view.fraction, capacity: scene.entries };
            Some((cull::declare(frame, objects, inputs, work), report))
        });
        let cull;

        let mut feature_view = FeatureView::new(view.target, depth, camera, extent);
        let mut g_buffer_frame = None;
        let triangles = if let Some(objects) = &self.g_buffer {
            let (scene, _, _, _, tables, skinned) =
                imported.expect("a renderer with a G-buffer has a scene");
            let (passes, report) = culled.expect("a renderer with a G-buffer has the cull");
            let targets = gbuffer::transients(frame, extent, objects.lit);
            feature_view = feature_view.with_g_buffer(targets);
            let mut draws = GeometryDraws::new();
            for feature in &self.features {
                feature.geometry(frame, &feature_view, &mut draws);
            }
            let [_, clusters, vertices, _, _, materials] = tables;
            let inputs = GeometryInputs {
                view: feature_view,
                entries: passes.entries,
                places,
                turns,
                vertices,
                skinned,
                clusters,
                materials,
                compacted: passes.compacted,
                arguments: passes.arguments,
                drawn: scene.drawn_pipelines(),
                fraction: view.fraction,
            };
            let slots = scene.listed_slots(region.frame);
            let lighting = self.lighting.as_ref().map(|objects| {
                let at = prepared.region as usize;
                let buffer = objects.buffers[at];
                let lights = import_buffer(frame, "cheddar::lights", buffer, Undefined, ShaderRead);
                let bins =
                    import_buffer(frame, "cheddar::bins", objects.bins, Undefined, ShaderRead);
                let buffers = [camera, lights, bins, passes.counters];
                let bin = gbuffer::declare_bin(frame, objects.bin, buffers);
                (LightingDraw { pipeline: objects.lighting, lights, bins }, bin)
            });
            // After the binning, which adds to the counters the report copies.
            cull = Some(cull::declare_report(frame, passes, report));
            let draw = lighting.map(|(draw, _)| draw);
            let geometry =
                gbuffer::declare_geometry(frame, inputs, objects.pipelines, slots, draws, draw);
            let lighting = lighting.map(|(LightingDraw { lights, bins, .. }, bin)| LightingFrame {
                lights,
                bins,
                bin,
            });
            g_buffer_frame = Some(GBufferFrame { targets, geometry, lighting });
            geometry
        } else {
            cull = culled.map(|(passes, report)| cull::declare_report(frame, passes, report));
            let mut buffers = Vec::new();
            match drawn {
                Some((vertices, indices, args)) => buffers.extend([
                    read(places),
                    read(turns),
                    read(camera),
                    read(vertices),
                    BufferUse { buffer: indices, access: BufferAccess::Index },
                    BufferUse { buffer: args, access: BufferAccess::Indirect },
                ]),
                None if scatter.is_some() => buffers.extend([read(places), read(turns)]),
                None => {}
            }
            let colour = [ColourUse {
                image: view.target,
                mip: 0,
                layer: 0,
                load: Load::Clear(CLEAR),
                local_read: false,
            }];
            let pass = RenderPassDecl {
                label: "cheddar::triangles",
                colour: &colour,
                depth: Some(DepthUse { image: depth, mip: 0, layer: 0, load: Load::Clear(1.0) }),
                sampled: &[],
                buffers: &buffers,
                slots: &[],
            };
            let fraction = view.fraction;
            frame.render_pass(&pass, move |recorder| {
                recorder.set_viewport(Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: extent.width as f32,
                    height: extent.height as f32,
                    near: 0.0,
                    far: 1.0,
                });
                recorder.set_scissor(Rect { x: 0, y: 0, extent });
                let Some((vertices, indices, args)) = drawn else { return };
                recorder.bind_pipeline(pipelines.triangles);
                recorder.bind_index_buffer(indices, 0);
                recorder.push_address(0, places, 0);
                recorder.push_address(8, turns, 0);
                recorder.push_address(16, camera, 0);
                recorder.push_address(24, vertices, 0);
                let mut tail = [0; 8];
                tail[..4].copy_from_slice(&fraction.to_le_bytes());
                recorder.push_bytes(32, &tail);
                recorder.draw_indexed_indirect(args, 0, 1, IndexedIndirectArgs::BYTES);
            })
        };

        for feature in &self.features {
            feature.declare(frame, &feature_view);
        }
        let scene = imported.zip(arrivals).map(|((_, _, _, _, tables, skinned), arrivals)| {
            let [meshes, clusters, vertices, indices, skins, materials] = tables;
            SceneFrame {
                meshes,
                clusters,
                vertices,
                indices,
                skins,
                materials,
                skinned,
                arrivals,
                skin,
                cull,
                g_buffer: g_buffer_frame,
            }
        });
        Ok(DeclaredFrame { places, turns, bases, camera, depth, scatter, triangles, scene })
    }

    /// The late latch (architecture section 5.3): reads `latch.input` once, computes
    /// [`CameraData::orbit`](crate::CameraData::orbit) from the pivot, the yaw and pitch
    /// it read, the boom, the projection and the extent the frame was declared with,
    /// writes it to the frame's camera buffer and flushes it. It writes that one buffer
    /// and nothing else. It takes no lock but the device backend's on its records and
    /// waits for no device and no signal; its one loop is `LatestSample::read`'s, which
    /// retries only while a publish is in flight. The
    /// caller makes it after `RenderGraph::record` has returned and immediately before
    /// `RenderGraph::submit`; nothing recorded depends on the camera's bytes.
    ///
    /// # Errors
    ///
    /// `ErrorKind::InvalidData` when no frame is prepared, when the prepared frame was not
    /// declared, so that it has no extent, and when it was already latched; what the
    /// device returns for the write or the flush. After an error the frame is not
    /// submitted, and is ended with [`torn`](Self::torn).
    pub fn latch(&mut self, latch: &CameraLatch<'_>) -> Result<LatchedCamera> {
        let Some(prepared) = self.frame else { return Err(invalid("no frame is prepared")) };
        let word = *self.declared.get_mut();
        if word == 0 {
            return Err(invalid("the prepared frame was not declared, so it has no extent"));
        }
        if prepared.latched {
            return Err(invalid("the prepared frame was already latched"));
        }
        // The declared word's halves: the width above, the height below.
        let extent = Extent { width: (word >> 32) as u32, height: word as u32 };
        let sample = latch.input.read();
        let (pivot, boom, projection) = (latch.pivot, latch.boom, latch.projection);
        let (data, bytes) = match &self.scene {
            // The camera, and of the same sample what the cull needs.
            Some(scene) => {
                let (yaw, pitch, range) = (sample.yaw, sample.pitch, scene.range);
                let view = ViewData::orbit(pivot, yaw, pitch, boom, projection, extent, range);
                let mut bytes = view.to_bytes().to_vec();
                if let Some(objects) = &mut self.g_buffer {
                    let now = f32::from_bits(*self.fraction.get_mut());
                    bytes.extend_from_slice(&objects.motion(view.camera, now).to_bytes());
                    objects.latched = Some((view.camera, now));
                }
                (view.camera, bytes)
            }
            None => {
                let data =
                    CameraData::orbit(pivot, sample.yaw, sample.pitch, boom, projection, extent);
                (data, data.to_bytes().to_vec())
            }
        };
        let camera = self.regions[prepared.region as usize].camera;
        let len = bytes.len() as u64;
        self.device.write_buffer(camera, 0, len, &mut |out| out.copy_from_slice(&bytes))?;
        self.device.flush_buffer(camera, 0, len)?;
        if let Some(frame) = &mut self.frame {
            frame.latched = true;
        }
        Ok(LatchedCamera { data, yaw: sample.yaw, pitch: sample.pitch })
    }

    /// Ends the prepared frame: `RenderGraph::submit` returned `point` for it, or, in a
    /// cost test that declares nothing, a submit of the caller's signals it. The frame's
    /// region, and any region a torn frame before it left held, is free once `point` is
    /// reached. `point` is one whose reaching means every submit made before it that
    /// read a region has completed, as a frame point of the graph is
    /// (`crates/render-graph/README.md`, "Submission").
    ///
    /// With no frame prepared it gives `point` to the regions torn frames left held and
    /// does nothing else: the way out of [`Opened::Unsubmitted`].
    ///
    /// A frame that was prepared and not declared never ran its batch. On a renderer
    /// made with shaders the call then ends it as [`torn`](Self::torn) does, but for the
    /// region, which is free at `point`; on one made without, the streams are
    /// read by nothing and the slot table stands.
    pub fn submitted(&mut self, point: TimelinePoint) {
        self.submitted += 1;
        let held = RegionState::Held { point, order: self.submitted };
        for region in &mut self.regions {
            if region.state == RegionState::Torn {
                region.state = held;
            }
        }
        let Some(frame) = self.frame.take() else { return };
        self.regions[frame.region as usize].state = held;
        let declared = core::mem::take(self.declared.get_mut()) != 0;
        if let Some(scene) = &mut self.scene {
            if declared {
                scene.carried();
                scene.cull_submitted(frame.region);
            } else {
                scene.torn();
            }
        }
        if let Some(objects) = &mut self.g_buffer {
            // A frame declared and not latched leaves nothing for the next one's motion.
            objects.kept = objects.latched.take().filter(|_| declared);
        }
        if declared {
            self.fresh = false;
        } else if self.pipelines.is_some() {
            // The batch never ran, so nothing the streams hold is the table's.
            self.forget();
        }
    }

    /// What [`torn`](Self::torn) does but for the region: every slot freed, every base
    /// and tick forgotten, the batch emptied, the next batch's first run freeing every
    /// record a slot was ever given, and the next frame's import of the streams
    /// from `Undefined`.
    fn forget(&mut self) {
        let held: Vec<u32> = self.slots.iter().map(|(slot, _)| slot.index()).collect();
        for slot in held {
            self.slots.release(slot);
        }
        self.builder.torn();
        self.entries.clear();
        self.dispatches.clear();
        self.fresh = true;
        if let Some(scene) = &mut self.scene {
            scene.forget();
        }
        if let Some(objects) = &mut self.g_buffer {
            objects.kept = None;
            objects.latched = None;
        }
    }

    /// Ends the prepared frame as torn: it was not submitted, or its submit returned an
    /// error (`crates/render-graph/README.md`, "Submission"), or the frame was given up
    /// after [`prepare`](Self::prepare).
    ///
    /// Nothing the streams hold is relied on again: every slot is freed, every
    /// base and the tick of every kind's last pass are forgotten, the batch is emptied,
    /// and the batch of the next frame prepared begins by freeing every record a slot
    /// was ever given, so that none the torn frame left is drawn, and the next frame
    /// declared imports the streams from `Undefined` (`README.md`, "Errors and
    /// drops"). The instances come back as extract writes them, which the caller
    /// brings about with `ExtractState::set_sink` for every world shown, since a pass
    /// after it is full; the remote batch writes every remote instance each frame
    /// without being asked. The frame's region stays held until the point of the next
    /// [`submitted`](Self::submitted), because a submit of the torn frame may still read
    /// it. Does nothing when no frame is prepared.
    pub fn torn(&mut self) {
        let Some(frame) = self.frame.take() else { return };
        self.regions[frame.region as usize].state = RegionState::Torn;
        *self.declared.get_mut() = 0;
        if let Some(scene) = &mut self.scene {
            scene.torn();
        }
        self.forget();
    }
}

impl Drop for Renderer {
    /// Destroys what the renderer made, and waits for nothing: it is dropped after the
    /// `RenderGraph` whose frames used its buffers, whose drop has waited for every submit
    /// it made (`README.md`, "Errors and drops"). The device refuses a destroy under a
    /// submit that is still pending, as under a frame dropped in another order or while
    /// unwinding. Such an error is logged under [`LOG_TARGET`] and the object is leaked.
    fn drop(&mut self) {
        let device = &*self.device;
        let Streams { places, turns, bases } = self.streams;
        let mut buffers = vec![places, turns, bases, self.vertices, self.indices];
        for (index, region) in (0..).zip(&self.regions) {
            let rows = self.staging.buffer(index);
            buffers.extend([rows, region.entries, region.args, region.camera]);
        }
        if let Some(lighting) = &self.lighting {
            buffers.extend(&lighting.buffers);
            buffers.push(lighting.bins);
        }
        let mut images = Vec::new();
        let mut computes = Vec::new();
        let mut samplers = Vec::new();
        if let Some(scene) = &self.scene {
            // A slot is cleared before its image is destroyed, which the device refuses
            // while a slot names it.
            for slot in scene.written_slots() {
                if let Err(error) = device.clear_heap_slot(HeapSlot(slot)) {
                    log("a heap slot's clear", &error);
                }
            }
            let objects = &scene.objects;
            buffers.extend(objects.tables);
            buffers.push(objects.skinned);
            if let Some(cull) = objects.cull {
                let outputs = [cull.counters, cull.entries, cull.arguments, cull.compacted];
                buffers.extend(outputs);
                buffers.push(cull.ranges);
            }
            for region in &scene.regions_buffers {
                buffers.extend([region.arrival, region.tags, region.palettes]);
                buffers.extend(region.report);
            }
            images = scene.images();
            computes.extend(objects.stages.into_iter().flatten());
            computes.extend(objects.skin);
            computes.extend(objects.cull_stages.into_iter().flatten());
            samplers.extend(objects.samplers.iter().map(|&(_, index)| index));
        }
        for buffer in buffers {
            if let Err(error) = device.destroy_buffer(buffer) {
                log("a buffer's destroy", &error);
            }
        }
        for image in images {
            if let Err(error) = device.destroy_image(image) {
                log("an image's destroy", &error);
            }
        }
        if let Some(pipelines) = self.pipelines {
            computes.push(pipelines.scatter);
            if let Err(error) = device.destroy_graphics_pipeline(pipelines.triangles) {
                log("the triangle pipeline's destroy", &error);
            }
        }
        let mut graphics: Vec<_> =
            self.g_buffer.iter().flat_map(|objects| objects.pipelines).collect();
        if let Some(lighting) = &self.lighting {
            graphics.extend(lighting.depth_only);
            graphics.extend(lighting.forward);
            graphics.push(lighting.lighting);
            computes.push(lighting.bin);
        }
        for pipeline in graphics {
            if let Err(error) = device.destroy_graphics_pipeline(pipeline) {
                log("a G-buffer pipeline's destroy", &error);
            }
        }
        for pipeline in computes {
            if let Err(error) = device.destroy_compute_pipeline(pipeline) {
                log("a compute pipeline's destroy", &error);
            }
        }
        for sampler in samplers {
            if let Err(error) = device.destroy_sampler(sampler) {
                log("a sampler's destroy", &error);
            }
        }
    }
}

fn log(what: &str, error: &Error) {
    tracing::warn!(target: LOG_TARGET, "{what} failed: {error}");
}

/// The vacate dispatches of `runs`, `(first, length)` in slots, each split at `per`
/// slots: a push block of `VACATE_PUSH_BYTES`.
fn vacate_runs(
    recorder: &mut ComputeRecorder<'_>,
    places: BufferId,
    per: u32,
    runs: &[(u32, u32)],
) {
    for &(first, length) in runs {
        let mut at = 0;
        while at < length {
            let count = (length - at).min(per);
            recorder.push_address(0, places, 0);
            let mut tail = [0; 8];
            tail[..4].copy_from_slice(&(first + at).to_le_bytes());
            tail[4..].copy_from_slice(&count.to_le_bytes());
            recorder.push_bytes(8, &tail);
            recorder.dispatch([count.div_ceil(SCATTER_GROUP), 1, 1]);
            at += count;
        }
    }
}

/// The tag dispatches of a batch of `count` entries in `buffer`, each of at most `per`
/// entries: a push block of `TAG_PUSH_BYTES`.
fn tag_runs(
    recorder: &mut ComputeRecorder<'_>,
    places: BufferId,
    buffer: BufferId,
    per: u32,
    tags: &[TagEntry],
) {
    // At most the batch's bound, a `u32`.
    let count = tags.len() as u32;
    let mut at = 0;
    while at < count {
        let run = (count - at).min(per);
        recorder.push_address(0, places, 0);
        recorder.push_address(8, buffer, u64::from(at) * u64::from(TagEntry::BYTES));
        let mut tail = [0; 8];
        tail[..4].copy_from_slice(&run.to_le_bytes());
        recorder.push_bytes(16, &tail);
        recorder.dispatch([run.div_ceil(SCATTER_GROUP), 1, 1]);
        at += run;
    }
}

/// The buffers the pre-pass's push block names.
#[derive(Clone, Copy)]
struct SkinBuffers {
    vertices: BufferId,
    skins: BufferId,
    palettes: BufferId,
    skinned: BufferId,
}

/// The pre-pass's dispatches: one for each palette skinned, split at `per` vertices, each
/// part's firsts moved by the vertices before it: a push block of `SKIN_PUSH_BYTES`.
fn skin_runs(recorder: &mut ComputeRecorder<'_>, buffers: SkinBuffers, per: u32, runs: &[SkinRun]) {
    let SkinBuffers { vertices, skins, palettes, skinned } = buffers;
    for run in runs {
        let mut at = 0;
        while at < run.count {
            let count = (run.count - at).min(per);
            recorder.push_address(0, vertices, 0);
            recorder.push_address(8, skins, 0);
            recorder.push_address(16, palettes, 0);
            recorder.push_address(24, skinned, 0);
            let firsts = [run.vertex_first, run.skin_first, run.output_first].map(|f| f + at);
            let words = firsts.into_iter().chain([run.palette_first, count, 0]);
            let mut tail = [0; 24];
            let (chunks, _) = tail.as_chunks_mut::<4>();
            for (out, word) in chunks.iter_mut().zip(words) {
                *out = word.to_le_bytes();
            }
            recorder.push_bytes(32, &tail);
            recorder.dispatch([count.div_ceil(SKIN_GROUP), 1, 1]);
            at += count;
        }
    }
}

/// The arrivals pass's image destinations: `lanes` of each mip count from one, each the
/// image of a texture the frame carries, with its copies, or a scratch image that no copy
/// writes.
fn lanes<'f>(
    frame: &mut FrameDecl<'f>,
    scene: &'f Scene,
    pack: &'f Pack,
) -> Vec<(ImageId, &'f [BufferImageCopy])> {
    let mut lanes = Vec::with_capacity(LANE_MIPS as usize * scene.lanes as usize);
    for mips in 1..=LANE_MIPS {
        let mut carried = pack.images.iter().filter(|&&(_, of, _)| of == mips);
        for lane in 0..scene.lanes {
            let (image, copies) = match carried.next() {
                Some((image, _, copies)) => (*image, copies.as_slice()),
                None => {
                    let at = (mips as usize - 1) * scene.lanes as usize + lane as usize;
                    (scene.objects.scratch[at], &[][..])
                }
            };
            let id = frame.import_image(&ImageImport {
                label: "cheddar::texture-lane",
                image,
                mips,
                layers: 1,
                sharing: Sharing::Exclusive,
                initial: on_graphics(ImageState::Undefined),
                last: on_graphics(ImageState::SampledRead),
                handoff: None,
                ready: None,
            });
            lanes.push((id, copies));
        }
    }
    lanes
}

/// What `Renderer::make` has made so far, destroyed if it returns early. No submit has
/// used any of it, so the device refuses no destroy.
pub(crate) struct Made<'d> {
    pub(crate) device: &'d dyn Device,
    buffers: Vec<BufferHandle>,
    pub(crate) images: Vec<ImageHandle>,
    pub(crate) compute: Vec<ComputePipelineHandle>,
    pub(crate) graphics: Vec<GraphicsPipelineHandle>,
    pub(crate) samplers: Vec<SamplerIndex>,
    /// The bytes of the buffers made, by `MemoryClass`: `Device`, `Upload`, `Readback`.
    bytes: [u64; 3],
}

impl<'d> Made<'d> {
    fn new(device: &'d dyn Device) -> Self {
        Self {
            device,
            buffers: Vec::new(),
            images: Vec::new(),
            compute: Vec::new(),
            graphics: Vec::new(),
            samplers: Vec::new(),
            bytes: [0; 3],
        }
    }

    pub(crate) fn buffer(
        &mut self,
        label: &str,
        size: u64,
        usage: BufferUsage,
        memory: MemoryClass,
    ) -> Result<BufferHandle> {
        let desc = BufferDesc { label, size, usage, memory, sharing: Sharing::Exclusive };
        let buffer = self.device.create_buffer(&desc)?;
        self.buffers.push(buffer);
        let class = match memory {
            MemoryClass::Device => 0,
            MemoryClass::Upload => 1,
            MemoryClass::Readback => 2,
        };
        self.bytes[class] += size;
        Ok(buffer)
    }

    pub(crate) fn image(&mut self, desc: &ImageDesc<'_>) -> Result<ImageHandle> {
        let image = self.device.create_image(desc)?;
        self.images.push(image);
        Ok(image)
    }

    pub(crate) fn sampler(&mut self, desc: &SamplerDesc) -> Result<SamplerIndex> {
        let sampler = self.device.create_sampler(desc)?;
        self.samplers.push(sampler);
        Ok(sampler)
    }

    /// Writes `bytes` to the start of an `Upload` buffer and flushes them.
    pub(crate) fn fill(&self, buffer: BufferHandle, bytes: &[u8]) -> Result<()> {
        self.write(buffer, 0, bytes)
    }

    /// Writes `bytes` at `offset` of an `Upload` buffer and flushes them.
    pub(crate) fn write(&self, buffer: BufferHandle, offset: u64, bytes: &[u8]) -> Result<()> {
        let len = bytes.len() as u64;
        self.device.write_buffer(buffer, offset, len, &mut |out| out.copy_from_slice(bytes))?;
        self.device.flush_buffer(buffer, offset, len)
    }

    /// Keeps everything made, and gives the bytes of its buffers by class.
    fn keep(mut self) -> [u64; 3] {
        self.buffers.clear();
        self.images.clear();
        self.compute.clear();
        self.graphics.clear();
        self.samplers.clear();
        self.bytes
    }
}

impl Drop for Made<'_> {
    fn drop(&mut self) {
        let device = self.device;
        for &buffer in &self.buffers {
            let _ = device.destroy_buffer(buffer);
        }
        for &image in &self.images {
            let _ = device.destroy_image(image);
        }
        for &pipeline in &self.compute {
            let _ = device.destroy_compute_pipeline(pipeline);
        }
        for &pipeline in &self.graphics {
            let _ = device.destroy_graphics_pipeline(pipeline);
        }
        for &sampler in &self.samplers {
            let _ = device.destroy_sampler(sampler);
        }
    }
}

#[cfg(all(test, not(feature = "loom")))]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::arena::Ranges;

    #[test]
    fn the_batch_bound_is_refused_one_past_u32_max_and_accepted_at_it() {
        assert_eq!(batch_bound(u32::MAX - 2, 1).ok(), Some(u32::MAX));
        assert_eq!(batch_bound(1, u32::MAX / 2).ok(), Some(u32::MAX));
        for (instances, rows) in [(u32::MAX - 1, 1), (u32::MAX, 4), (2, u32::MAX / 2)] {
            let refused = batch_bound(instances, rows).expect_err("past `u32::MAX`");
            assert_eq!(refused.kind(), ErrorKind::InvalidData, "{instances} {rows}");
        }
    }

    use lactose_asset_api::{AssetId, AssetRef, AssetVersion, UntypedHandle};
    use lactose_rhi_api::{
        AddressMode, Capabilities, CookedShader, DeviceRequest, Filter, HEAP_SLOTS_DEFAULT,
        SAMPLERS_DEFAULT, ShaderStage, TimelineHandle,
    };

    use crate::cooked::{
        Material, MaterialTexture, Mesh, MeshCluster, MeshLevel, MeshPart, StaticBlock,
        StaticInstance, Texture, TextureFormat, TextureUse,
    };
    use crate::records::{Pipeline, SkinVertex, Vertex};
    use crate::scene::{HeapLayout, Pool, RegionArrival};
    use crate::shader::{
        SCATTER_PUSH_BYTES, SceneShaders, TAG_PUSH_BYTES, TRIANGLE_PUSH_BYTES, VACATE_PUSH_BYTES,
    };

    /// A cooked stage null takes, as the integration tests' `null_shader` makes it.
    fn null_stage(stage: ShaderStage, push_bytes: u32) -> CookedShader {
        use lactose_rhi_api::{ConstantSlot, ConstantType, ShaderTarget};
        let (constants, outputs, workgroup) = match stage {
            ShaderStage::Compute => (Vec::new(), 0, Some([SCATTER_GROUP, 1, 1])),
            ShaderStage::Vertex => (vec![ConstantSlot { id: 0, ty: ConstantType::Float }], 0, None),
            ShaderStage::Fragment => (Vec::new(), 1, None),
        };
        CookedShader {
            stage,
            target: ShaderTarget::SpirV,
            entry: "main".to_owned(),
            code: [0x0723_0203_u32, 0x0001_0000, 0, 1, 0]
                .iter()
                .flat_map(|word| word.to_le_bytes())
                .collect(),
            heap: None,
            constants,
            push_bytes,
            inputs: 0,
            outputs,
            workgroup,
            varyings: Vec::new(),
        }
    }

    /// A renderer with a scene on a null device, its pools those of `scene` after `edit`,
    /// and a timeline the host signals.
    fn scene_renderer(edit: impl FnOnce(&mut SceneDesc<'_>)) -> (Renderer, TimelineHandle) {
        struct Silent;
        impl lactose_rhi_api::MessageSink for Silent {
            fn message(&self, _: &lactose_rhi_api::Message<'_>) {}
        }
        let request = DeviceRequest {
            adapter: None,
            surface: None,
            heap_slots: HEAP_SLOTS_DEFAULT,
            samplers: SAMPLERS_DEFAULT,
            pipeline_cache: Vec::new(),
            messages: Arc::new(Silent),
        };
        let device: Arc<dyn Device> = Arc::new(
            lactose_rhi_null::NullDevice::new(request, Capabilities::LEAST).expect("a null"),
        );
        let scatter = null_stage(ShaderStage::Compute, SCATTER_PUSH_BYTES);
        let vertex = null_stage(ShaderStage::Vertex, TRIANGLE_PUSH_BYTES);
        let fragment = null_stage(ShaderStage::Fragment, 0);
        let tag = null_stage(ShaderStage::Compute, TAG_PUSH_BYTES);
        let vacate = null_stage(ShaderStage::Compute, VACATE_PUSH_BYTES);
        let shaders = Shaders {
            scatter: &scatter,
            vertex: &vertex,
            fragment: &fragment,
            target: lactose_rhi_api::Format::Rgba8Unorm,
        };
        let desc = RendererDesc { instances: 4, rows: 16, regions: 2, shaders: Some(shaders) };
        let mut triangles = [0; Pipeline::COUNT];
        triangles[0] = 64;
        let mut scene = SceneDesc {
            static_instances: 4,
            mesh_records: 8,
            clusters: 8,
            vertices: 64,
            index_bytes: 64,
            skin_vertices: 0,
            materials: 4,
            textures: 4,
            texture_bytes: 64,
            entries: 64,
            triangles,
            skinned_vertices: 0,
            palette_bones: 0,
            arrival_bytes: 4096,
            texture_lanes: 2,
            heap: HeapLayout { caller: 2, transients: 0 },
            shaders: Some(SceneShaders { tag: &tag, vacate: &vacate, skin: None, cull: None }),
        };
        edit(&mut scene);
        let timeline = device.create_timeline(0).expect("a timeline");
        (Renderer::with_scene(device, &desc, &scene).expect("made"), timeline)
    }

    fn handle<T: lactose_asset_api::Asset>(name: &str, asset: T) -> UntypedHandle {
        let version = AssetVersion::from_bits(1).expect("non-zero");
        UntypedHandle::new(AssetId::from_name(name), version, asset)
    }

    /// A material with no texture, or with `texture` for its base colour.
    fn material(texture: Option<&str>) -> Material {
        let sampler = lactose_rhi_api::SamplerDesc {
            magnify: Filter::Linear,
            minify: Filter::Linear,
            mip: Filter::Linear,
            address_u: AddressMode::Repeat,
            address_v: AddressMode::Repeat,
        };
        let mut textures = [None; 4];
        textures[TextureUse::BaseColour.index()] = texture.map(|name| MaterialTexture {
            texture: AssetRef::new(AssetId::from_name(name)),
            sampler,
        });
        Material {
            surface: 0,
            base_colour: [1.0; 4],
            emissive: [0.0; 3],
            alpha_cutoff: 0.5,
            metallic: 0.0,
            roughness: 1.0,
            normal_scale: 1.0,
            occlusion: 1.0,
            textures,
        }
    }

    /// A mesh of `clusters` quads of `material`: for each, a cluster (24 bytes), four
    /// vertices and six index bytes, eight in the pool; and a record, a level and a part
    /// (48 bytes).
    fn mesh(material: &str, clusters: u32) -> Mesh {
        let vertex =
            |x: f32, y: f32| Vertex { position: [x, y, 0.0], normal: [0.0, 0.0, 1.0], uv: [x, y] };
        let quad = [vertex(0.0, 0.0), vertex(0.5, 0.0), vertex(0.5, 0.5), vertex(0.0, 0.5)];
        Mesh {
            radius: 1.0,
            bones: 0,
            levels: vec![MeshLevel { switch: 0.0, parts: 1 }],
            parts: vec![MeshPart { pipeline: Pipeline::new(0).expect("no axis"), clusters }],
            clusters: (0..clusters)
                .map(|_| MeshCluster { vertices: 4, triangles: 2, material: 0 })
                .collect(),
            materials: vec![AssetRef::new(AssetId::from_name(material))],
            vertices: (0..clusters).flat_map(|_| quad).collect(),
            indices: (0..clusters).flat_map(|_| [0, 1, 2, 0, 2, 3]).collect(),
            skin: Vec::new(),
        }
    }

    /// A block of `count` instances of `mesh`.
    fn block(mesh: &str, count: u32) -> StaticBlock {
        let instance = StaticInstance {
            transform: lactose_present_api::RenderTransform {
                position: lactose_math::render::RenderPosition::default(),
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
            mesh: 0,
            scale: 1.0,
        };
        StaticBlock {
            meshes: vec![AssetRef::new(AssetId::from_name(mesh))],
            instances: vec![instance; count as usize],
        }
    }

    /// Ends the prepared frame as submitted, `declared` or not, at a point the host signals
    /// at once.
    fn end(renderer: &mut Renderer, timeline: TimelineHandle, value: u64, declared: bool) {
        if declared {
            *renderer.declared.get_mut() = 1;
        }
        let point = TimelinePoint { timeline, value };
        renderer.device().signal_timeline(point).expect("a host signal");
        renderer.submitted(point);
        assert_eq!(renderer.open().expect("a value"), crate::Opened::Ready);
    }

    #[test]
    fn a_handle_is_held_until_the_frame_that_carries_its_last_byte_is_submitted() {
        // A frame carries a material record, but not a mesh's vertices at once.
        let (mut renderer, timeline) = scene_renderer(|scene| scene.arrival_bytes = 100);
        let mut texture = Texture {
            format: TextureFormat::Rgba8Srgb,
            width: 2,
            height: 2,
            mips: 2,
            texels: Vec::new(),
        };
        texture.texels = vec![9; texture.bytes() as usize];
        let assets = vec![
            handle("tex", texture),
            handle("mat", material(Some("tex"))),
            handle("mesh", mesh("mat", 1)),
            handle("block", block("mesh", 1)),
        ];
        let region = lactose_ecs::RegionId(1);
        renderer.admit(&RegionArrival { region, assets: &assets }).expect("admitted");
        drop(assets);
        let queued = |renderer: &Renderer| renderer.scene.as_ref().expect("a scene").queued();
        // The texture's, the mesh's and the block's: held from `admit`'s return.
        assert_eq!(queued(&renderer), 3);
        // Each frame: whether it is declared, and the handles after its `prepare` and
        // after its end. The first carries the defaults, the texture and the material; the
        // second the mesh's record table and cluster; a torn frame then; the third three
        // vertices, the fourth the last vertex and the indices, which make the mesh whole,
        // the fifth the block's instance.
        let frames =
            [(true, 3, 2), (true, 2, 2), (false, 2, 2), (true, 2, 2), (true, 2, 1), (true, 1, 0)];
        for (at, &(declared, prepared, ended)) in frames.iter().enumerate() {
            renderer.prepare().expect("prepared");
            assert_eq!(queued(&renderer), prepared, "frame {at}, after `prepare`");
            if !declared {
                renderer.torn();
            }
            end(&mut renderer, timeline, at as u64 + 1, declared);
            assert_eq!(queued(&renderer), ended, "frame {at}, ended");
        }
        assert_eq!(renderer.region(region).map(|status| status.pending), Some(0));
    }

    #[test]
    fn no_unit_a_frame_carries_whole_is_above_the_largest() {
        let (mut renderer, _) = scene_renderer(|scene| scene.skin_vertices = 64);
        let mut texture = Texture {
            format: TextureFormat::Rgba8Srgb,
            width: 2,
            height: 2,
            mips: 1,
            texels: Vec::new(),
        };
        texture.texels = vec![9; texture.bytes() as usize];
        let weight = SkinVertex { joints: [0; 4], weights: [255, 0, 0, 0] };
        let mut skinned = Mesh { bones: 1, skin: vec![weight; 4], ..mesh("mat", 1) };
        skinned.parts[0].pipeline = Pipeline::new(Pipeline::SKINNED).expect("an axis");
        let assets = vec![
            handle("tex", texture),
            handle("mat", material(Some("tex"))),
            handle("skinned", skinned),
            handle("mesh", mesh("mat", 1)),
            handle("block", block("mesh", 2)),
        ];
        let region = lactose_ecs::RegionId(1);
        renderer.admit(&RegionArrival { region, assets: &assets }).expect("admitted");
        let units = renderer.scene.as_ref().expect("a scene").units();
        // Every kind of segment but a texture's: the index pool's word, a skin vertex, a
        // mesh table record, a cluster, a vertex, a material record and a static instance.
        let mut kinds = units.clone();
        kinds.sort_unstable();
        kinds.dedup();
        assert_eq!(kinds, [4, 8, 16, 24, 32, 72, 96]);
        assert_eq!(units.iter().max(), Some(&u64::from(SceneDesc::LARGEST_WHOLE_UNIT)));
    }

    #[test]
    fn a_cycle_of_regions_takes_the_lowest_fit_and_leaves_each_pool_one_range() {
        let (mut renderer, timeline) = scene_renderer(|scene| {
            scene.static_instances = 64;
            scene.mesh_records = 96;
            scene.clusters = 64;
            scene.vertices = 256;
            scene.index_bytes = 512;
            scene.materials = 16;
        });
        let ranges = |renderer: &Renderer, pool| {
            renderer.scene.as_ref().expect("a scene").free_ranges(pool).to_vec()
        };
        let capacity =
            |renderer: &Renderer, pool: Pool| renderer.memory().pools[pool as usize].capacity;
        let pools = [
            Pool::StaticSlots,
            Pool::MeshRecords,
            Pool::Clusters,
            Pool::Vertices,
            Pool::IndexBytes,
            Pool::Materials,
        ];
        // Each region its own material, a mesh of one to four clusters and a block of one
        // to three instances; a region of an odd step leaves after two more arrive.
        let mut held = Vec::new();
        let mut value = 0;
        for step in 0_u32..24 {
            let names = ["mat", "mesh", "block"].map(|what| format!("{step}-{what}"));
            let assets = vec![
                handle(&names[0], material(None)),
                handle(&names[1], mesh(&names[0], 1 + step % 4)),
                handle(&names[2], block(&names[1], 1 + step % 3)),
            ];
            let region = lactose_ecs::RegionId(u64::from(step) + 1);
            let count = u64::from(1 + step % 3);
            let free = ranges(&renderer, Pool::StaticSlots);
            let lowest = free.iter().find(|&&(_, length)| length >= count).expect("room").0;
            renderer.admit(&RegionArrival { region, assets: &assets }).expect("admitted");
            let first = renderer.region(region).expect("held").block.expect("a block").first;
            // The static slots follow the four dynamic ones.
            assert_eq!(u64::from(first.index() - 4), lowest, "step {step}: the lowest fit");
            held.push(region);
            if step >= 2 && step % 2 == 1 {
                let leaving = held.remove(held.len() - 3);
                renderer.release(leaving).expect("held");
            }
            value += 1;
            renderer.prepare().expect("prepared");
            end(&mut renderer, timeline, value, true);
        }
        for region in held {
            renderer.release(region).expect("held");
        }
        for pool in pools {
            assert_eq!(ranges(&renderer, pool), [(0, capacity(&renderer, pool))], "{pool:?}");
            assert_eq!(renderer.memory().pools[pool as usize].used, 0, "{pool:?}");
        }
    }

    /// The static slots of a renderer that holds `field-500k`'s regions about one anchor, as
    /// one order of arrival takes them.
    struct Cycled<'a> {
        /// The static instances of each region, by its cell.
        blocks: &'a BTreeMap<(i32, i32), u64>,
        slots: Ranges,
        held: BTreeMap<(i32, i32), u64>,
        /// One above the highest slot a block reached.
        reached: u64,
        most_held: usize,
        admitted: u32,
        released: u32,
        /// SplitMix64's state, which orders the arrivals of a turn.
        random: u64,
    }

    impl<'a> Cycled<'a> {
        fn new(blocks: &'a BTreeMap<(i32, i32), u64>, seed: u64) -> Self {
            let (slots, held) = (Ranges::new(1 << 20), BTreeMap::new());
            let (reached, most_held, admitted, released) = (0, 0, 0, 0);
            Self { blocks, slots, held, reached, most_held, admitted, released, random: seed }
        }

        fn draw(&mut self, below: usize) -> usize {
            self.random = self.random.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.random;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) % below as u64) as usize
        }

        fn admit(&mut self, cell: (i32, i32)) {
            let count = self.blocks[&cell];
            let first = self.slots.take(count).expect("room");
            self.held.insert(cell, first);
            self.reached = self.reached.max(first + count);
            self.most_held = self.most_held.max(self.held.len());
            self.admitted += 1;
        }

        /// The turn of an anchor that enters `cell`: every region more than three cells from
        /// it is released but the pinned one, then every region within two is admitted, in an
        /// order drawn.
        fn enter(&mut self, cell: (i32, i32)) {
            let from = |(x, z): (i32, i32)| (x - cell.0).abs().max((z - cell.1).abs());
            let left: Vec<_> =
                self.held.keys().copied().filter(|&at| at != PINNED && from(at) > 3).collect();
            for at in left {
                let first = self.held.remove(&at).expect("held");
                self.slots.free(first, self.blocks[&at]);
                self.released += 1;
            }
            let mut wanted: Vec<_> = self
                .blocks
                .keys()
                .copied()
                .filter(|&at| from(at) <= 2 && !self.held.contains_key(&at))
                .collect();
            while !wanted.is_empty() {
                let at = self.draw(wanted.len());
                self.admit(wanted.swap_remove(at));
            }
        }
    }

    /// The region held before an anchor joins and through every turn after.
    const PINNED: (i32, i32) = (0, 0);

    /// What first fit costs the static slots, the one pool the milestone's scenes cycle
    /// (verification, the row on `Renderer::admit`): the walk `memory-m3` takes over
    /// `field-500k`, in many orders of arrival, and a long wander over the same field. The
    /// README states the figures. The greatest is of the orders drawn and bounds no other.
    #[test]
    #[cfg_attr(miri, ignore = "half a million placements, and no memory of its own to check")]
    fn the_fields_walk_in_many_orders_reaches_a_quarter_above_the_static_slots_peak() {
        const ORDERS: u64 = 10_000;
        const BORDERS: u32 = 5_000;
        let field = lactose_scene_gen::Field::field_500k();
        let side = field.region.to_f64();
        let mut blocks: BTreeMap<(i32, i32), u64> = BTreeMap::new();
        for placement in field.placements().expect("the field") {
            // The cook's cell rule (`tools/cook/README.md`), written from its statement. A
            // moving instance is a row and no block's.
            let at = placement.transform.translation;
            let cell = |value: f64| (value / side).floor() as i32;
            if !placement.moving {
                *blocks.entry((cell(at.x.to_f64()), cell(at.z.to_f64()))).or_default() += 1;
            }
        }
        assert_eq!((blocks.len(), blocks.values().sum::<u64>()), (144, 450_000));

        // The join, then a closed square of sixteen borders, four a side.
        let mut walk = vec![(-2, -2)];
        for (x, z) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
            for _ in 0..4 {
                let (at_x, at_z) = walk[walk.len() - 1];
                walk.push((at_x + x, at_z + z));
            }
        }
        let mut reached = Vec::new();
        for seed in 0..ORDERS {
            let mut cycled = Cycled::new(&blocks, seed);
            cycled.admit(PINNED);
            for &cell in &walk {
                cycled.enter(cell);
            }
            let counts = (cycled.admitted, cycled.released, cycled.most_held, cycled.held.len());
            assert_eq!(counts, (102, 69, 36, 33), "seed {seed}");
            assert_eq!(cycled.slots.counts().peak, 132_714, "seed {seed}: the same in every order");
            reached.push(cycled.reached);
        }
        let least = reached.iter().min().copied().expect("an order");
        let greatest = reached.iter().max().copied().expect("an order");
        assert_eq!((least, greatest), (136_405, 165_909));

        // The wander: one border a turn, to a cell of the field, in one order drawn.
        let mut cycled = Cycled::new(&blocks, ORDERS);
        cycled.admit(PINNED);
        let mut at = walk[0];
        cycled.enter(at);
        for _ in 0..BORDERS {
            loop {
                let (x, z) = [(1, 0), (0, 1), (-1, 0), (0, -1)][cycled.draw(4)];
                let next = (at.0 + x, at.1 + z);
                if blocks.contains_key(&next) {
                    at = next;
                    break;
                }
            }
            cycled.enter(at);
        }
        assert_eq!((cycled.slots.counts().peak, cycled.reached), (132_738, 161_479));
    }
}
