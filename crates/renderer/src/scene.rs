//! The GPU scene (architecture section 12.4; the milestone 3 plan, decisions 5.6, 5.7 and
//! 5.14): the pools and tables a renderer is made with, the entry a region's assets and
//! static instance block arrive and leave through, the heap's layout, what a frame adds to
//! the declaration, and the memory report.
//!
//! **Status: built.** `README.md`, from "The scene" on, is the full statement.

use std::sync::Arc;

use lactose_asset_api::UntypedHandle;
use lactose_core::{Error, ErrorKind, Result, StableKey};
use lactose_ecs::{RegionId, WorldKind};
use lactose_render_graph::{BufferId, PassId};
use lactose_rhi_api::{
    BufferHandle, BufferUsage, Device, Extent, Format, ImageDesc, ImageMemory, ImageUsage,
    MemoryClass, Sharing,
};

use crate::cull::{CullCounts, CullReport, ViewData};
use crate::frame::{Made, Renderer, RendererDesc};
use crate::gbuffer::GBufferFrame;
use crate::pipeline;
use crate::records::{
    ClusterRecord, InstancePlace, InstanceTurn, MaterialRecord, MeshRecord, Pipeline,
    PipelineRange, SkinVertex, Vertex,
};
use crate::resident::{
    self, CullObjects, LANE_MIPS, Scene, SceneObjects, SceneParts, SceneRegion, texel_bytes,
};
use crate::shader::{CLUSTER_VERTICES, ENTRIES_MAX, SceneShaders};
use crate::skin::BoneTransform;
use crate::slots::Slot;

/// Who holds which slots of the device's bindless heap: the caller's first, then a range
/// ceded to the render graph for the transients its passes sample, then the scene's
/// textures (`README.md`, "The heap").
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct HeapLayout {
    /// The slots from zero that the caller writes and the renderer never does: a client's
    /// present side holds the first two (`crates/app-client/README.md`).
    pub caller: u32,
    /// The slots after those that no texture takes, kept for the render graph to give a
    /// plan's sampled transients. The renderer writes none of them.
    pub transients: u32,
}

impl HeapLayout {
    /// The first slot of the range kept for the render graph's transients.
    #[must_use]
    pub const fn transient_first(self) -> u32 {
        self.caller
    }

    /// The first slot the scene's textures take: the renderer's two default textures hold
    /// this one and the next.
    #[must_use]
    pub const fn texture_first(self) -> u32 {
        self.caller + self.transients
    }
}

/// The GPU scene a renderer is made with: every capacity, fixed for the renderer's life
/// (decision 5.14). Nothing here grows; what does not fit is refused as a value and
/// counted ([`Pool`]).
///
/// The mesh table, the cluster table, the index pool, the skin pool and the material
/// table are each made four bytes at least: a capacity of zero is not refused for any of
/// them, and is still a buffer that the first frame's seed, four zero bytes at offset
/// zero, lies within. Those four bytes are no asset's, and the pool's capacity stays zero
/// (`README.md`, "Pools and tables").
#[derive(Clone, Copy, Debug)]
pub struct SceneDesc<'a> {
    /// The slots of static instances: the lines of the place and turn streams after the
    /// `RendererDesc::instances` dynamic ones.
    pub static_instances: u32,
    /// The records of the mesh table. A mesh takes one, one for each level and one for
    /// each part.
    pub mesh_records: u32,
    /// The records of the cluster table.
    pub clusters: u32,
    /// The vertices of the vertex pool.
    pub vertices: u32,
    /// The bytes of the index pool, a multiple of four: a local index is a byte, and a
    /// mesh's triangles take three each, rounded up to four bytes a mesh.
    pub index_bytes: u32,
    /// The vertices of the skin pool: those of the resident meshes that have bones. Zero
    /// for a scene with no bones.
    pub skin_vertices: u32,
    /// The records of the material table.
    pub materials: u32,
    /// The textures, each a heap slot, the renderer's two defaults among them.
    pub textures: u32,
    /// The texel bytes of every texture together (`Texture::bytes`), the defaults' eight
    /// among them.
    pub texture_bytes: u64,
    /// The entries of the cull's entry table, at most
    /// [`ENTRIES_MAX`](crate::shader::ENTRIES_MAX): the clusters a frame draws.
    pub entries: u32,
    /// The triangles of each pipeline's range of the compacted buffer, by
    /// [`Pipeline::index`]. Zero for a pipeline the scene never draws, and not zero for
    /// every pipeline.
    pub triangles: [u32; Pipeline::COUNT],
    /// The vertices of the skinning pre-pass's output: those of every skinned instance
    /// drawn at once.
    pub skinned_vertices: u32,
    /// The bones a frame's palettes hold together, in each region.
    pub palette_bones: u32,
    /// The bytes of arrivals a frame carries to the device, a multiple of four and at least
    /// [`SceneDesc::LARGEST_WHOLE_UNIT`]: the size of each region's arrival buffer, and
    /// the most a frame copies into the pools, tables, streams and textures.
    pub arrival_bytes: u32,
    /// The textures of one mip count a frame carries. The frame declares this many
    /// destinations for each count from one to `Texture::MIPS_MAX`, whatever arrives
    /// (`README.md`, "A frame with a scene").
    pub texture_lanes: u32,
    /// The heap's layout.
    pub heap: HeapLayout,
    /// The scene's cooked stages. `None` makes no pipeline of the scene's: `declare` is
    /// then refused, as with `RendererDesc::shaders: None`, and everything else stands.
    pub shaders: Option<SceneShaders<'a>>,
}

