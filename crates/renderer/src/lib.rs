//! The minimal renderer (architecture sections 5.3, 12.4 and 12.5; the milestone 2 plan,
//! decision 5.4): the render slot table keyed by `StableKey`, the staging ring that extract
//! and the remote upload write and nothing reads on the host, the scatter that moves a
//! frame's rows into the persistent place, turn and base streams, triangles drawn by
//! instance from those streams, the orbit camera latched before the submit, and the trait
//! through which another crate adds passes to the frame. It reaches a device through
//! `lactose-rhi-api` and a frame through `lactose-render-graph`, and names no backend.
//!
//! **Status: implemented, proved on the null backend and on Vulkan devices.** `README.md` is
//! the contract, and every sentence under "Behaviour the signatures cannot express" is one a
//! dependent crate may rely on.
//!
//! # Where to start
//!
//! - [`Renderer`] owns the buffers, the pipelines and the [`SlotTable`]. A frame goes
//!   through [`open`](Renderer::open), the writers, [`prepare`](Renderer::prepare),
//!   [`declare`](Renderer::declare), [`latch`](Renderer::latch) and
//!   [`submitted`](Renderer::submitted).
//! - [`ExtractSink`] is the `InstanceSink` extract writes a world's instances through;
//!   [`RemoteWriter`] is what the presentation schedule writes remote instances through.
//!   Neither offers a read.
//! - [`ScatterBatch`], [`ScatterEntry`], [`StagingRow`] and [`SceneInstance`] are what the
//!   scatter is given and what it leaves, with its rule as a function of the host.
//! - [`CameraData`] is the latched camera, and [`CameraData::orbit`] the one statement of
//!   how it is computed.
//! - [`RenderFeature`] is the pass-provider trait; [`graph`] re-exports what a provider
//!   names, for the crates `crate-tiers.toml` gives this crate alone.
//! - [`shader`] is the interface the three cooked shaders are written against.
//!
//! # One frame
//!
//! ```no_run
//! use lactose_core::Result;
//! use lactose_input_host::LatestSample;
//! use lactose_math::render::RenderPosition;
//! use lactose_render_graph::{FrameDecl, ImageImport, RenderGraph};
//! use lactose_renderer::{CameraLatch, FrameView, Opened, Projection, Renderer};
//! use lactose_rhi_api::{
//!     Extent, ImageHandle, ImageState, QueueRole, Sharing, StateOn, TimelinePoint,
//! };
//! use lactose_task::JobContext;
//!
//! /// Prepare, declare, compile, record, latch and submit: the frame's point.
//! fn submit_frame(
//!     renderer: &mut Renderer,
//!     graph: &mut RenderGraph,
//!     ctx: &mut JobContext<'_>,
//!     target: ImageHandle,
//!     extent: Extent,
//!     pivot: RenderPosition,
//!     input: &LatestSample,
//! ) -> Result<TimelinePoint> {
//!     // Extract's passes and the remote upload have written the open region. A kind
//!     // lost, or rows of a kind dropped or unplaced, the frame answers with a full pass
//!     // of that world (`README.md`, "What each consumer needs").
//!     let _counts = renderer.prepare()?;
//!
//!     let mut decl = FrameDecl::new(1);
//!     let on_graphics = |state| StateOn { state, queue: QueueRole::Graphics };
//!     let target = decl.import_image(&ImageImport {
//!         label: "target",
//!         image: target,
//!         mips: 1,
//!         layers: 1,
//!         sharing: Sharing::Exclusive,
//!         initial: on_graphics(ImageState::Undefined),
//!         last: on_graphics(ImageState::ColourAttachment),
//!         handoff: None,
//!         ready: None,
//!     });
//!     renderer.declare(&mut decl, &FrameView { target, extent, fraction: 0.5 })?;
//!     let compiled = graph.compile(decl)?;
//!     let recorded = graph.record(compiled, ctx)?;
//!
//!     // The latch: the newest yaw and pitch, read inside the call, after every pass is
//!     // recorded and immediately before the submit, at the extent declared above.
//!     let projection = Projection { fov_y: 1.0, near: 0.1, far: 1000.0 };
//!     renderer.latch(&CameraLatch { pivot, input, boom: 4.0, projection })?;
//!     graph.submit(recorded)
//! }
//!
//! /// The frame's first step, before its writers run, made again after a frame that
//! /// failed: a region open, or the point the frame waits for, on its own thread and off
//! /// the frame-critical workers, before it calls this again.
//! fn open(
//!     renderer: &mut Renderer,
//!     graph: &mut RenderGraph,
//!     ctx: &mut JobContext<'_>,
//! ) -> Result<Option<TimelinePoint>> {
//!     loop {
//!         match renderer.open()? {
//!             Opened::Ready => return Ok(None),
//!             Opened::Wait(point) => return Ok(Some(point)),
//!             // After torn frames alone: a frame with no pass still signals a point.
//!             Opened::Unsubmitted => {
//!                 let empty = graph.compile(FrameDecl::new(1))?;
//!                 let recorded = graph.record(empty, ctx)?;
//!                 renderer.submitted(graph.submit(recorded)?);
//!             }
//!         }
//!     }
//! }
//!
//! /// The frame's last steps, once its writers have run: the renderer is told how the
//! /// frame ended, whichever step failed, and the next frame begins with `open` either
//! /// way. `torn` does nothing where no frame was prepared.
//! fn frame(
//!     renderer: &mut Renderer,
//!     graph: &mut RenderGraph,
//!     ctx: &mut JobContext<'_>,
//!     target: ImageHandle,
//!     extent: Extent,
//!     pivot: RenderPosition,
//!     input: &LatestSample,
//! ) -> Result<TimelinePoint> {
//!     match submit_frame(renderer, graph, ctx, target, extent, pivot, input) {
//!         Ok(point) => {
//!             renderer.submitted(point);
//!             Ok(point)
//!         }
//!         Err(error) => {
//!             renderer.torn();
//!             Err(error)
//!         }
//!     }
//! }
//! ```

