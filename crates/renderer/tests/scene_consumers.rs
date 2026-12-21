//! Compile-only: what each lane written against the GPU scene's facade writes, type-checked
//! and never run, since every deciding body is `todo!()`. One section for each consumer of
//! `README.md`, "What each consumer of the scene needs". They pin the surface: a change
//! that breaks one is a signature change to list.

#![allow(dead_code, unused_variables, missing_docs, clippy::too_many_arguments)]

use std::sync::Arc;
use std::time::Duration;

use lactose_asset_api::{Asset, AssetId, AssetRef, CookedAsset, Loader, UntypedHandle};
use lactose_core::{ErrorKind, Result, StableKey};
use lactose_ecs::{RegionId, WorldKind};
use lactose_math::render::RenderPosition;
use lactose_present_api::RenderTransform;
use lactose_render_graph::{BufferImport, CopyPassDecl, FrameDecl, RenderGraph};
use lactose_renderer::{
    Admission, BoneTransform, CameraLatch, ClusterRecord, CullBuffers, CullCounts, CullFrame,
    CullMargin, CullReport, CullShaders, DeclaredFrame, DrawEntry, DrawnInstance, FrameView,
    HeapLayout, InstancePlace, InstanceTurn, LatchedCamera, Material, MaterialLoader,
    MaterialRecord, MaterialTexture, MemoryReport, Mesh, MeshCluster, MeshLevel, MeshLoader,
    MeshPart, MeshRecord, Pipeline, PipelineRange, Pool, RegionArrival, RegionStatus, Renderer,
    RendererDesc, SceneDesc, SceneFrame, SceneInstance, SceneShaders, SceneStats, Shaders,
    SkinVertex, Slot, SlotRun, StaticBlock, StaticBlockLoader, StaticInstance, TagEntry, Texture,
    TextureFormat, TextureLoader, TextureUse, Vertex, ViewData, shader,
};
use lactose_rhi_api::{
    AddressMode, BufferCopy, BufferHandle, BufferState, CookedShader, Device, Extent, Filter,
    Format, QueueRole, SamplerDesc, Sharing, StateOn, TimelinePoint,
};
use lactose_task::JobContext;

const GRAPHICS: QueueRole = QueueRole::Graphics;

fn on<S>(state: S, queue: QueueRole) -> StateOn<S> {
    StateOn { state, queue }
}

/// The capacities of a small scene, with its stages.
fn scene_desc<'a>(shaders: Option<SceneShaders<'a>>) -> SceneDesc<'a> {
    let mut triangles = [0; Pipeline::COUNT];
    triangles[0] = 1 << 20;
    SceneDesc {
        static_instances: 450_000,
        mesh_records: 1024,
        clusters: 4096,
        vertices: 1 << 20,
        index_bytes: 1 << 20,
        skin_vertices: 1 << 16,
        materials: 256,
        textures: 256,
        texture_bytes: 64 << 20,
        entries: 1 << 20,
        triangles,
        // 256 characters of the walker's 4,864 cooked vertices.
        skinned_vertices: 256 * 4864,
        palette_bones: 256 * 64,
        arrival_bytes: 8 << 20,
        texture_lanes: 1,
        heap: HeapLayout { caller: 2, transients: 14 },
        shaders,
    }
}

// --- `scene-gen`, and a test-side builder: assets made in memory -----------------------

/// One triangle at one level in one pipeline, with one material.
fn a_mesh(material: AssetRef<Material>) -> Mesh {
    let vertex = |x: f32, y: f32| Vertex {
        position: [x, y, 0.0],
        normal: [0.0, 0.0, 1.0],
        uv: [x + 0.5, 0.5 - y],
    };
    Mesh {
        radius: 1.0,
        bones: 0,
        levels: vec![MeshLevel { switch: 0.0, parts: 1 }],
        parts: vec![MeshPart { pipeline: Pipeline::new(0).expect("no axis"), clusters: 1 }],
        clusters: vec![MeshCluster { vertices: 3, triangles: 1, material: 0 }],
        materials: vec![material],
        vertices: vec![vertex(0.0, 0.5), vertex(-0.5, -0.5), vertex(0.5, -0.5)],
        indices: vec![0, 1, 2],
        skin: Vec::new(),
    }
}