impl SceneDesc<'_> {
    /// The largest unit a frame carries whole, in bytes: a static instance's place and turn
    /// lines, above a material record and each table's and pool's record. A frame never
    /// splits one, so an `arrival_bytes` below it could never carry one and is refused.
    /// A texture is carried whole too, and `admit` refuses one above `arrival_bytes`.
    pub const LARGEST_WHOLE_UNIT: u32 = {
        let units = [
            InstancePlace::BYTES + InstanceTurn::BYTES,
            MaterialRecord::BYTES,
            MeshRecord::BYTES,
            ClusterRecord::BYTES,
            Vertex::BYTES,
            SkinVertex::BYTES,
            4,
        ];
        let (mut largest, mut at) = (0, 0);
        while at < units.len() {
            if units[at] > largest {
                largest = units[at];
            }
            at += 1;
        }
        largest
    };
}

/// A run of consecutive slots: a region's static instances.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SlotRun {
    /// The run's first slot. The block's instance at index `i` holds slot `first + i`.
    pub first: Slot,
    /// The run's length, the block's instance count.
    pub count: u32,
}

/// What [`Renderer::admit`] is given: a region, and its asset set as the store pinned it.
#[derive(Clone, Copy, Debug)]
pub struct RegionArrival<'a> {
    /// The region. One the renderer does not hold.
    pub region: RegionId,
    /// The region's asset set, whole. The renderer takes the meshes, the materials, the
    /// textures and at most one static block, and passes over every other kind. What it
    /// takes must be closed: every material a mesh names, every texture a material names
    /// and every mesh the block names is in this slice.
    pub assets: &'a [UntypedHandle],
}

/// What an accepted [`Renderer::admit`] took.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Admission {
    /// The slots the block's instances hold, where the set had a block with an instance.
    pub block: Option<SlotRun>,
    /// The bytes the arrival added to what frames have yet to carry: nothing for an
    /// asset the scene already holds, whose bytes are queued once, in the arrival that
    /// brought it.
    pub bytes: u64,
}

/// How far a held region's arrival has got.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RegionStatus {
    /// The slots the region's static instances hold.
    pub block: Option<SlotRun>,
    /// The bytes no submitted frame has carried yet of the region's arrival, and of each
    /// shared asset's rest it took at an older region's [`Renderer::release`]. At zero
    /// every asset its arrival queued is on the device, its static instances are drawn,
    /// and the renderer holds no handle that counted in it. An asset it shares with an
    /// older region still held counts in that region's `pending` alone. So a region whose
    /// assets an older region still carries may read zero at once, and its `pending`
    /// grows if that region is released first. Zero means nothing this region queued is
    /// still to come, not that every asset it names is on the device.
    pub pending: u64,
}

/// The regions a renderer holds, in ascending [`RegionId`] order.
#[derive(Clone)]
pub struct RegionIter<'a> {
    /// The renderer walked.
    renderer: &'a Renderer,
    /// How many regions the walk has passed.
    passed: u32,
}

impl Iterator for RegionIter<'_> {
    type Item = (RegionId, RegionStatus);

    fn next(&mut self) -> Option<Self::Item> {
        let scene = self.renderer.scene.as_deref()?;
        let region = scene.nth_region(self.passed as usize)?;
        self.passed += 1;
        Some(region)
    }
}