#![forbid(unsafe_code)]

mod arena;
mod batch;
mod camera;
mod cooked;
mod cull;
mod feature;
mod frame;
mod gbuffer;
mod key;
mod light;
#[cfg(all(test, feature = "loom"))]
mod models;
mod pipeline;
mod records;
mod resident;
mod scatter;
mod scene;
pub mod shader;
mod skin;
mod slots;
mod staging;
mod sync;

/// What a pass provider names from `lactose-render-graph`, re-exported so that a crate
/// `crate-tiers.toml` allows this crate and not that one (`lactose-terrain`,
/// `lactose-debug-ui`) can implement [`RenderFeature`](crate::RenderFeature), and the
/// graph itself ([`RenderGraph`](graph::RenderGraph), [`GraphDesc`](graph::GraphDesc)),
/// so that a provider's tests record and submit a frame through this module alone. Each
/// item is the render graph's own, under its own contract
/// (`crates/render-graph/README.md`).
pub mod graph {
    pub use lactose_render_graph::{
        BufferAccess, BufferId, BufferImport, BufferUse, ColourUse, ComputePassDecl,
        ComputeRecorder, CopyPassDecl, CopyRecorder, DepthUse, FrameDecl, GraphDesc, ImageId,
        ImageImport, PassId, RenderGraph, RenderPassDecl, RenderRecorder, TransientImage,
    };
}