fn a_material(base: Option<AssetRef<Texture>>) -> Material {
    let sampler = SamplerDesc {
        magnify: Filter::Linear,
        minify: Filter::Linear,
        mip: Filter::Linear,
        address_u: AddressMode::Repeat,
        address_v: AddressMode::Repeat,
    };
    let mut textures = [None; 4];
    textures[TextureUse::BaseColour.index()] =
        base.map(|texture| MaterialTexture { texture, sampler });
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

fn a_texture() -> Texture {
    Texture {
        format: TextureFormat::Rgba8Srgb,
        width: 2,
        height: 2,
        mips: 2,
        texels: vec![255; 4 * 4 + 4],
    }
}

/// A block of `count` instances of one mesh, a cell apart.
fn a_block(mesh: AssetRef<Mesh>, count: u32) -> StaticBlock {
    let instance = |index: u32| StaticInstance {
        transform: RenderTransform {
            position: RenderPosition { cell: [index.cast_signed(), 0, 0], offset: [0.0; 3] },
            rotation: [0.0, 0.0, 0.0, 1.0],
        },
        mesh: 0,
        scale: 1.0,
    };
    StaticBlock { meshes: vec![mesh], instances: (0..count).map(instance).collect() }
}

/// A handle as the store would pin it: the version is the cooked bytes'.
fn handle<T: Asset>(
    id: AssetId,
    asset: T,
    bytes: Vec<u8>,
    dependencies: Vec<AssetId>,
) -> UntypedHandle {
    let version = CookedAsset::new::<T>(bytes, dependencies).version();
    UntypedHandle::new(id, version, asset)
}

/// A region's closed set: a texture, a material that samples it, a mesh and a block.
fn a_region_set(count: u32) -> Result<Vec<UntypedHandle>> {
    let ids = ["tex", "mat", "mesh", "block"].map(AssetId::from_name);
    let texture = a_texture();
    let material = a_material(Some(AssetRef::new(ids[0])));
    let mesh = a_mesh(AssetRef::new(ids[1]));
    let block = a_block(AssetRef::new(ids[2]), count);
    texture.validate()?;
    material.validate()?;
    mesh.validate()?;
    block.validate()?;
    Ok(vec![
        handle(ids[0], texture.clone(), texture.encode(), Vec::new()),
        handle(ids[1], material, material.encode(), vec![ids[0]]),
        handle(ids[2], mesh.clone(), mesh.encode(), vec![ids[1]]),
        handle(ids[3], block.clone(), block.encode(), vec![ids[2]]),
    ])
}

// --- `cook-mesh` and `cook-region`: the kinds' bytes ------------------------------------

/// A processor's last step, and the loader that reads its bytes back.
fn cook_round_trip(mesh: &Mesh, block: &StaticBlock) -> Result<()> {
    mesh.validate()?;
    let dependencies: Vec<AssetId> = mesh.materials.iter().map(|material| material.id()).collect();
    let cooked = CookedAsset::new::<Mesh>(mesh.encode(), dependencies.clone());
    let loaded: Mesh = MeshLoader.load(&mesh.encode(), &dependencies)?;
    assert!(loaded == *mesh);
    assert!(Mesh::decode(&mesh.encode())?.encode() == mesh.encode());
    assert!(Mesh::FORMAT_VERSION == 1 && Mesh::KIND != StaticBlock::KIND);

    let meshes: Vec<AssetId> = block.meshes.iter().map(|mesh| mesh.id()).collect();
    let loaded: StaticBlock = StaticBlockLoader.load(&block.encode(), &meshes)?;
    let material: Material = MaterialLoader.load(&a_material(None).encode(), &[])?;
    let texture: Texture = TextureLoader.load(&a_texture().encode(), &[])?;
    assert!(texture.bytes() == 20 && texture.format.device() == Format::Rgba8Srgb);
    Ok(())
}

// --- `scene-impl`: a renderer with a scene, a region's arrival and departure ------------

fn renderer_with_a_scene(
    device: Arc<dyn Device>,
    shaders: Shaders<'_>,
    scene: SceneShaders<'_>,
) -> Result<Renderer> {
    let desc =
        RendererDesc { instances: 50_000, rows: 100_000, regions: 3, shaders: Some(shaders) };
    Renderer::with_scene(device, &desc, &scene_desc(Some(scene)))
}

/// A region arrives: admitted whole or refused whole, then carried by the frames that
/// follow until nothing of it is pending.
fn a_region_arrives(renderer: &mut Renderer, region: RegionId) -> Result<Option<SlotRun>> {
    let assets = a_region_set(1000)?;
    let before: MemoryReport = renderer.memory();
    match renderer.admit(&RegionArrival { region, assets: &assets }) {
        Ok(Admission { block, bytes }) => {
            assert!(renderer.memory().pool(Pool::StaticSlots).used >= 1000);
            Ok(block)
        }
        Err(error) if error.kind() == ErrorKind::ResourceExhausted => {
            // Refused whole: every pool is as it was, and the refusal is counted. The
            // lights' is a frame's, which no arrival moves.
            let after = renderer.memory();
            let mut region = Pool::ALL.into_iter().filter(|&pool| pool != Pool::Lights);
            assert!(region.all(|pool| after.pool(pool).used == before.pool(pool).used));
            assert!(renderer.scene_stats().refused > 0);
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Whether everything a region brought is on the device.
fn arrived(renderer: &Renderer, region: RegionId) -> bool {
    matches!(renderer.region(region), Some(RegionStatus { pending: 0, .. }))
}

/// A region leaves, and every pool is back at its count.
fn a_region_leaves(renderer: &mut Renderer, region: RegionId, before: &MemoryReport) -> Result<()> {
    renderer.release(region)?;
    assert!(renderer.region(region).is_none());
    let after = renderer.memory();
    for pool in [Pool::StaticSlots, Pool::MeshRecords, Pool::Clusters, Pool::Vertices] {
        assert!(after.pool(pool).used == before.pool(pool).used);
    }
    assert!(renderer.release(region).is_err_and(|error| error.kind() == ErrorKind::NotFound));
    Ok(())
}

/// A frame of the renderer's with one of the scene's buffers copied to a readback.
fn frame_with_a_scene_readback(
    graph: &mut RenderGraph,
    ctx: &mut JobContext<'_>,
    renderer: &mut Renderer,
    target: lactose_render_graph::ImageImport<'_>,
    readback: BufferHandle,
    size: u64,
    extent: Extent,
    latch: &CameraLatch<'_>,
    pick: fn(&SceneFrame) -> Option<lactose_render_graph::BufferId>,
) -> Result<(TimelinePoint, LatchedCamera)> {
    renderer.prepare()?;
    let recorded = {
        let mut decl = FrameDecl::new(1);
        let target = decl.import_image(&target);
        let out = decl.import_buffer(&BufferImport {
            label: "scene, read back",
            buffer: readback,
            sharing: Sharing::Exclusive,
            initial: on(BufferState::Undefined, GRAPHICS),
            last: on(BufferState::HostRead, GRAPHICS),
            ready: None,
        });
        let view = FrameView { target, extent, fraction: 1.0 };
        let declared: DeclaredFrame = renderer.declare(&mut decl, &view)?;
        let scene: SceneFrame = declared.scene.expect("a renderer with a scene");
        if let Some(source) = pick(&scene) {
            decl.copy_pass(
                &CopyPassDecl {
                    label: "scene readback",
                    image_sources: &[],
                    image_destinations: &[],
                    buffer_sources: &[source],
                    buffer_destinations: &[out],
                },
                move |copy| {
                    let all = BufferCopy { source_offset: 0, destination_offset: 0, size };
                    copy.copy_buffer(source, out, &[all]);
                },
            );
        }
        let compiled = graph.compile(decl)?;
        // An arrival compiles no plan: the scene's frame has one shape.
        let fresh: bool = compiled.fresh();
        graph.record(compiled, ctx)?
    };
    let camera = renderer.latch(latch)?;
    match graph.submit(recorded) {
        Ok(point) => {
            renderer.submitted(point);
            Ok((point, camera))
        }
        Err(error) => {
            renderer.torn();
            Err(error)
        }
    }
}

/// The scatter's rule over the split record, and the vertex stage's, as the host states
/// them: what a readback of the streams is held to.
fn the_rules_over_the_streams(row: &lactose_renderer::StagingRow, block: &StaticBlock) {
    let mut instance = SceneInstance::of_static(&block.instances[0], 3);
    instance.scatter(lactose_renderer::ScatterEntry::TAKE_BASE, row);
    instance.tag(&TagEntry {
        slot: Slot::new(7),
        mesh: 3,
        skin: InstancePlace::NO_SKIN,
        scale: 1.0,
    });
    let place: [u8; 64] = instance.place.to_bytes();
    let turn: [u8; 32] = instance.turn.to_bytes();
    let read = (InstancePlace::from_bytes(&place), InstanceTurn::from_bytes(&turn));
    let centre: [f32; 3] = instance.place.centre(0.5, [0, 0, 0]);
    let drawn: Option<DrawnInstance> = instance.drawn(0.5, [0, 0, 0]);
    let moved: Option<[f32; 3]> = drawn.map(|drawn| drawn.apply([1.0, 0.0, 0.0]));
    instance.free();
    assert!(instance.place.flags & InstancePlace::LIVE == 0);
    let tables = (
        MeshRecord { radius: 1.0, levels: 1, flags: 0, vertex_first: 0 }.to_bytes(),
        ClusterRecord {
            vertex_first: 0,
            index_first: 0,
            first_triangle: 0,
            triangles: 1,
            material: 0,
            pipeline: 0,
        }
        .to_bytes(),
    );
}

// --- `cull`: the reference, the canary and the counters ----------------------------------

/// The reference's inputs: the view the latch wrote, computed again from what it read.
fn the_latched_view(latched: &LatchedCamera, latch: &CameraLatch<'_>, extent: Extent) -> ViewData {
    let range = 1500.0;
    let view = ViewData::orbit(
        latch.pivot,
        latched.yaw,
        latched.pitch,
        latch.boom,
        latch.projection,
        extent,
        range,
    );
    assert!(view.camera == latched.data);
    view
}

/// One instance against the reference: the device's outcome is the rule's, or the
/// instance lies within a boundary's margin of it, which the reference decides in `f64`.
fn an_instance_against_the_rule(
    view: &ViewData,
    place: &InstancePlace,
    mesh: &Mesh,
) -> (Option<u32>, CullMargin) {
    let switches: Vec<f32> = mesh.levels.iter().map(|level| level.switch).collect();
    let level: Option<u32> = view.cull(place, 0.5, mesh.radius, &switches);
    let margin: CullMargin = view.margin(place, mesh.radius);
    let (planes, distance): ([f32; 6], f32) = (margin.planes, margin.distance);
    let [nx, ny, nz, d] = view.planes[0];
    let eye: [f32; 3] = view.eye;
    let scale: f32 = view.lod_scale;
    (level, margin)
}

/// The canary: the cull's outputs filled by a frame of the test's own, which imports the
/// device's buffers from `Undefined` and so keeps what the renderer left in them.
fn fill_with_a_canary(decl: &mut FrameDecl<'_>, renderer: &Renderer, canary: BufferHandle) {
    let buffers: CullBuffers = renderer.cull_buffers().expect("a renderer with a cull");
    let import = |decl: &mut FrameDecl<'_>, label, buffer, last| {
        decl.import_buffer(&BufferImport {
            label,
            buffer,
            sharing: Sharing::Exclusive,
            initial: on(BufferState::Undefined, GRAPHICS),
            last: on(last, GRAPHICS),
            ready: None,
        })
    };
    let source = import(decl, "canary", canary, BufferState::CopySource);
    let compacted = import(decl, "compacted", buffers.compacted, BufferState::CopyDestination);
    let entries = import(decl, "entries", buffers.entries, BufferState::CopyDestination);
    let others = (buffers.counters, buffers.arguments);
}

/// What a readback of the cull's outputs is held to.
fn the_compacted_buffer_against_the_counters(
    scene: &SceneDesc<'_>,
    cull: &CullFrame,
    counters: &[u8; 144],
    entries: &[[u8; 16]],
    indices: &[u32],
) {
    let ranges = PipelineRange::table(&scene.triangles).expect("fewer than 2^32 indices");
    let counts = CullCounts::from_bytes(counters);
    let placed = counts.placed(scene.entries);
    for index in 0..Pipeline::COUNT as u32 {
        let pipeline = Pipeline::new(index).expect("below sixteen");
        let range = ranges[index as usize];
        let drawn = counts.drawn(pipeline, range);
        let dropped = counts.dropped(pipeline, range);
        // Drawn and reported sum to the reference's triangles for the pipeline.
        let total = drawn + dropped;
        let arguments = counts.arguments(pipeline, range);
        assert!(arguments.index_count == 3 * drawn && arguments.first_index == range.first_index);
        let offset = CullCounts::draw_offset(pipeline);
        let first = range.first_index as usize;
        for &index in &indices[first..first + 3 * drawn as usize] {
            let entry = DrawEntry::from_bytes(&entries[DrawEntry::index_entry(index) as usize]);
            let vertex = entry.vertex_first + DrawEntry::index_vertex(index);
            assert!(DrawEntry::index_entry(index) < placed);
        }
    }
    let [x, y, z] = counts.compaction(scene.entries);
    assert!(x == shader::COMPACT_ROW && z == 1);
    let lost = counts.clusters_dropped(scene.entries);
    let ids = (cull.counters, cull.entries, cull.arguments, cull.compacted, cull.report);
    let passes = (cull.cull, cull.compact, cull.reported);
}

fn cull_stages<'a>(
    reset: &'a CookedShader,
    cull: &'a CookedShader,
    finish: &'a CookedShader,
    compact: &'a CookedShader,
) -> CullShaders<'a> {
    CullShaders { reset, cull, finish, compact }
}

// --- `skin` and `pose`: the palette and the pre-pass's rule ------------------------------

/// `lactose-presentation` hands each posed character's palette over, once a frame, after
/// `open` and before `prepare`.
fn palettes(renderer: &mut Renderer, characters: &[(StableKey, Vec<BoneTransform>)]) -> Result<()> {
    for (key, bones) in characters {
        match renderer.palette(WorldKind::Client, *key, bones) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::ResourceExhausted => break,
            Err(error) => return Err(error),
        }
    }
    let stats: SceneStats = renderer.scene_stats();
    let skinned_and_not = (stats.palettes, stats.palettes_dropped, stats.unskinned);
    Ok(())
}