/// What the scene did since the renderer was made, in counts. None is a timing.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct SceneStats {
    /// The arrivals accepted.
    pub admitted: u64,
    /// The arrivals refused, for whatever reason.
    pub refused: u64,
    /// The regions released.
    pub released: u64,
    /// The bytes of arrivals that submitted frames carried.
    pub carried: u64,
    /// The bytes of arrivals no submitted frame has carried yet.
    pub pending: u64,
    /// The held dynamic slots whose mesh is not resident, now: instances that are not
    /// drawn until a region brings their mesh.
    pub unresolved: u32,
    /// The held dynamic slots of a mesh with bones that hold no range of the pre-pass's
    /// output, now: no palette has been skinned for the instance since it took the mesh.
    /// They are not drawn.
    pub unskinned: u32,
    /// The walks of the held dynamic slots a mesh's arrival or departure caused.
    pub retags: u64,
    /// The palettes skinned.
    pub palettes: u64,
    /// The palettes written and not skinned: for an instance that holds no slot, whose
    /// mesh is not resident or has another bone count, with no region open, given again in
    /// the same frame, with no room in the pre-pass's output, on a renderer with no
    /// pre-pass, or in a frame that was torn.
    pub palettes_dropped: u64,
    /// The frames whose cull overflowed the entry table or a pipeline's range.
    pub overflow_frames: u64,
    /// The triangles those frames reported as not drawn.
    pub triangles_dropped: u64,
    /// The clusters those frames found no entry for.
    pub clusters_dropped: u64,
    /// The frames whose binning listed more than [`LightBin::LIGHTS`](crate::LightBin::LIGHTS)
    /// lights in a bin: frames and not bins, so a frame counts once however many of its bins
    /// did ([`CullReport::bins_overflowed`]). A frame is counted when its report is read, by
    /// [`Renderer::open`] once its region's point is reached, and none is passed over; the
    /// frames submitted and not yet read are not counted yet. It is not in `overflow_frames`,
    /// which is the cull's. Zero on a renderer with no lighting, and always on null, which
    /// runs no stage.
    pub bin_overflow_frames: u64,
    /// The lights left out of a frame's set because the set was past
    /// [`GBufferDesc::lights`](crate::GBufferDesc::lights): the sum of
    /// [`LightStats::dropped`](crate::LightStats::dropped) over every call of
    /// [`Renderer::lights`] made with a region open, which is [`Pool::Lights`]' `refused`
    /// at every moment. A call made with no region open, whose every light is `dropped`,
    /// adds nothing: no capacity turned those away. Zero on a renderer with no lighting.
    pub lights_dropped: u64,
}

/// A pool of the scene: one fixed capacity of [`SceneDesc`], `RendererDesc` or
/// `GBufferDesc`, in the unit its description counts in.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Pool {
    /// `RendererDesc::instances`, in slots.
    DynamicSlots,
    /// [`SceneDesc::static_instances`], in slots.
    StaticSlots,
    /// [`SceneDesc::mesh_records`], in records.
    MeshRecords,
    /// [`SceneDesc::clusters`], in records.
    Clusters,
    /// [`SceneDesc::vertices`], in vertices.
    Vertices,
    /// [`SceneDesc::index_bytes`], in bytes.
    IndexBytes,
    /// [`SceneDesc::skin_vertices`], in vertices.
    SkinVertices,
    /// [`SceneDesc::materials`], in records.
    Materials,
    /// [`SceneDesc::textures`], in heap slots.
    Textures,
    /// [`SceneDesc::texture_bytes`], in bytes of texels.
    TextureBytes,
    /// The distinct samplers the scene's materials use, of the 32 a `SamplerDesc` can
    /// describe.
    Samplers,
    /// [`SceneDesc::entries`], in entries. A pool of the frame: `used` is the latest
    /// cull report's placed entries and `refused` counts the clusters dropped.
    Entries,
    /// [`SceneDesc::skinned_vertices`], in vertices.
    SkinnedVertices,
    /// [`SceneDesc::palette_bones`], in bones. A pool of the frame: `used` is the last
    /// prepared frame's.
    PaletteBones,
    /// [`SceneDesc::arrival_bytes`], in bytes. A pool of the frame: `used` is what the
    /// last prepared frame carried. Nothing is refused of it: what does not fit waits.
    ArrivalBytes,
    /// [`GBufferDesc::lights`](crate::GBufferDesc::lights), in records: the lights a
    /// frame is handed (D177). A pool of the frame: `used` is the records the last
    /// prepared frame is lit by and `peak` the most a frame was, and `refused` counts the
    /// lights the capacity left out, over every call of [`Renderer::lights`] made with a
    /// region open; the lights of a call made with none are in that call's
    /// [`LightStats`](crate::LightStats) alone. Its capacity is zero on a renderer with no
    /// lighting, where nothing is counted.
    Lights,
}

impl Pool {
    /// How many pools there are.
    pub const COUNT: usize = 16;

    /// The pools, in declaration order.
    pub const ALL: [Self; Self::COUNT] = [
        Self::DynamicSlots,
        Self::StaticSlots,
        Self::MeshRecords,
        Self::Clusters,
        Self::Vertices,
        Self::IndexBytes,
        Self::SkinVertices,
        Self::Materials,
        Self::Textures,
        Self::TextureBytes,
        Self::Samplers,
        Self::Entries,
        Self::SkinnedVertices,
        Self::PaletteBones,
        Self::ArrivalBytes,
        Self::Lights,
    ];
}

/// One pool's use.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct PoolUse {
    /// The pool's capacity.
    pub capacity: u64,
    /// What is taken of it now.
    pub used: u64,
    /// The most that was ever taken of it.
    pub peak: u64,
    /// How many requests it turned away: an arrival counts once in each pool that could
    /// not hold it.
    pub refused: u64,
}