pub use camera::{CameraData, CameraLatch, LatchedCamera, Projection};
pub use cooked::{
    Material, MaterialLoader, MaterialTexture, Mesh, MeshCluster, MeshLevel, MeshLoader, MeshPart,
    StaticBlock, StaticBlockLoader, StaticInstance, Texture, TextureFormat, TextureLoader,
    TextureUse,
};
pub use cull::{CullCounts, CullMargin, CullReport, ViewData};
pub use feature::{FeatureView, RenderFeature};
pub use frame::{DeclaredFrame, FrameStats, FrameView, LOG_TARGET, Opened, Renderer, RendererDesc};
pub use gbuffer::{
    ColourTargets, GBufferDesc, GBufferFrame, GBufferTexel, GeometryDraws, GeometryRecorder,
    LightingFrame, LightingShaders, MotionView, PassType, StagePair, SurfaceInput, SurfaceSample,
    Target,
};
pub use light::{
    LIT_TOLERANCE, LightBin, LightHeader, LightRecord, LightSet, LightStats, PlacedLight,
};
pub use records::{
    ClusterRecord, DrawEntry, DrawnInstance, InstancePlace, InstanceTurn, LevelRecord,
    MaterialRecord, MeshRecord, PartRecord, Pipeline, PipelineRange, SceneInstance, SkinVertex,
    TagEntry, Vertex,
};
pub use scatter::{BatchRange, CellTransform, ScatterBatch, ScatterEntry, StagingRow};
pub use scene::{
    Admission, CullBuffers, CullFrame, HeapLayout, MemoryReport, Pool, PoolUse, RegionArrival,
    RegionIter, RegionStatus, SceneDesc, SceneFrame, SceneStats, SlotRun,
};
pub use shader::{CullShaders, SceneShaders, Shaders};
pub use skin::BoneTransform;
pub use slots::{Slot, SlotHolder, SlotIter, SlotTable};
pub use staging::{ExtractSink, RemoteWriter};