/// The pre-pass's output for a mesh under a palette, by the host: what `skin`'s readback
/// of `SceneFrame::skinned` is compared with.
fn skinned_by_the_host(mesh: &Mesh, palette: &[BoneTransform]) -> Vec<Vertex> {
    assert!(palette.len() == mesh.bones as usize);
    let bone = BoneTransform { rows: BoneTransform::IDENTITY.rows };
    let bytes: [u8; 48] = bone.to_bytes();
    mesh.vertices
        .iter()
        .zip(&mesh.skin)
        .map(|(vertex, skin): (&Vertex, &SkinVertex)| skin.apply(vertex, palette))
        .collect()
}

// --- `stream-design`: a region's arrival reaches the renderer's block --------------------

/// The streaming side's step for one region: hand the pinned set over when it is ready,
/// ask again when a pool was full, and tell the ring when the region is shown.
fn stream_step(
    renderer: &mut Renderer,
    region: RegionId,
    pinned: Option<&[UntypedHandle]>,
    leaving: bool,
) -> Result<bool> {
    if leaving {
        return renderer.release(region).map(|()| false);
    }
    match (renderer.region(region), pinned) {
        (Some(status), _) => Ok(status.pending == 0),
        (None, Some(assets)) => match renderer.admit(&RegionArrival { region, assets }) {
            Ok(_) => Ok(false),
            // A pool was full: nothing was taken, and the region is offered again once
            // another has left.
            Err(error) if error.kind() == ErrorKind::ResourceExhausted => Ok(false),
            Err(error) => Err(error),
        },
        (None, None) => Ok(false),
    }
}