/// The renderer's memory, by pool (decision 5.14), and its device memory by class.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct MemoryReport {
    /// Each pool's use, by its index in [`Pool::ALL`].
    pub pools: [PoolUse; Pool::COUNT],
    /// Each pipeline's range of the compacted buffer, in triangles, by
    /// [`Pipeline::index`]: `used` is the latest cull report's drawn triangles and
    /// `refused` counts the triangles dropped.
    pub compacted: [PoolUse; Pipeline::COUNT],
    /// The bytes of every `MemoryClass::Device` buffer the renderer made, at the size it
    /// asked for.
    pub device_bytes: u64,
    /// The bytes of every `MemoryClass::Upload` buffer the renderer made, over every
    /// region.
    pub upload_bytes: u64,
    /// The bytes of every `MemoryClass::Readback` buffer the renderer made.
    pub readback_bytes: u64,
    /// The texel bytes of every image the renderer holds. What a driver rounds an image
    /// or a buffer up to is in none of the four.
    pub image_bytes: u64,
}

impl MemoryReport {
    /// One pool's use.
    #[must_use]
    pub const fn pool(&self, pool: Pool) -> PoolUse {
        self.pools[pool as usize]
    }
}

/// What a frame's `declare` added for the scene, by ids, so that a test reads any of it
/// back through a copy pass of its own in the same frame.
///
/// Not exhaustive: a later milestone adds what its passes introduce, as milestone 3's
/// lighting added `g_buffer`. A caller reads its fields and builds none.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub struct SceneFrame {
    /// The mesh table.
    pub meshes: BufferId,
    /// The cluster table.
    pub clusters: BufferId,
    /// The vertex pool.
    pub vertices: BufferId,
    /// The index pool.
    pub indices: BufferId,
    /// The skin pool.
    pub skins: BufferId,
    /// The material table.
    pub materials: BufferId,
    /// The skinning pre-pass's output.
    pub skinned: BufferId,
    /// The copy pass that carries the frame's arrivals. Declared in every frame.
    pub arrivals: PassId,
    /// The skinning pre-pass, where the renderer has its stage.
    pub skin: Option<PassId>,
    /// The cull, where the renderer has its stages.
    pub cull: Option<CullFrame>,
    /// The G-buffer and its geometry pass, in a frame of a renderer made with one
    /// ([`Renderer::with_g_buffer`]).
    pub g_buffer: Option<GBufferFrame>,
}

/// What a frame's `declare` added for the cull, by ids.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct CullFrame {
    /// The counters.
    pub counters: BufferId,
    /// The entry table.
    pub entries: BufferId,
    /// The arguments: the compaction's dispatch counts and each pipeline's draw.
    pub arguments: BufferId,
    /// The compacted index buffer, every pipeline's range of it.
    pub compacted: BufferId,
    /// The region's report buffer, which the frame copies the counters to.
    pub report: BufferId,
    /// The cull's pass: the reset, the cull's dispatches and the finish.
    pub cull: PassId,
    /// The compaction's pass.
    pub compact: PassId,
    /// The copy pass that carries the counters to the report.
    pub reported: PassId,
}

/// The cull's one set of outputs, as the device's buffers: what a test imports in a frame
/// of its own to fill the entry table, the arguments and the compacted buffer with a
/// canary before a frame of the renderer's. The counters are not a copy's destination: the
/// frame's reset writes them, and the report copies them. A caller that writes an output
/// outside a test breaks the frame that follows.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct CullBuffers {
    /// The counters, `CullCounts::BYTES` long.
    pub counters: BufferHandle,
    /// The entry table, `SceneDesc::entries` entries and one more that is never written.
    pub entries: BufferHandle,
    /// The arguments, `CullCounts::ARGUMENT_BYTES` long.
    pub arguments: BufferHandle,
    /// The compacted index buffer: four bytes for each index of every pipeline's range.
    pub compacted: BufferHandle,
}

impl Renderer {
    /// A renderer with a GPU scene: [`Renderer::new`]'s, and every pool, table and stream
    /// `scene` gives, made once. Nothing is made after it returns but a texture's image
    /// and a sampler, at an arrival.
    ///
    /// # Errors
    ///
    /// What [`Renderer::new`] returns. `ErrorKind::InvalidData`, naming the field, for a
    /// description that contradicts itself: an `index_bytes` or an `arrival_bytes` that
    /// is not a multiple of four, an `arrival_bytes` of zero or below
    /// [`SceneDesc::LARGEST_WHOLE_UNIT`], `entries` above
    /// `ENTRIES_MAX`, `triangles` of zero for every pipeline, textures with no lane or
    /// fewer than the two defaults, a `texture_bytes` below the defaults' eight, scene
    /// shaders with `RendererDesc::shaders: None`, and a cooked stage that does not meet
    /// the interface. `ErrorKind::Unsupported` for one this device cannot hold: a heap layout
    /// that with `textures` passes `Capabilities::heap_slots` or reaches `2^24` slots, a
    /// compacted buffer of `2^32` indices or more, and slots beyond `u32`. What the device
    /// returns for a buffer. After an error nothing is left made.
    pub fn with_scene(
        device: Arc<dyn Device>,
        desc: &RendererDesc<'_>,
        scene: &SceneDesc<'_>,
    ) -> Result<Self> {
        Self::make(device, desc, Some(scene), None)
    }