// What the contract promises at the type level, so that the implementation cannot lose it
// silently (`README.md`, "Concurrency" and "Formats").
const _: () = {
    use lactose_present_api::{InstanceSink, RenderTransform};
    use lactose_rhi_api::{Format, PUSH_BYTES_MAX};

    const fn send_sync<T: ?Sized + Send + Sync>() {}
    const fn owned<T: Send + Sync + 'static>() {}
    const fn send<T: Send>() {}
    const fn plain<T: Copy + Send + Sync + 'static>() {}
    // What `ExtractState::set_sink` takes in a box, and `World::insert_service` holds.
    const fn sink<T: InstanceSink + 'static>() {}

    // The renderer sits in a world's resource or behind a `dyn` object the frame is
    // driven through, and is handed from the job that prepares to the job that latches.
    owned::<Renderer>();
    // A sink is boxed into a world's extract state, and its `write` is called from
    // extract's forked jobs through `&self`.
    owned::<ExtractSink>();
    sink::<ExtractSink>();
    // The slot table is read by reference from any job of the render side.
    owned::<SlotTable>();
    // A provider is boxed into the renderer, and its recorders borrow it on the
    // recording jobs. Naming `dyn RenderFeature` is also what holds the trait to being
    // usable as a trait object.
    send_sync::<dyn RenderFeature>();
    owned::<Box<dyn RenderFeature>>();

    // The remote writer is shared by the presentation schedule's jobs, whatever it
    // borrows. The parameter is there to name the lifetime: the assertion holds for every
    // `'r`, not for `'static` alone.
    const fn borrowed<'r>(_: std::marker::PhantomData<&'r ()>) {
        send_sync::<RemoteWriter<'r>>();
        send_sync::<ScatterBatch<'r>>();
        send_sync::<SlotIter<'r>>();
        send_sync::<RegionIter<'r>>();
        // A provider's draws are collected on the declaring job and recorded on the job
        // that records the geometry pass: the collection is handed from one to the other,
        // and holds only what is `Send`.
        send::<GeometryDraws<'r>>();
    }
    borrowed(std::marker::PhantomData);

    // What a frame is given and what it reports is plain data.
    plain::<Slot>();
    plain::<SlotHolder>();
    plain::<StagingRow>();
    plain::<ScatterEntry>();
    plain::<CellTransform>();
    plain::<BatchRange>();
    plain::<ScatterBatch<'static>>();
    plain::<CameraData>();
    plain::<LatchedCamera>();
    plain::<Projection>();
    plain::<CameraLatch<'static>>();
    plain::<FrameView>();
    plain::<FeatureView>();
    plain::<DeclaredFrame>();
    plain::<FrameStats>();
    plain::<Opened>();
    plain::<RendererDesc<'static>>();
    plain::<Shaders<'static>>();
    // The scene's records, descriptions and reports are plain data too.
    plain::<Pipeline>();
    plain::<InstancePlace>();
    plain::<InstanceTurn>();
    plain::<SceneInstance>();
    plain::<DrawnInstance>();
    plain::<TagEntry>();
    plain::<MeshRecord>();
    plain::<LevelRecord>();
    plain::<PartRecord>();
    plain::<ClusterRecord>();
    plain::<DrawEntry>();
    plain::<MaterialRecord>();
    plain::<Vertex>();
    plain::<SkinVertex>();
    plain::<BoneTransform>();
    plain::<PipelineRange>();
    plain::<ViewData>();
    plain::<CullCounts>();
    plain::<CullReport>();
    plain::<HeapLayout>();
    plain::<SceneDesc<'static>>();
    plain::<SceneShaders<'static>>();
    plain::<CullShaders<'static>>();
    plain::<RegionArrival<'static>>();
    plain::<Admission>();
    plain::<RegionStatus>();
    plain::<SlotRun>();
    plain::<SceneStats>();
    plain::<Pool>();
    plain::<PoolUse>();
    plain::<MemoryReport>();
    plain::<SceneFrame>();
    plain::<CullFrame>();
    plain::<CullBuffers>();
    plain::<MeshLevel>();
    plain::<MeshPart>();
    plain::<MeshCluster>();
    plain::<Material>();
    plain::<MaterialTexture>();
    plain::<TextureUse>();
    plain::<TextureFormat>();
    plain::<StaticInstance>();
    plain::<MeshLoader>();
    plain::<MaterialLoader>();
    plain::<TextureLoader>();
    plain::<StaticBlockLoader>();
    // The G-buffer's and the lights' descriptions, records and reports are plain data.
    plain::<PassType>();
    plain::<Target>();
    plain::<ColourTargets>();
    plain::<SurfaceSample>();
    plain::<SurfaceInput>();
    plain::<GBufferTexel>();
    plain::<MotionView>();
    plain::<StagePair<'static>>();
    plain::<GBufferDesc<'static>>();
    plain::<LightingShaders<'static>>();
    plain::<GBufferFrame>();
    plain::<LightingFrame>();
    plain::<PlacedLight>();
    plain::<LightSet<'static>>();
    plain::<LightStats>();
    plain::<LightHeader>();
    plain::<LightRecord>();
    plain::<LightBin>();
    // A cooked asset is shared by every reader of the store's table, and a loader runs
    // on the store's workers: `Asset` and `Loader` ask for both, and naming them here
    // keeps the four kinds held to it.
    const fn asset<T: lactose_asset_api::Asset>() {}
    const fn loader<T: lactose_asset_api::Loader>() {}
    asset::<Mesh>();
    asset::<Material>();
    asset::<Texture>();
    asset::<StaticBlock>();
    loader::<MeshLoader>();
    loader::<MaterialLoader>();
    loader::<TextureLoader>();
    loader::<StaticBlockLoader>();

    // The formats of `README.md`, "Formats": a placement is forty bytes, and each record
    // is the size the shaders step by.
    assert!(size_of::<RenderTransform>() == 40);
    assert!(size_of::<Slot>() == 4);
    assert!(StagingRow::BYTES == 40 + 8);
    assert!(ScatterEntry::BYTES == 12);
    assert!(CameraData::BYTES == 64 + 16);
    // The scene's records, each the size its shaders step by (`README.md`, "The scene's shader
    // interface"). The
    // cull reads one line of 64 bytes for an instance (decision 5.7).
    assert!(InstancePlace::BYTES == 2 * 24 + 4 * 4);
    assert!(InstancePlace::BYTES == 64);
    assert!(InstanceTurn::BYTES == 2 * 16);
    assert!(SceneInstance::BASE_BYTES as usize == size_of::<RenderTransform>());
    assert!(TagEntry::BYTES == 16);
    assert!(MeshRecord::BYTES == 16 && LevelRecord::BYTES == 16 && PartRecord::BYTES == 16);
    assert!(ClusterRecord::BYTES == 6 * 4);
    assert!(DrawEntry::BYTES == 4 * 4);
    assert!(MaterialRecord::BYTES == 12 * 4 + 4 * 4 + 2 * 4);
    assert!(Vertex::BYTES == 8 * 4);
    assert!(SkinVertex::BYTES == 8);
    assert!(BoneTransform::BYTES == 12 * 4);
    assert!(PipelineRange::BYTES == 8);
    assert!(ViewData::BYTES == CameraData::BYTES + 4 * 4 + 6 * 16 + 4 * 4);
    assert!(CullCounts::BYTES == (2 * Pipeline::COUNT as u32 + 4) * 4);
    assert!(CullCounts::ARGUMENT_BYTES == 16 + 16 * 20);
    assert!(Pipeline::COUNT == 16);
    // A cluster's triangles are one workgroup of the compaction, its vertices are what an
    // index's low bits name, and a local index is a byte.
    assert!(shader::CLUSTER_TRIANGLES <= lactose_rhi_api::WORKGROUP_INVOCATIONS_MAX);
    assert!(shader::CLUSTER_VERTICES == 1 << shader::INDEX_VERTEX_BITS);
    assert!(shader::CLUSTER_VERTICES <= 256);
    assert!(shader::CULL_GROUP <= lactose_rhi_api::WORKGROUP_INVOCATIONS_MAX);
    assert!(shader::SKIN_GROUP <= lactose_rhi_api::WORKGROUP_INVOCATIONS_MAX);
    // No compacted index is the restart value, and the compaction's dispatch stays within
    // the least group count in both dimensions at a full entry table.
    assert!(DrawEntry::index(shader::ENTRIES_MAX - 1, shader::CLUSTER_VERTICES - 1) < u32::MAX);
    assert!(shader::COMPACT_ROW <= 65535);
    assert!(shader::ENTRIES_MAX.div_ceil(shader::COMPACT_ROW) <= 65535);
    // A texture word holds any heap slot the renderer accepts, and a texture's mips are
    // its longest side's full chain at most.
    assert!(MaterialRecord::SLOT_BITS == 24);
    assert!(Texture::MIPS_MAX == Texture::SIDE_MAX.ilog2() + 1);
    assert!(Mesh::BONES_MAX == 256);
    // Every scene push block fits every backend's.
    assert!(shader::TAG_PUSH_BYTES <= PUSH_BYTES_MAX);
    assert!(shader::VACATE_PUSH_BYTES <= PUSH_BYTES_MAX);
    assert!(shader::RESET_PUSH_BYTES <= PUSH_BYTES_MAX);
    assert!(shader::CULL_PUSH_BYTES <= PUSH_BYTES_MAX);
    assert!(shader::FINISH_PUSH_BYTES <= PUSH_BYTES_MAX);
    assert!(shader::COMPACT_PUSH_BYTES <= PUSH_BYTES_MAX);
    assert!(shader::GEOMETRY_PUSH_BYTES <= PUSH_BYTES_MAX);
    assert!(shader::SKIN_PUSH_BYTES <= PUSH_BYTES_MAX);
    // The G-buffer and the lights (`README.md`, "The G-buffer", "Lights" and "The bins").
    // The pass types by the axes are the 48 pipelines of architecture section 12.5.
    assert!(PassType::PIPELINES == 48);
    // The G-buffer's bytes are its five formats' texels, and with the lit target's four
    // they are a pixel's colour: 32 bytes, the least any Apple GPU family allows a pass's
    // colour attachments together, and the most the M1 holds in a tile of 32 by 32
    // (`README.md`, "The G-buffer"). A format that takes it past 32 fails here, whichever
    // half it is of: one of the five's by the sum, and the lit target's by the last two
    // lines, since the sum is 32 with either format `Target::lit_format` takes and the
    // 16-bit float one, the only format of more than four bytes, is refused. The other
    // formats it refuses change no byte and are `tests/lit_values.rs`' to hold.
    {
        let mut bytes = 0;
        let mut at = 0;
        while at < Target::G_BUFFER.len() {
            bytes += Target::G_BUFFER[at].format(Format::Rgba8Unorm).texel_bytes();
            assert!(Target::G_BUFFER[at].index() == at as u32 + 1);
            at += 1;
        }
        assert!(bytes == Target::G_BUFFER_BYTES);
        assert!(bytes + Format::Rgba8Unorm.texel_bytes() == 32);
        assert!(bytes + Format::Bgra8Unorm.texel_bytes() == 32);
        assert!(!Target::lit_format(Format::Rgba16Float));
    }
    assert!(Target::DEPTH_BYTES == Format::Depth32Float.texel_bytes());
    // The masks name the attachments by their numbers: the lit target is zero and the
    // G-buffer's five are one to five.
    assert!(Target::LIT_MASK == 1 << Target::Lit.index());
    assert!(Target::G_BUFFER_MASK == (1 << Target::COUNT) - 2);
    assert!(Target::ALL.len() == Target::COUNT && Target::G_BUFFER.len() + 1 == Target::COUNT);
    // A shading model is a whole number a half float holds exactly: below 2^11.
    assert!(SurfaceSample::MODELS == 1 << 11);
    // The lit camera buffer is the view and then the motion's record, whose first bytes
    // are a camera's.
    assert!(MotionView::BYTES == CameraData::BYTES + 2 * 4);
    assert!(MotionView::VIEW_BYTES == 208 + 88);
    assert!(LightHeader::BYTES == 32);
    assert!(LightRecord::BYTES == size_of::<RenderTransform>() as u32 - 16 + 10 * 4);
    assert!(LightRecord::BYTES == 64);
    assert!(LightBin::BYTES == 128 && LightBin::COUNT == 13_824);
    assert!(LightBin::TABLE_BYTES == 1_769_472);
    assert!(LightBin::index(31, 17, 23) == LightBin::COUNT - 1);
    // A bin's slice is the distance's bits with no subtraction below zero: the client's
    // near plane, 0.1 m, and the last float below 0.125 m are slice 0, as every distance
    // below `NEAREST` is, and the last slice begins at 384 m.
    assert!(LightBin::slice(0.1) == 0);
    assert!(LightBin::slice(f32::from_bits(0.125_f32.to_bits() - 1)) == 0);
    assert!(LightBin::slice(0.125) == 0 && LightBin::slice(LightBin::NEAREST) == 1);
    assert!(LightBin::slice(f32::MIN_POSITIVE) == 0 && LightBin::slice(0.0) == 0);
    assert!(LightBin::slice(384.0) == LightBin::SLICES - 1);
    assert!(LightBin::slice(f32::MAX) == LightBin::SLICES - 1);
    // The lights a frame is handed are the sixteenth pool, after the scene's fifteen.
    assert!(Pool::COUNT == 16 && Pool::Lights as usize == Pool::COUNT - 1);
    // The binning is one invocation for a bin, in whole workgroups within the least
    // group count.
    assert!(shader::BIN_GROUP <= lactose_rhi_api::WORKGROUP_INVOCATIONS_MAX);
    assert!(LightBin::COUNT.is_multiple_of(shader::BIN_GROUP));
    assert!(LightBin::COUNT / shader::BIN_GROUP <= 65535);
    // Every lighting push block fits every backend's, and a forward stage's is the
    // geometry pass's head, two addresses and the target's two sides.
    assert!(shader::FORWARD_PUSH_BYTES <= PUSH_BYTES_MAX);
    assert!(shader::FORWARD_PUSH_BYTES == shader::GEOMETRY_PUSH_BYTES + 2 * 8 + 2 * 4);
    assert!(shader::FORWARD_PUSH_BYTES.is_multiple_of(8));
    assert!(shader::BIN_PUSH_BYTES <= PUSH_BYTES_MAX);
    assert!(shader::LIGHTING_PUSH_BYTES <= PUSH_BYTES_MAX);
    assert!(shader::AXES_CONSTANT != shader::CELL_SIZE_CONSTANT);
    // The pipeline axes are distinct bits, and all four make the last pipeline.
    assert!(
        Pipeline::ALPHA_TESTED
            | Pipeline::TWO_SIDED
            | Pipeline::SKINNED
            | Pipeline::VERTEX_DEFORMED
            == Pipeline::COUNT as u32 - 1
    );
    // Both push blocks fit every backend's.
    assert!(shader::SCATTER_PUSH_BYTES <= PUSH_BYTES_MAX);
    assert!(shader::TRIANGLE_PUSH_BYTES <= PUSH_BYTES_MAX);
    // An entry's flags are distinct bits.
    assert!(ScatterEntry::FREE & ScatterEntry::TAKE_BASE == 0);
    assert!(ScatterEntry::FREE & ScatterEntry::HAS_BASE == 0);
    assert!(ScatterEntry::TAKE_BASE & ScatterEntry::HAS_BASE == 0);
};