// --- `recovery`: the scene rebuilt on a new device --------------------------------------

/// The regions the lost renderer held are admitted again on a renderer made for the new
/// device, from the handles the store still pins; the worlds' sinks are set again and the
/// next passes are full.
fn recover(
    lost: Renderer,
    device: Arc<dyn Device>,
    desc: &RendererDesc<'_>,
    scene: &SceneDesc<'_>,
    pinned: impl Fn(RegionId) -> Vec<UntypedHandle>,
) -> Result<Renderer> {
    let held: Vec<RegionId> = lost.regions().map(|(region, _)| region).collect();
    drop(lost);
    let mut renderer = Renderer::with_scene(device, desc, scene)?;
    for region in held {
        let assets = pinned(region);
        renderer.admit(&RegionArrival { region, assets: &assets })?;
    }
    Ok(renderer)
}

// --- `measure-m3`: the memory report and the frame's counts ------------------------------

fn memory_m3(renderer: &Renderer) -> Vec<(Pool, u64, u64, u64, u64)> {
    let report: MemoryReport = renderer.memory();
    let classes =
        (report.device_bytes, report.upload_bytes, report.readback_bytes, report.image_bytes);
    let cull: Option<CullReport> = renderer.cull_report();
    let overflowed = cull.is_some_and(|report| report.dropped.iter().any(|&count| count > 0));
    let ranges = report.compacted.map(|range| (range.capacity, range.peak));
    Pool::ALL
        .iter()
        .map(|&pool| {
            let used = report.pool(pool);
            (pool, used.capacity, used.used, used.peak, used.refused)
        })
        .collect()
}

// --- `lighting-design`: what the geometry pass is written over ---------------------------

/// The scene's side of the geometry pass: the buffers a pipeline's draw names, the block
/// its vertex stage declares the head of, and the record its fragment stage reads.
fn the_geometry_pass_inputs(declared: &DeclaredFrame, heap: HeapLayout) {
    let Some(scene) = declared.scene else { return };
    let Some(cull) = scene.cull else { return };
    let by_address = (scene.vertices, scene.skinned, scene.clusters, scene.materials, cull.entries);
    let bound = (cull.compacted, cull.arguments, declared.camera);
    let head: u32 = shader::GEOMETRY_PUSH_BYTES;
    let first_texture_slot: u32 = heap.texture_first();
    let word: u32 = MaterialRecord::texture_word(first_texture_slot, 0);
    let record = MaterialRecord {
        base_colour: [1.0; 4],
        emissive: [0.0; 3],
        alpha_cutoff: 0.5,
        metallic: 0.0,
        roughness: 1.0,
        normal_scale: 1.0,
        occlusion: 1.0,
        textures: [word; 4],
        surface: 0,
    };
    let bytes: [u8; 72] = record.to_bytes();
    let deadline = Duration::from_secs(5);
}