    /// Takes a region's arrival (decision 5.7): reserves, in every pool at once, what the
    /// region's meshes, materials, textures and static block need beyond what the
    /// regions already held have brought, gives the block's instances one run of static
    /// slots, and queues the bytes for the frames that follow to carry. The region's
    /// static instances never pass through a world, extract or
    /// [`prepare`](Self::prepare)'s resolution of rows.
    ///
    /// It makes one device call for each texture new to the scene, `create_image`, and
    /// one for each sampler new to it; it writes no buffer and waits for nothing. Its
    /// time is proportional to the tables of the assets new to the scene and to the
    /// block's instance count, not to the vertices, the indices or the texels
    /// (`README.md`, "Arrival and departure").
    ///
    /// # Errors
    ///
    /// Each refusal is whole: after an error the renderer is as it was, but for the
    /// counts and for a sampler the call made, which stays in the device's table.
    /// `ErrorKind::Unsupported` on a renderer with no scene, for a mesh whose
    /// largest level could overflow a 32-bit count over the slots that can name it
    /// (decision 5.6), for a material whose surface is not zero, and for a texture larger
    /// than a frame carries.
    /// `ErrorKind::InvalidData` for a region already held, a set that is not closed, an
    /// asset named twice, two static blocks, a block that names a mesh with bones, and
    /// an asset its `validate` refuses. `ErrorKind::VersionMismatch` for an
    /// asset the scene holds at another version. `ErrorKind::ResourceExhausted`, naming
    /// the first pool in [`Pool::ALL`]'s order that could not hold the arrival, with every
    /// such pool's `refused` counted. What the device returns for an image or a sampler.
    pub fn admit(&mut self, arrival: &RegionArrival<'_>) -> Result<Admission> {
        let device = Arc::clone(self.device());
        let Some(scene) = self.scene.as_deref_mut() else {
            return Err(Error::new(ErrorKind::Unsupported, "the renderer has no scene"));
        };
        let admitted = scene.admit(&*device, arrival);
        scene.admitted(admitted.is_ok());
        admitted
    }

    /// Lets a region go: its static instances stop being drawn in the next frame
    /// prepared, its run of slots and the ranges of every asset no other region holds are
    /// free for the next arrival at once, and what frames had yet to carry of those assets
    /// and of its block is dropped. The rest of a shared asset stays in its place in the
    /// queue and counts in the pending of the oldest region that holds it. A texture's
    /// heap slot and its bytes come free later, once every frame that listed the slot has
    /// reached its point (`README.md`, "Arrival and departure").
    ///
    /// # Errors
    ///
    /// `ErrorKind::NotFound` for a region the renderer does not hold.
    pub fn release(&mut self, region: RegionId) -> Result<()> {
        let prepared = self.prepared;
        match self.scene.as_deref_mut() {
            Some(scene) => scene.release(region, prepared),
            None => Err(Error::new(ErrorKind::NotFound, "the renderer has no scene")),
        }
    }

    /// How far a held region's arrival has got, or `None` for a region not held.
    #[must_use]
    pub fn region(&self, region: RegionId) -> Option<RegionStatus> {
        self.scene.as_deref()?.region(region)
    }

    /// The regions held, in ascending id order: what a recovery admits again on the
    /// renderer it makes for a new device.
    #[must_use]
    pub fn regions(&self) -> RegionIter<'_> {
        RegionIter { renderer: self, passed: 0 }
    }

    /// Hands over the palette an instance is skinned with this frame: one transform for
    /// each bone of its mesh, written beside the ring into the open region. Called
    /// between [`open`](Self::open) and [`prepare`](Self::prepare), on the render side's
    /// job; the last palette a frame is given for an instance is the one skinned. An
    /// instance given none keeps the vertices its last palette left.
    ///
    /// A palette for an instance that holds no slot, whose mesh is not resident or has
    /// another bone count, given while no region is open, or given again in the same
    /// frame, or that finds no room in the pre-pass's output or no pre-pass, is accepted
    /// here, skinned nowhere and counted in `SceneStats::palettes_dropped`.
    ///
    /// # Errors
    ///
    /// `ErrorKind::Unsupported` on a renderer with no scene. `ErrorKind::InvalidData` for
    /// no bone or more than `Mesh::BONES_MAX`. `ErrorKind::ResourceExhausted` where the
    /// region's palettes are full, counted in [`Pool::PaletteBones`].
    pub fn palette(
        &mut self,
        kind: WorldKind,
        key: StableKey,
        bones: &[BoneTransform],
    ) -> Result<()> {
        let open = self.open_region().is_some();
        let Some(scene) = self.scene.as_deref_mut() else {
            return Err(Error::new(ErrorKind::Unsupported, "the renderer has no scene"));
        };
        if bones.is_empty() || bones.len() > crate::Mesh::BONES_MAX as usize {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "a palette has from one bone to `Mesh::BONES_MAX`",
            ));
        }
        scene.palette(open, kind, key, bones)
    }

    /// Sets the distance cull's range for the frames latched from now on, in metres.
    ///
    /// # Errors
    ///
    /// `ErrorKind::Unsupported` on a renderer with no scene. `ErrorKind::InvalidData` for
    /// a range that is not above zero or is NaN. A range above `ViewData::RANGE_MAX` is
    /// that.
    pub fn set_range(&mut self, metres: f32) -> Result<()> {
        let Some(scene) = self.scene.as_deref_mut() else {
            return Err(Error::new(ErrorKind::Unsupported, "the renderer has no scene"));
        };
        if metres.is_nan() || metres <= 0.0 {
            return Err(Error::new(ErrorKind::InvalidData, "a range is above zero"));
        }
        scene.range = metres.min(ViewData::RANGE_MAX);
        Ok(())
    }

    /// What the scene did since the renderer was made. All zero on a renderer with no
    /// scene.
    #[must_use]
    pub fn scene_stats(&self) -> SceneStats {
        let mut stats = self.scene.as_deref().map(Scene::stats).unwrap_or_default();
        if let Some(lighting) = &self.lighting {
            stats.lights_dropped = lighting.pool.refused;
        }
        stats
    }

    /// The renderer's memory by pool and by class. Reads counts the renderer keeps and
    /// calls no device.
    #[must_use]
    pub fn memory(&self) -> MemoryReport {
        let [device_bytes, upload_bytes, readback_bytes] = self.class_bytes;
        let mut report = MemoryReport {
            pools: [PoolUse::default(); Pool::COUNT],
            compacted: [PoolUse::default(); Pipeline::COUNT],
            device_bytes,
            upload_bytes,
            readback_bytes,
            image_bytes: 0,
        };
        let used = u64::from(self.slots().live());
        report.pools[Pool::DynamicSlots as usize] = PoolUse { used, ..self.dynamic };
        if let Some(scene) = self.scene.as_deref() {
            scene.report(&mut report);
        }
        if let Some(lighting) = &self.lighting {
            report.pools[Pool::Lights as usize] = lighting.pool;
        }
        report
    }

    /// The counters of the latest frame whose cull has been read back, with the light bins
    /// that frame overflowed: [`open`](Self::open) reads a region's report once the region's
    /// point is reached, so the report is of a frame at least one behind the frame being
    /// prepared. `None` until one has been read, and on a renderer with no cull. Where one
    /// `open` finds two regions' points reached, the earlier's report is replaced unseen;
    /// [`scene_stats`](Self::scene_stats) counts what both overflowed.
    #[must_use]
    pub fn cull_report(&self) -> Option<CullReport> {
        self.scene.as_deref()?.cull_report()
    }

    /// The cull's outputs as the device's buffers, or `None` on a renderer with no cull.
    #[must_use]
    pub fn cull_buffers(&self) -> Option<CullBuffers> {
        let cull = self.scene.as_deref()?.objects.cull?;
        let CullObjects { counters, entries, arguments, compacted, .. } = cull;
        Some(CullBuffers { counters, entries, arguments, compacted })
    }
}

fn invalid(field: &str, what: &str) -> Error {
    Error::new(ErrorKind::InvalidData, format!("`SceneDesc::{field}` {what}"))
}

/// Holds `scene` to "The scene's errors" before anything is made, and gives the static
/// slots.
pub(crate) fn check(
    device: &dyn Device,
    desc: &RendererDesc<'_>,
    scene: &SceneDesc<'_>,
) -> Result<u32> {
    if !scene.index_bytes.is_multiple_of(4) {
        return Err(invalid("index_bytes", "is not a multiple of four"));
    }
    if scene.arrival_bytes == 0 || !scene.arrival_bytes.is_multiple_of(4) {
        return Err(invalid("arrival_bytes", "is zero or not a multiple of four"));
    }
    if scene.arrival_bytes < SceneDesc::LARGEST_WHOLE_UNIT {
        return Err(invalid("arrival_bytes", "is below `SceneDesc::LARGEST_WHOLE_UNIT`"));
    }
    if scene.entries > ENTRIES_MAX {
        return Err(invalid("entries", "is above `shader::ENTRIES_MAX`"));
    }
    if scene.triangles.iter().all(|&triangles| triangles == 0) {
        return Err(invalid("triangles", "is zero for every pipeline"));
    }
    if scene.textures < 2 {
        return Err(invalid("textures", "is below the two defaults"));
    }
    if scene.texture_bytes < 8 {
        return Err(invalid("texture_bytes", "is below the defaults' eight"));
    }
    if scene.texture_lanes == 0 {
        return Err(invalid("texture_lanes", "is zero"));
    }
    if let Some(shaders) = &scene.shaders {
        if desc.shaders.is_none() {
            return Err(invalid("shaders", "is given with `RendererDesc::shaders: None`"));
        }
        pipeline::check_scene(shaders)?;
    }
    let unsupported = |what: &str| Err(Error::new(ErrorKind::Unsupported, what.to_owned()));
    let heap = scene.heap;
    let end = u64::from(heap.caller) + u64::from(heap.transients) + u64::from(scene.textures);
    if end > u64::from(device.capabilities().heap_slots) || end >= 1 << MaterialRecord::SLOT_BITS {
        return unsupported("the heap's layout passes the device's slots or reaches 2^24");
    }
    if PipelineRange::table(&scene.triangles).is_none() {
        return unsupported("the compacted buffer holds 2^32 indices or more");
    }
    if u64::from(desc.instances) + u64::from(scene.static_instances) > u64::from(u32::MAX) {
        return unsupported("the slots, dynamic and static, pass `u32::MAX`");
    }
    Ok(scene.static_instances)
}

/// Makes what `scene` adds to a renderer, into `made`: the tables and pools, the cull's
/// outputs, each region's buffers, the default and scratch images, the default sampler
/// and the scene's stages; writes a zero word to each upload buffer a frame may declare
/// before the host writes it, `primed` among them, and the defaults' heap slots, last.
pub(crate) fn make(
    made: &mut Made<'_>,
    desc: &RendererDesc<'_>,
    scene: &SceneDesc<'_>,
    batch: u64,
    primed: &[BufferHandle],
) -> Result<Scene> {
    use BufferUsage as Usage;
    let address = Usage::DEVICE_ADDRESS;
    // What `SceneFrame` names a test may read back through a copy pass of its own.
    let read = address.union(Usage::COPY_SOURCE);
    let filled = read.union(Usage::COPY_DESTINATION);
    let (device, upload, readback) =
        (MemoryClass::Device, MemoryClass::Upload, MemoryClass::Readback);
    let at_least = |bytes: u64| bytes.max(4);
    let lines = |count: u32, stride: u32| u64::from(count) * u64::from(stride);
    let guarded =
        |count: u32| (u64::from(count) + u64::from(CLUSTER_VERTICES)) * u64::from(Vertex::BYTES);
    let tables = [
        made.buffer("cheddar::meshes", at_least(lines(scene.mesh_records, 16)), filled, device)?,
        made.buffer("cheddar::clusters", at_least(lines(scene.clusters, 24)), filled, device)?,
        made.buffer("cheddar::vertex-pool", guarded(scene.vertices), filled, device)?,
        made.buffer("cheddar::index-pool", at_least(u64::from(scene.index_bytes)), filled, device)?,
        made.buffer(
            "cheddar::skins",
            at_least(lines(scene.skin_vertices, SkinVertex::BYTES)),
            filled,
            device,
        )?,
        made.buffer(
            "cheddar::materials",
            at_least(lines(scene.materials, MaterialRecord::BYTES)),
            filled,
            device,
        )?,
    ];
    // A copy's destination for the seed of a renderer with a G-buffer.
    let skinned =
        made.buffer("cheddar::skinned", guarded(scene.skinned_vertices), filled, device)?;
    let has_cull = scene.shaders.is_some_and(|shaders| shaders.cull.is_some());
    let cull = if has_cull {
        let ranges = PipelineRange::table(&scene.triangles).expect("`check` holds the table");
        let indices: u64 = scene.triangles.iter().map(|&triangles| 3 * u64::from(triangles)).sum();
        let source = address.union(Usage::COPY_SOURCE);
        let counters =
            made.buffer("cheddar::counters", u64::from(CullCounts::BYTES), source, device)?;
        // A copy's source for a readback and its destination for a test's canary
        // (`Renderer::cull_buffers`).
        let size = (u64::from(scene.entries) + 1) * 16;
        let entries = made.buffer("cheddar::entry-table", size, filled, device)?;
        let size = u64::from(CullCounts::ARGUMENT_BYTES);
        let arguments =
            made.buffer("cheddar::arguments", size, filled.union(Usage::INDIRECT), device)?;
        let size = indices * 4;
        let compacted =
            made.buffer("cheddar::compacted", size, filled.union(Usage::INDEX), device)?;
        let size = lines(Pipeline::COUNT as u32, PipelineRange::BYTES);
        let table = made.buffer("cheddar::ranges", size, address, upload)?;
        let bytes: Vec<u8> = ranges
            .iter()
            .flat_map(|range| [range.first_index, range.capacity])
            .flat_map(u32::to_le_bytes)
            .collect();
        made.fill(table, &bytes)?;
        Some(CullObjects { counters, entries, arguments, compacted, ranges: table })
    } else {
        None
    };
    let zero = [0_u8; 4];
    let mut regions = Vec::new();
    for _ in 0..desc.regions {
        let size = u64::from(scene.arrival_bytes) + 4;
        let arrival = made.buffer("cheddar::arrival", size, Usage::COPY_SOURCE, upload)?;
        let tags = made.buffer("cheddar::tags", batch * 16, address, upload)?;
        let size = at_least(lines(scene.palette_bones, BoneTransform::BYTES));
        let palettes = made.buffer("cheddar::palettes", size, address, upload)?;
        let report = if has_cull {
            let size = u64::from(CullCounts::BYTES);
            Some(made.buffer("cheddar::report", size, Usage::COPY_DESTINATION, readback)?)
        } else {
            None
        };
        made.write(arrival, u64::from(scene.arrival_bytes), &zero)?;
        for buffer in [arrival, tags, palettes] {
            made.fill(buffer, &zero)?;
        }
        regions.push(SceneRegion { arrival, tags, palettes, report });
    }
    for &buffer in primed {
        made.fill(buffer, &zero)?;
    }
    let image = |made: &mut Made<'_>, label, width, mips| {
        made.image(&ImageDesc {
            label,
            format: Format::Rgba8Unorm,
            extent: Extent { width, height: 1 },
            mips,
            layers: 1,
            usage: ImageUsage::SAMPLED.union(ImageUsage::COPY_DESTINATION),
            memory: ImageMemory::Own,
            sharing: Sharing::Exclusive,
        })
    };
    let defaults =
        [image(made, "cheddar::white", 1, 1)?, image(made, "cheddar::flat-normal", 1, 1)?];
    let mut scratch = Vec::new();
    let mut image_bytes = 8;
    for mips in 1..=LANE_MIPS {
        let width = 1 << (mips - 1);
        for _ in 0..scene.texture_lanes {
            scratch.push(image(made, "cheddar::texture-lane", width, mips)?);
            image_bytes += texel_bytes(width, 1, mips);
        }
    }
    let sampler = made.sampler(&resident::DEFAULT_SAMPLER)?;
    let (stages, skin) = match &scene.shaders {
        Some(shaders) => {
            let (stages, skin) = pipeline::make_scene(made.device, shaders)?;
            made.compute.extend(stages);
            made.compute.extend(skin);
            (Some(stages), skin)
        }
        None => (None, None),
    };
    let cull_stages = match scene.shaders.as_ref().and_then(|shaders| shaders.cull.as_ref()) {
        Some(shaders) => {
            let stages = pipeline::make_cull(made.device, shaders)?;
            made.compute.extend(stages);
            Some(stages)
        }
        None => None,
    };
    let first = scene.heap.texture_first();
    for (slot, &image) in (first..).zip(&defaults) {
        if let Err(error) = made.device.write_heap_slot(lactose_rhi_api::HeapSlot(slot), image) {
            if slot > first {
                let _ = made.device.clear_heap_slot(lactose_rhi_api::HeapSlot(first));
            }
            return Err(error);
        }
    }
    let capacity = Pool::ALL.map(|pool| match pool {
        Pool::DynamicSlots => u64::from(desc.instances),
        Pool::StaticSlots => u64::from(scene.static_instances),
        Pool::MeshRecords => u64::from(scene.mesh_records),
        Pool::Clusters => u64::from(scene.clusters),
        Pool::Vertices => u64::from(scene.vertices),
        Pool::IndexBytes => u64::from(scene.index_bytes),
        Pool::SkinVertices => u64::from(scene.skin_vertices),
        Pool::Materials => u64::from(scene.materials),
        Pool::Textures => u64::from(scene.textures),
        Pool::TextureBytes => scene.texture_bytes,
        Pool::Samplers => 32,
        Pool::Entries => u64::from(scene.entries),
        Pool::SkinnedVertices => u64::from(scene.skinned_vertices),
        Pool::PaletteBones => u64::from(scene.palette_bones),
        Pool::ArrivalBytes => u64::from(scene.arrival_bytes),
        // `with_g_buffer` gives the lights their capacity; a scene alone holds none.
        Pool::Lights => 0,
    });
    let objects = SceneObjects {
        tables,
        skinned,
        cull,
        stages,
        skin,
        cull_stages,
        defaults,
        scratch,
        samplers: vec![(resident::DEFAULT_SAMPLER, sampler)],
    };
    Ok(Scene::new(SceneParts {
        dynamic: desc.instances,
        statics: scene.static_instances,
        arrival_bytes: scene.arrival_bytes,
        lanes: scene.texture_lanes,
        heap: scene.heap,
        capacity,
        objects,
        regions,
        image_bytes,
        triangles: scene.triangles,
        entries: scene.entries,
        regions_count: desc.regions as usize,
    }))
}
