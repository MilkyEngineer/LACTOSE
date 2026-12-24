//! The GPU scene's host side (`README.md`, from "The scene" on): the pools and what holds
//! each range, the regions held, the queue of bytes frames have yet to carry, and what one
//! frame packs, tags and vacates. Every device object the scene made is here, and
//! [`crate::Renderer`]'s drop destroys them.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use lactose_asset_api::{Asset, AssetHandle, AssetId, AssetVersion};
use lactose_core::{Error, ErrorKind, Result, StableKey};
use lactose_ecs::{RegionId, WorldKind};
use lactose_rhi_api::{
    AddressMode, BufferCopy, BufferHandle, BufferImageCopy, ComputePipelineHandle, Device, Extent,
    Filter, HeapSlot, ImageDesc, ImageHandle, ImageMemory, ImageUsage, Rect, SamplerDesc,
    SamplerIndex, Sharing,
};

use crate::arena::{self, Ranges};
use crate::cooked::{Material, Mesh, StaticBlock, Texture, TextureFormat, TextureUse};
use crate::cull::{CullCounts, CullReport};
use crate::key::KeyBits;
use crate::records::{
    ClusterRecord, InstancePlace, LevelRecord, MaterialRecord, MeshRecord, PartRecord,
    PipelineRange, SceneInstance, TagEntry,
};
use crate::scatter::ScatterEntry;
use crate::scene::{
    Admission, HeapLayout, MemoryReport, Pool, PoolUse, RegionArrival, RegionStatus, SceneDesc,
    SceneStats, SlotRun,
};
use crate::skin::BoneTransform;
use crate::slots::{Slot, SlotHolder, SlotTable};

/// The tables and pools an arrival's bytes are copied into, and the two streams a block's
/// lines are: the buffer destinations of the arrivals pass, in its order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Table {
    Meshes,
    Clusters,
    Vertices,
    Indices,
    Skins,
    Materials,
    Places,
    Turns,
}

impl Table {
    pub(crate) const COUNT: usize = 8;
    /// The six that the first frame's seed writes.
    pub(crate) const SEEDED: usize = 6;
}

/// The mips a texture lane is for range over these counts.
pub(crate) const LANE_MIPS: u32 = Texture::MIPS_MAX;

/// The pools whose units are ranges of a buffer or of the heap, in [`Pool::ALL`]'s order.
const RANGED: [Pool; 9] = [
    Pool::StaticSlots,
    Pool::MeshRecords,
    Pool::Clusters,
    Pool::Vertices,
    Pool::IndexBytes,
    Pool::SkinVertices,
    Pool::Materials,
    Pool::Textures,
    Pool::SkinnedVertices,
];

const fn ranged(pool: Pool) -> usize {
    match pool {
        Pool::StaticSlots => 0,
        Pool::MeshRecords => 1,
        Pool::Clusters => 2,
        Pool::Vertices => 3,
        Pool::IndexBytes => 4,
        Pool::SkinVertices => 5,
        Pool::Materials => 6,
        Pool::Textures => 7,
        Pool::SkinnedVertices => 8,
        _ => usize::MAX,
    }
}

/// Every pool's counts, and the ranges of those that have them.
pub(crate) struct Pools {
    ranges: [Ranges; RANGED.len()],
    /// The pools without ranges, by [`Pool`]'s index; the ranged ones' entries are unused.
    counts: [PoolUse; Pool::COUNT],
}

impl Pools {
    fn new(capacity: impl Fn(Pool) -> u64) -> Self {
        let mut counts = [PoolUse::default(); Pool::COUNT];
        for pool in Pool::ALL {
            counts[pool as usize].capacity = capacity(pool);
        }
        Self { ranges: RANGED.map(|pool| Ranges::new(capacity(pool))), counts }
    }

    pub(crate) fn ranges(&self, pool: Pool) -> &Ranges {
        &self.ranges[ranged(pool)]
    }

    fn ranges_mut(&mut self, pool: Pool) -> &mut Ranges {
        &mut self.ranges[ranged(pool)]
    }

    fn counts(&self, pool: Pool) -> PoolUse {
        if RANGED.contains(&pool) { self.ranges(pool).counts() } else { self.counts[pool as usize] }
    }

    fn counts_mut(&mut self, pool: Pool) -> &mut PoolUse {
        if RANGED.contains(&pool) {
            self.ranges_mut(pool).counts_mut()
        } else {
            &mut self.counts[pool as usize]
        }
    }
}

/// The device objects of the scene, but the regions' and the images of textures.
pub(crate) struct SceneObjects {
    /// The mesh table, the cluster table, the vertex pool, the index pool, the skin pool
    /// and the material table, by [`Table`]'s order.
    pub(crate) tables: [BufferHandle; Table::SEEDED],
    /// The skinning pre-pass's output.
    pub(crate) skinned: BufferHandle,
    /// The cull's outputs and the range table, where the renderer has the cull's stages.
    pub(crate) cull: Option<CullObjects>,
    /// The tag and vacate stages, where the renderer was made with the scene's.
    pub(crate) stages: Option<[ComputePipelineHandle; 2]>,
    /// The skinning pre-pass's stage, where the renderer was made with it.
    pub(crate) skin: Option<ComputePipelineHandle>,
    /// The reset's, the cull's, the finish's and the compaction's pipelines, where the
    /// renderer has the cull's stages.
    pub(crate) cull_stages: Option<[ComputePipelineHandle; 4]>,
    /// The white texture and the flat normal.
    pub(crate) defaults: [ImageHandle; 2],
    /// The images a texture lane no texture takes names: `lanes` of each mip count from
    /// one, by `(mips - 1) * lanes + lane`.
    pub(crate) scratch: Vec<ImageHandle>,
    /// Every sampler the scene made, the default first: kept until the renderer drops.
    pub(crate) samplers: Vec<(SamplerDesc, SamplerIndex)>,
}

/// The cull's one set of outputs and its range table.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CullObjects {
    pub(crate) counters: BufferHandle,
    pub(crate) entries: BufferHandle,
    pub(crate) arguments: BufferHandle,
    pub(crate) compacted: BufferHandle,
    pub(crate) ranges: BufferHandle,
}

/// One region of the ring's buffers of the scene.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SceneRegion {
    /// `arrival_bytes` the frame packs, and four zero bytes after them, the seed's source.
    pub(crate) arrival: BufferHandle,
    /// The tag batch.
    pub(crate) tags: BufferHandle,
    /// The palettes.
    pub(crate) palettes: BufferHandle,
    /// The cull's report, where the renderer has the cull's stages.
    pub(crate) report: Option<BufferHandle>,
}

/// What a texture of the scene is.
struct TextureEntry {
    version: AssetVersion,
    holders: u32,
    /// The heap slot, absolute.
    slot: u32,
    image: ImageHandle,
    bytes: u64,
    /// Whether a frame's `prepare` has written the slot.
    written: bool,
}

struct MaterialEntry {
    version: AssetVersion,
    holders: u32,
    record: u32,
}

/// What a mesh of the scene holds of each pool: `(first, length)` in the pool's units.
struct MeshEntry {
    version: AssetVersion,
    holders: u32,
    records: (u64, u64),
    clusters: (u64, u64),
    vertices: (u64, u64),
    indices: (u64, u64),
    skins: (u64, u64),
    /// `Mesh::bones`.
    bones: u32,
    /// The pipelines its parts name, a bit for each by `Pipeline::index`.
    pipelines: u32,
    /// From the `prepare` whose frame carries the mesh's last byte.
    resident: bool,
}

/// A region the renderer holds.
struct HeldRegion {
    /// Its place among the `admit`s: the older region is the lower.
    order: u64,
    block: Option<SlotRun>,
    textures: Vec<AssetId>,
    materials: Vec<AssetId>,
    meshes: Vec<AssetId>,
}

/// What a queued item is of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Of {
    Defaults,
    Texture(AssetId),
    Material(AssetId),
    Mesh(AssetId),
    Block(RegionId),
}

/// Where a segment's bytes go.
#[derive(Clone, Copy, Debug)]
enum Target {
    Table(Table),
    /// A texture's image, every mip in one copy. `texture` is `None` for a default.
    Image {
        image: ImageHandle,
        width: u32,
        height: u32,
        mips: u32,
        texture: Option<AssetId>,
    },
    /// A block's lines from `first`, an absolute slot: a place line and a turn line for
    /// each instance.
    Lines {
        first: u32,
    },
}

/// Where a segment's bytes come from.
#[derive(Clone)]
enum Source {
    Bytes(Vec<u8>),
    Vertices(AssetHandle<Mesh>),
    Indices(AssetHandle<Mesh>),
    Skins(AssetHandle<Mesh>),
    Texels(AssetHandle<Texture>),
    /// A block, with the record index of each mesh it names, in its order.
    Block(AssetHandle<StaticBlock>, Vec<u32>),
}

/// A run of an item's bytes to one target, carried whole units at a time.
#[derive(Clone)]
struct Segment {
    target: Target,
    /// The byte the segment starts at in the target.
    offset: u64,
    len: u64,
    /// What is carried whole: a record, a vertex, four index bytes, a whole texture or an
    /// instance's two lines.
    unit: u64,
    source: Source,
}

/// One asset's bytes, or a block's, queued for frames to carry: what holds its handle.
struct Item {
    id: u64,
    of: Of,
    /// The region whose `pending` counts it, or `None` for the defaults.
    owner: Option<RegionId>,
    segments: Vec<Segment>,
    total: u64,
    /// The bytes submitted frames have carried.
    done: u64,
}

/// What one prepared frame carries and records for the scene, until it is submitted or
/// torn.
#[derive(Default)]
pub(crate) struct Pack {
    /// The bytes packed into the region's arrival buffer.
    pub(crate) len: u64,
    /// The copies into each [`Table`], by its order.
    pub(crate) copies: [Vec<BufferCopy>; Table::COUNT],
    /// Each texture carried: its image, its mips and its copies.
    pub(crate) images: Vec<(ImageHandle, u32, Vec<BufferImageCopy>)>,
    /// The textures of the scene's assets among them.
    textures: Vec<AssetId>,
    /// The tag batch.
    pub(crate) tags: Vec<TagEntry>,
    /// The bytes of every palette the frame was given, in the order given: what the
    /// region's palette buffer holds.
    pub(crate) palettes: Vec<u8>,
    /// The pre-pass's dispatches, one for each palette skinned, in the order given.
    pub(crate) skins: Vec<SkinRun>,
    /// The vacates, `(first, length)` in absolute slots, the full one first in the first
    /// frame.
    pub(crate) vacates: Vec<(u32, u32)>,
    /// Whether the frame carries the seed and the vacate over every slot.
    pub(crate) first: bool,
    /// Each item's `done` once the frame is submitted.
    advanced: Vec<(u64, u64)>,
    /// The meshes the frame made resident.
    resident: Vec<AssetId>,
}

/// One dispatch of the skinning pre-pass: the push block's words (`README.md`, "The
/// scene's shader interface"), each in its buffer's units.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct SkinRun {
    /// The mesh's first vertex in the vertex pool.
    pub(crate) vertex_first: u32,
    /// Its first vertex in the skin pool.
    pub(crate) skin_first: u32,
    /// The range's first vertex in the output.
    pub(crate) output_first: u32,
    /// The palette's first bone in the region's palette buffer.
    pub(crate) palette_first: u32,
    /// The mesh's vertices.
    pub(crate) count: u32,
}

/// A palette given while the open region is open.
#[derive(Clone, Copy, Debug)]
struct Given {
    kind: WorldKind,
    key: StableKey,
    /// Its first bone among the frame's.
    first: u32,
    bones: u32,
}

/// What a dynamic slot's place line was last tagged with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Line {
    /// The instance that held the slot: a slot freed and given again within one batch has
    /// no free entry, and its new holder never keeps the range the old one was skinned in.
    holder: (WorldKind, KeyBits),
    /// The mesh the holder names, and its version where it is resident. A record index
    /// alone is not its identity: a record freed by `release` is taken again by the next
    /// mesh that fits, in the same frame, another or the same at another version.
    asset: (AssetId, Option<AssetVersion>),
    /// A [`MeshRecord`]'s index, or [`InstancePlace::NO_MESH`].
    mesh: u32,
    /// Whether that mesh is resident and has bones.
    boned: bool,
    /// The slot's range of the pre-pass's output, `(first, vertices)`, which the line
    /// names: taken in the frame whose pre-pass first writes it, sized for `mesh`.
    skin: Option<(u32, u32)>,
}

impl Line {
    /// What a line adds to `SceneStats::unresolved` and to `SceneStats::unskinned`.
    fn counts(line: Option<Self>) -> (u32, u32) {
        line.map_or((0, 0), |line| {
            let unresolved = line.mesh == InstancePlace::NO_MESH;
            (u32::from(unresolved), u32::from(line.boned && line.skin.is_none()))
        })
    }
}

/// The GPU scene's host side.
pub(crate) struct Scene {
    /// `RendererDesc::instances`.
    dynamic: u32,
    /// `SceneDesc::static_instances`.
    statics: u32,
    arrival_bytes: u32,
    pub(crate) lanes: u32,
    heap: HeapLayout,
    pub(crate) objects: SceneObjects,
    pub(crate) regions_buffers: Vec<SceneRegion>,
    pools: Pools,
    textures: BTreeMap<AssetId, TextureEntry>,
    materials: BTreeMap<AssetId, MaterialEntry>,
    meshes: BTreeMap<AssetId, MeshEntry>,
    regions: BTreeMap<RegionId, HeldRegion>,
    queue: VecDeque<Item>,
    next_item: u64,
    next_order: u64,
    /// The runs `release` freed that no prepared frame has vacated yet.
    vacates: Vec<(u32, u32)>,
    /// Whether the vacate over every slot and the seed are still owed: until a frame that
    /// carried them is submitted.
    first: bool,
    /// Whether a mesh left since the last frame prepared, so the next walks the slots.
    retag: bool,
    /// What each dynamic slot's line was last tagged with, or `None` for a line no tag has
    /// written since its slot was freed.
    lines: Vec<Option<Line>>,
    /// The palettes given while the open region is open, in the order given.
    given: Vec<Given>,
    /// Their bones' bytes, in that order.
    given_bytes: Vec<u8>,
    /// Textures released: `(entry, the last frame that may list the slot)`.
    leaving: Vec<(TextureEntry, u64)>,
    /// The frame prepared and not yet ended.
    pub(crate) pack: Option<Pack>,
    pub(crate) range: f32,
    stats: SceneStats,
    /// `SceneDesc::triangles`.
    triangles: [u32; crate::Pipeline::COUNT],
    /// The texel bytes of every image the scene holds.
    image_bytes: u64,
    /// `SceneDesc::entries`: the entry table's capacity, `E`.
    pub(crate) entries: u32,
    /// The frames submitted with a cull.
    cull_frames: u64,
    /// For each region of the ring, the number among `cull_frames` of the frame whose
    /// report it holds unread.
    unread: Vec<Option<u64>>,
    /// The latest report read.
    latest: Option<CullReport>,
    /// Each pipeline's range of the compacted buffer, by the reports read: `used` the
    /// latest's drawn triangles, `peak` the most, `refused` the triangles dropped.
    compacted: [PoolUse; crate::Pipeline::COUNT],
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidData, message.into())
}

fn unsupported(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Unsupported, message.into())
}

/// The texel bytes of an image of `mips` mips, mip zero `width` by `height`, four bytes a
/// texel.
pub(crate) fn texel_bytes(width: u32, height: u32, mips: u32) -> u64 {
    (0..mips)
        .map(|mip| u64::from((width >> mip).max(1)) * u64::from((height >> mip).max(1)) * 4)
        .sum()
}

/// A mesh's index bytes as the pool holds them: three for each triangle, rounded up to
/// four.
fn index_bytes(mesh: &Mesh) -> u64 {
    (mesh.indices.len() as u64).next_multiple_of(4)
}

/// The triangles of a mesh's largest level.
fn largest_level(mesh: &Mesh) -> u64 {
    let mut part = 0;
    let mut cluster = 0;
    let mut largest = 0;
    for level in &mesh.levels {
        let mut triangles = 0;
        for part in &mesh.parts[part..part + level.parts as usize] {
            let clusters = &mesh.clusters[cluster..cluster + part.clusters as usize];
            triangles += clusters.iter().map(|c| u64::from(c.triangles)).sum::<u64>();
            cluster += part.clusters as usize;
        }
        part += level.parts as usize;
        largest = largest.max(triangles);
    }
    largest
}

/// A mesh's records and cluster records, with the bases it was given.
fn mesh_tables(mesh: &Mesh, at: &MeshEntry, materials: &[u32]) -> (Vec<u8>, Vec<u8>) {
    // Every base is below a pool's capacity, a `u32`.
    let (records, clusters, vertices, indices) =
        (at.records.0 as u32, at.clusters.0 as u32, at.vertices.0 as u32, at.indices.0 as u32);
    let levels = mesh.levels.len() as u32;
    let mut table = Vec::with_capacity(16 * (1 + mesh.levels.len() + mesh.parts.len()));
    let flags = if mesh.bones > 0 { MeshRecord::SKINNED } else { 0 };
    let record = MeshRecord { radius: mesh.radius, levels, flags, vertex_first: vertices };
    table.extend(record.to_bytes());
    let mut part = 0;
    for level in &mesh.levels {
        let parts = &mesh.parts[part as usize..(part + level.parts) as usize];
        let record = LevelRecord {
            switch: level.switch,
            part_first: records + 1 + levels + part,
            parts: level.parts,
            clusters: parts.iter().map(|part| part.clusters).sum(),
        };
        table.extend(record.to_bytes());
        part += level.parts;
    }
    let mut cluster_table = Vec::with_capacity(24 * mesh.clusters.len());
    let (mut cluster, mut vertex, mut triangle) = (0_u32, 0_u32, 0_u32);
    for part in &mesh.parts {
        let range = cluster as usize..(cluster + part.clusters) as usize;
        let mut first_triangle = 0;
        for cooked in &mesh.clusters[range] {
            let record = ClusterRecord {
                vertex_first: vertices + vertex,
                index_first: indices + 3 * triangle,
                first_triangle,
                triangles: cooked.triangles,
                material: materials[cooked.material as usize],
                pipeline: part.pipeline.index(),
            };
            cluster_table.extend(record.to_bytes());
            vertex += cooked.vertices;
            triangle += cooked.triangles;
            first_triangle += cooked.triangles;
        }
        let record = PartRecord {
            pipeline: part.pipeline.index(),
            cluster_first: clusters + cluster,
            clusters: part.clusters,
            triangles: first_triangle,
        };
        table.extend(record.to_bytes());
        cluster += part.clusters;
    }
    (table, cluster_table)
}

/// Writes bytes `[from, from + out.len())` of `source` into `out`. A block's bytes are
/// written as the place lines of the instances the range covers and then their turn lines.
fn fill(source: &Source, from: u64, out: &mut [u8]) {
    let from = from as usize;
    match source {
        Source::Bytes(bytes) => out.copy_from_slice(&bytes[from..from + out.len()]),
        Source::Texels(texture) => out.copy_from_slice(&texture.texels[from..from + out.len()]),
        Source::Vertices(mesh) => {
            let (chunks, _) = out.as_chunks_mut::<32>();
            for (out, vertex) in chunks.iter_mut().zip(&mesh.vertices[from / 32..]) {
                *out = vertex.to_bytes();
            }
        }
        Source::Indices(mesh) => {
            let end = (from + out.len()).min(mesh.indices.len());
            let cooked = mesh.indices.get(from..end).unwrap_or_default();
            out[..cooked.len()].copy_from_slice(cooked);
            out[cooked.len()..].fill(0);
        }
        Source::Skins(mesh) => {
            let (chunks, _) = out.as_chunks_mut::<8>();
            for (out, skin) in chunks.iter_mut().zip(&mesh.skin[from / 8..]) {
                out[..4].copy_from_slice(&skin.joints);
                out[4..].copy_from_slice(&skin.weights);
            }
        }
        Source::Block(block, meshes) => {
            let first = from / 96;
            let count = out.len() / 96;
            let (places, turns) = out.split_at_mut(count * 64);
            let instances = &block.instances[first..first + count];
            let (places, _) = places.as_chunks_mut::<64>();
            let (turns, _) = turns.as_chunks_mut::<32>();
            for ((place, turn), instance) in places.iter_mut().zip(turns).zip(instances) {
                let line = SceneInstance::of_static(instance, meshes[instance.mesh as usize]);
                *place = line.place.to_bytes();
                *turn = line.turn.to_bytes();
            }
        }
    }
}

/// What `with_scene` gives the scene.
pub(crate) struct SceneParts {
    pub(crate) dynamic: u32,
    pub(crate) statics: u32,
    pub(crate) arrival_bytes: u32,
    pub(crate) lanes: u32,
    pub(crate) heap: HeapLayout,
    pub(crate) capacity: [u64; Pool::COUNT],
    pub(crate) objects: SceneObjects,
    pub(crate) regions: Vec<SceneRegion>,
    pub(crate) image_bytes: u64,
    pub(crate) triangles: [u32; crate::Pipeline::COUNT],
    pub(crate) entries: u32,
    /// The ring's regions.
    pub(crate) regions_count: usize,
}

impl Scene {
    /// The scene of a renderer `with_scene` made, with the defaults' texels queued and
    /// their two slots taken.
    pub(crate) fn new(made: SceneParts) -> Self {
        let capacity = made.capacity;
        let mut pools = Pools::new(|pool| capacity[pool as usize]);
        // Two of at least two slots, and eight bytes the description counted.
        let _ = pools.ranges_mut(Pool::Textures).take(2);
        arena::take(pools.counts_mut(Pool::TextureBytes), 8);
        arena::take(pools.counts_mut(Pool::Samplers), 1);
        let objects = made.objects;
        let defaults = objects.defaults.iter().zip([[255_u8; 4], [128, 128, 255, 255]]).map(
            |(&image, texel)| Segment {
                target: Target::Image { image, width: 1, height: 1, mips: 1, texture: None },
                offset: 0,
                len: 4,
                unit: 4,
                source: Source::Bytes(texel.to_vec()),
            },
        );
        let defaults = Item {
            id: 0,
            of: Of::Defaults,
            owner: None,
            segments: defaults.collect(),
            total: 8,
            done: 0,
        };
        Self {
            dynamic: made.dynamic,
            statics: made.statics,
            arrival_bytes: made.arrival_bytes,
            lanes: made.lanes,
            heap: made.heap,
            objects,
            regions_buffers: made.regions,
            pools,
            textures: BTreeMap::new(),
            materials: BTreeMap::new(),
            meshes: BTreeMap::new(),
            regions: BTreeMap::new(),
            queue: VecDeque::from([defaults]),
            next_item: 1,
            next_order: 0,
            vacates: Vec::new(),
            first: true,
            retag: false,
            lines: vec![None; made.dynamic as usize],
            given: Vec::new(),
            given_bytes: Vec::new(),
            leaving: Vec::new(),
            pack: None,
            range: crate::ViewData::RANGE_MAX,
            stats: SceneStats::default(),
            image_bytes: made.image_bytes,
            triangles: made.triangles,
            entries: made.entries,
            cull_frames: 0,
            unread: vec![None; made.regions_count],
            latest: None,
            compacted: [PoolUse::default(); crate::Pipeline::COUNT],
        }
    }

    /// The sampler of `desc`, made where the scene has none: kept by the scene whether or
    /// not the arrival that asked for it is accepted.
    fn sampler(&mut self, device: &dyn Device, desc: SamplerDesc) -> Result<SamplerIndex> {
        if let Some(&(_, index)) = self.objects.samplers.iter().find(|(made, _)| *made == desc) {
            return Ok(index);
        }
        let index = device.create_sampler(&desc)?;
        self.objects.samplers.push((desc, index));
        let samplers = self.pools.counts_mut(Pool::Samplers);
        arena::take(samplers, 1);
        Ok(index)
    }

    /// `Renderer::admit` on a renderer with a scene, but the counts of arrivals.
    #[expect(clippy::too_many_lines, reason = "one check after another, in the README's order")]
    pub(crate) fn admit(
        &mut self,
        device: &dyn Device,
        arrival: &RegionArrival<'_>,
    ) -> Result<Admission> {
        if self.regions.contains_key(&arrival.region) {
            return Err(invalid("the region is already held"));
        }
        let mut textures = Vec::new();
        let mut materials = Vec::new();
        let mut meshes = Vec::new();
        let mut blocks = Vec::new();
        let mut named = BTreeSet::new();
        for handle in arrival.assets {
            let kind = handle.kind();
            let taken = kind == Texture::KIND
                || kind == Material::KIND
                || kind == Mesh::KIND
                || kind == StaticBlock::KIND;
            if !taken {
                continue;
            }
            if !named.insert(handle.id()) {
                return Err(invalid(format!("the set names {:?} twice", handle.id())));
            }
            let handle = handle.clone();
            if kind == Texture::KIND {
                textures.push(handle.downcast::<Texture>()?);
            } else if kind == Material::KIND {
                materials.push(handle.downcast::<Material>()?);
            } else if kind == Mesh::KIND {
                meshes.push(handle.downcast::<Mesh>()?);
            } else {
                blocks.push(handle.downcast::<StaticBlock>()?);
            }
        }
        if blocks.len() > 1 {
            return Err(invalid("the set holds two static blocks"));
        }
        textures.sort_by_key(AssetHandle::id);
        materials.sort_by_key(AssetHandle::id);
        meshes.sort_by_key(AssetHandle::id);
        // An asset the scene holds at its version was validated when it came, and a version
        // is immutable: only what is new to the scene is walked.
        let held = |entry: Option<AssetVersion>, version: AssetVersion| entry == Some(version);
        for texture in &textures {
            if !held(self.textures.get(&texture.id()).map(|e| e.version), texture.version()) {
                texture.validate()?;
            }
        }
        for material in &materials {
            if !held(self.materials.get(&material.id()).map(|e| e.version), material.version()) {
                material.validate()?;
            }
        }
        for mesh in &meshes {
            if !held(self.meshes.get(&mesh.id()).map(|e| e.version), mesh.version()) {
                mesh.validate()?;
            }
        }
        for block in &blocks {
            block.validate()?;
        }
        let has = |set: &[AssetId], id: AssetId| set.binary_search(&id).is_ok();
        let texture_ids: Vec<AssetId> = textures.iter().map(AssetHandle::id).collect();
        let material_ids: Vec<AssetId> = materials.iter().map(AssetHandle::id).collect();
        let mesh_ids: Vec<AssetId> = meshes.iter().map(AssetHandle::id).collect();
        for material in &materials {
            for texture in material.textures.iter().flatten() {
                if !has(&texture_ids, texture.texture.id()) {
                    return Err(invalid("the set is not closed: a material's texture is missing"));
                }
            }
        }
        for mesh in &meshes {
            for material in &mesh.materials {
                if !has(&material_ids, material.id()) {
                    return Err(invalid("the set is not closed: a mesh's material is missing"));
                }
            }
        }
        for block in &blocks {
            for mesh in &block.meshes {
                let Ok(at) = mesh_ids.binary_search(&mesh.id()) else {
                    return Err(invalid("the set is not closed: the block's mesh is missing"));
                };
                if meshes[at].bones > 0 {
                    return Err(invalid("the block names a mesh with bones"));
                }
            }
        }
        // Times the slots that can name the mesh: no block names one with bones, as checked
        // above. No pipeline draws both kinds. The entries' counter adds both, in clusters of
        // a triangle or more: a third of 2^32 for each kind, by the factor of three.
        for mesh in &meshes {
            let statics = if mesh.bones > 0 { 0 } else { self.statics };
            let lines = u64::from(self.dynamic) + u64::from(statics);
            let triangles = largest_level(mesh);
            if u128::from(lines) * u128::from(triangles) * 3 >= 1 << 32 {
                return Err(unsupported(format!(
                    "the mesh {:#018x} has {triangles} triangles in its largest level, where a \
                     mesh that {lines} slots can name has at most {}: the cull's counts are \
                     32-bit",
                    mesh.id().to_bits(),
                    u64::from(u32::MAX) / (3 * lines),
                )));
            }
        }
        if materials.iter().any(|material| material.surface != 0) {
            return Err(unsupported("a material whose surface is not zero"));
        }
        if textures.iter().any(|texture| texture.bytes() > u64::from(self.arrival_bytes)) {
            return Err(unsupported("a texture of more bytes than a frame carries"));
        }
        let mismatch = |held: Option<AssetVersion>, handle_version: AssetVersion| {
            held.is_some_and(|held| held != handle_version)
        };
        let versions = textures
            .iter()
            .map(|t| mismatch(self.textures.get(&t.id()).map(|e| e.version), t.version()))
            .chain(
                materials
                    .iter()
                    .map(|m| mismatch(self.materials.get(&m.id()).map(|e| e.version), m.version())),
            )
            .chain(
                meshes
                    .iter()
                    .map(|m| mismatch(self.meshes.get(&m.id()).map(|e| e.version), m.version())),
            );
        if versions.into_iter().any(core::convert::identity) {
            return Err(Error::new(
                ErrorKind::VersionMismatch,
                "an asset the scene holds at another version",
            ));
        }

        let new_textures: Vec<_> =
            textures.iter().filter(|t| !self.textures.contains_key(&t.id())).collect();
        let new_materials: Vec<_> =
            materials.iter().filter(|m| !self.materials.contains_key(&m.id())).collect();
        let new_meshes: Vec<_> =
            meshes.iter().filter(|m| !self.meshes.contains_key(&m.id())).collect();
        for material in &new_materials {
            for texture in material.textures.iter().flatten() {
                self.sampler(device, texture.sampler)?;
            }
        }

        // Every pool at once: each takes its own, in the order assets are placed, and a
        // pool that cannot is counted; then all or nothing.
        let peaks = Pool::ALL.map(|pool| self.pools.counts(pool).peak);
        let mut taken: Vec<(Pool, u64, u64)> = Vec::new();
        let mut failed = Vec::new();
        let mut take = |pools: &mut Pools, pool: Pool, length: u64| -> Option<u64> {
            match pools.ranges_mut(pool).take(length) {
                Some(first) => {
                    taken.push((pool, first, length));
                    Some(first)
                }
                None => {
                    if !failed.contains(&pool) {
                        failed.push(pool);
                    }
                    None
                }
            }
        };
        let block = blocks.first();
        let instances = block.map_or(0, |block| block.instances.len() as u64);
        let run = take(&mut self.pools, Pool::StaticSlots, instances);
        let mut mesh_at = Vec::new();
        for mesh in &new_meshes {
            let parts = (1 + mesh.levels.len() + mesh.parts.len()) as u64;
            let skins = if mesh.bones > 0 { mesh.vertices.len() as u64 } else { 0 };
            let at = [
                (Pool::MeshRecords, parts),
                (Pool::Clusters, mesh.clusters.len() as u64),
                (Pool::Vertices, mesh.vertices.len() as u64),
                (Pool::IndexBytes, index_bytes(mesh)),
                (Pool::SkinVertices, skins),
            ]
            .map(|(pool, length)| (take(&mut self.pools, pool, length).unwrap_or(0), length));
            mesh_at.push(at);
        }
        let material_at: Vec<u64> = new_materials
            .iter()
            .map(|_| take(&mut self.pools, Pool::Materials, 1).unwrap_or(0))
            .collect();
        let texture_at: Vec<u64> = new_textures
            .iter()
            .map(|_| take(&mut self.pools, Pool::Textures, 1).unwrap_or(0))
            .collect();
        let texel_bytes: u64 = new_textures.iter().map(|texture| texture.bytes()).sum();
        let texels = self.pools.counts(Pool::TextureBytes);
        if texels.used + texel_bytes > texels.capacity {
            failed.push(Pool::TextureBytes);
        }
        let undo = |pools: &mut Pools, taken: &[(Pool, u64, u64)]| {
            for &(pool, first, length) in taken {
                pools.ranges_mut(pool).free(first, length);
            }
            for pool in Pool::ALL {
                pools.counts_mut(pool).peak = peaks[pool as usize];
            }
        };
        if !failed.is_empty() {
            undo(&mut self.pools, &taken);
            failed.sort();
            for &pool in &failed {
                self.pools.counts_mut(pool).refused += 1;
            }
            return Err(Error::new(
                ErrorKind::ResourceExhausted,
                format!("the {:?} pool cannot hold the arrival", failed[0]),
            ));
        }
        let mut images = Vec::new();
        for texture in &new_textures {
            let desc = ImageDesc {
                label: "cheddar::texture",
                format: TextureFormat::device(texture.format),
                extent: Extent { width: texture.width, height: texture.height },
                mips: texture.mips,
                layers: 1,
                usage: ImageUsage::SAMPLED.union(ImageUsage::COPY_DESTINATION),
                memory: ImageMemory::Own,
                sharing: Sharing::Exclusive,
            };
            match device.create_image(&desc) {
                Ok(image) => images.push(image),
                Err(error) => {
                    for image in images {
                        // No submit has used it.
                        let _ = device.destroy_image(image);
                    }
                    undo(&mut self.pools, &taken);
                    return Err(error);
                }
            }
        }

        // Accepted: nothing below fails.
        arena::take(self.pools.counts_mut(Pool::TextureBytes), texel_bytes);
        let region = arrival.region;
        let mut bytes = 0;
        let mut queue = Vec::new();
        for ((texture, image), at) in new_textures.iter().zip(images).zip(&texture_at) {
            // Below the heap's end, which `with_scene` held below 2^24.
            let slot = self.heap.texture_first() + *at as u32;
            self.image_bytes += texture.bytes();
            let target = Target::Image {
                image,
                width: texture.width,
                height: texture.height,
                mips: texture.mips,
                texture: Some(texture.id()),
            };
            let len = texture.bytes();
            let segment = Segment {
                target,
                offset: 0,
                len,
                unit: len,
                source: Source::Texels((*texture).clone()),
            };
            queue.push((Of::Texture(texture.id()), vec![segment]));
            let entry = TextureEntry {
                version: texture.version(),
                holders: 0,
                slot,
                image,
                bytes: len,
                written: false,
            };
            self.textures.insert(texture.id(), entry);
        }
        for (material, at) in new_materials.iter().zip(&material_at) {
            let mut words = [0; 4];
            for (word, usage) in words.iter_mut().zip(TextureUse::ALL) {
                let (slot, sampler) = match &material.textures[usage.index()] {
                    Some(texture) => {
                        let slot = self.textures[&texture.texture.id()].slot;
                        let sampler = self
                            .sampler(device, texture.sampler)
                            .expect("made for each new material before the pools were taken");
                        (slot, sampler)
                    }
                    None => {
                        let default = u32::from(usage == TextureUse::Normal);
                        (self.heap.texture_first() + default, self.objects.samplers[0].1)
                    }
                };
                *word = MaterialRecord::texture_word(slot, sampler.0);
            }
            let record = MaterialRecord {
                base_colour: material.base_colour,
                emissive: material.emissive,
                alpha_cutoff: material.alpha_cutoff,
                metallic: material.metallic,
                roughness: material.roughness,
                normal_scale: material.normal_scale,
                occlusion: material.occlusion,
                textures: words,
                surface: material.surface,
            };
            let segment = Segment {
                target: Target::Table(Table::Materials),
                offset: at * u64::from(MaterialRecord::BYTES),
                len: u64::from(MaterialRecord::BYTES),
                unit: u64::from(MaterialRecord::BYTES),
                source: Source::Bytes(record.to_bytes().to_vec()),
            };
            queue.push((Of::Material(material.id()), vec![segment]));
            // Below the material table's capacity, a `u32`.
            let entry =
                MaterialEntry { version: material.version(), holders: 0, record: *at as u32 };
            self.materials.insert(material.id(), entry);
        }
        for (mesh, at) in new_meshes.iter().zip(&mesh_at) {
            let entry = MeshEntry {
                version: mesh.version(),
                holders: 0,
                records: at[0],
                clusters: at[1],
                vertices: at[2],
                indices: at[3],
                skins: at[4],
                bones: mesh.bones,
                pipelines: mesh
                    .parts
                    .iter()
                    .fold(0, |bits, part| bits | 1 << part.pipeline.index()),
                resident: false,
            };
            let records: Vec<u32> =
                mesh.materials.iter().map(|m| self.materials[&m.id()].record).collect();
            let (table, clusters) = mesh_tables(mesh, &entry, &records);
            let segment =
                |table: Table, (first, _): (u64, u64), stride: u64, len, source| Segment {
                    target: Target::Table(table),
                    offset: first * stride,
                    len,
                    unit: stride,
                    source,
                };
            let mut segments = vec![
                segment(Table::Meshes, entry.records, 16, table.len() as u64, Source::Bytes(table)),
                segment(
                    Table::Clusters,
                    entry.clusters,
                    24,
                    clusters.len() as u64,
                    Source::Bytes(clusters),
                ),
                segment(
                    Table::Vertices,
                    entry.vertices,
                    32,
                    entry.vertices.1 * 32,
                    Source::Vertices((*mesh).clone()),
                ),
                Segment {
                    target: Target::Table(Table::Indices),
                    offset: entry.indices.0,
                    len: entry.indices.1,
                    unit: 4,
                    source: Source::Indices((*mesh).clone()),
                },
            ];
            if entry.skins.1 > 0 {
                segments.push(segment(
                    Table::Skins,
                    entry.skins,
                    8,
                    entry.skins.1 * 8,
                    Source::Skins((*mesh).clone()),
                ));
            }
            queue.push((Of::Mesh(mesh.id()), segments));
            self.meshes.insert(mesh.id(), entry);
        }
        let block_run = run.filter(|_| instances > 0).map(|first| SlotRun {
            // Below `D + S`, which `with_scene` held to a `u32`.
            first: Slot::new(self.dynamic + first as u32),
            count: instances as u32,
        });
        if let (Some(block), Some(run)) = (block, block_run) {
            let records = block.meshes.iter().map(|m| self.meshes[&m.id()].records.0 as u32);
            let segment = Segment {
                target: Target::Lines { first: run.first.index() },
                offset: 0,
                len: instances * 96,
                unit: 96,
                source: Source::Block(block.clone(), records.collect()),
            };
            queue.push((Of::Block(region), vec![segment]));
        }
        for (of, segments) in queue {
            // A frame never splits a unit, and `with_scene` holds `arrival_bytes` to this
            // bound alone; a texture's is `arrival_bytes` itself, checked above.
            debug_assert!(
                segments.iter().all(|segment| matches!(segment.target, Target::Image { .. })
                    || segment.unit <= u64::from(SceneDesc::LARGEST_WHOLE_UNIT)),
                "a unit carried whole above `SceneDesc::LARGEST_WHOLE_UNIT`"
            );
            let total = segments.iter().map(|segment| segment.len).sum();
            bytes += total;
            let id = self.next_item;
            self.next_item += 1;
            self.queue.push_back(Item { id, of, owner: Some(region), segments, total, done: 0 });
        }
        for id in &texture_ids {
            self.textures.get_mut(id).expect("held or new").holders += 1;
        }
        for id in &material_ids {
            self.materials.get_mut(id).expect("held or new").holders += 1;
        }
        for id in &mesh_ids {
            self.meshes.get_mut(id).expect("held or new").holders += 1;
        }
        let held = HeldRegion {
            order: self.next_order,
            block: block_run,
            textures: texture_ids,
            materials: material_ids,
            meshes: mesh_ids,
        };
        self.next_order += 1;
        self.regions.insert(region, held);
        Ok(Admission { block: block_run, bytes })
    }

    /// `Renderer::release` on a renderer with a scene. `prepared` is the last frame
    /// prepared, the last that may list a texture of the region.
    pub(crate) fn release(&mut self, region: RegionId, prepared: u64) -> Result<()> {
        let Some(held) = self.regions.remove(&region) else {
            return Err(Error::new(ErrorKind::NotFound, "the renderer does not hold the region"));
        };
        if let Some(run) = held.block {
            let first = run.first.index() - self.dynamic;
            self.pools.ranges_mut(Pool::StaticSlots).free(u64::from(first), u64::from(run.count));
            self.vacates.push((run.first.index(), run.count));
        }
        let mut left = Vec::new();
        for id in &held.textures {
            let entry = self.textures.get_mut(id).expect("a held region's texture is held");
            entry.holders -= 1;
            if entry.holders == 0 {
                let entry = self.textures.remove(id).expect("held");
                left.push(Of::Texture(*id));
                self.leaving.push((entry, prepared));
            }
        }
        for id in &held.materials {
            let entry = self.materials.get_mut(id).expect("a held region's material is held");
            entry.holders -= 1;
            if entry.holders == 0 {
                let entry = self.materials.remove(id).expect("held");
                self.pools.ranges_mut(Pool::Materials).free(u64::from(entry.record), 1);
                left.push(Of::Material(*id));
            }
        }
        for id in &held.meshes {
            let entry = self.meshes.get_mut(id).expect("a held region's mesh is held");
            entry.holders -= 1;
            if entry.holders == 0 {
                let entry = self.meshes.remove(id).expect("held");
                for (pool, (first, length)) in [
                    (Pool::MeshRecords, entry.records),
                    (Pool::Clusters, entry.clusters),
                    (Pool::Vertices, entry.vertices),
                    (Pool::IndexBytes, entry.indices),
                    (Pool::SkinVertices, entry.skins),
                ] {
                    self.pools.ranges_mut(pool).free(first, length);
                }
                self.retag |= entry.resident;
                left.push(Of::Mesh(*id));
            }
        }
        left.push(Of::Block(region));
        self.queue.retain(|item| !left.contains(&item.of));
        // What stays of a shared asset counts in the oldest region that holds it.
        for item in &mut self.queue {
            if item.owner != Some(region) {
                continue;
            }
            let holds = |held: &HeldRegion| match item.of {
                Of::Texture(id) => held.textures.binary_search(&id).is_ok(),
                Of::Material(id) => held.materials.binary_search(&id).is_ok(),
                Of::Mesh(id) => held.meshes.binary_search(&id).is_ok(),
                Of::Defaults | Of::Block(_) => false,
            };
            item.owner = self
                .regions
                .iter()
                .filter(|(_, held)| holds(held))
                .min_by_key(|(_, held)| held.order)
                .map(|(&id, _)| id);
        }
        self.stats.released += 1;
        Ok(())
    }

    /// Frees each released texture whose last listing frame is at or before `completed`.
    pub(crate) fn open(&mut self, device: &dyn Device, completed: u64) -> Result<()> {
        let mut at = 0;
        while at < self.leaving.len() {
            let (entry, last) = &self.leaving[at];
            if *last > completed {
                at += 1;
                continue;
            }
            if entry.written {
                device.clear_heap_slot(HeapSlot(entry.slot))?;
                self.leaving[at].0.written = false;
            }
            device.destroy_image(self.leaving[at].0.image)?;
            let (entry, _) = self.leaving.remove(at);
            let first = u64::from(entry.slot - self.heap.texture_first());
            self.pools.ranges_mut(Pool::Textures).free(first, 1);
            self.pools.counts_mut(Pool::TextureBytes).used -= entry.bytes;
            self.image_bytes -= entry.bytes;
        }
        Ok(())
    }

    /// What `prepare` adds for the scene: the frame's tags from the batch and the slot
    /// table after it, its vacates, and the arrivals it packs, with the heap slot of each
    /// texture first carried written. Writes nothing to a buffer: [`Scene::upload`] does.
    pub(crate) fn prepare(
        &mut self,
        device: &dyn Device,
        slots: &SlotTable,
        entries: &[ScatterEntry],
    ) -> Result<()> {
        let mut pack = Pack { first: self.first, ..Pack::default() };
        if self.first {
            pack.vacates.push((0, self.dynamic + self.statics));
        }
        pack.vacates.append(&mut self.vacates);
        self.pack_arrivals(&mut pack);
        for &id in &pack.resident {
            self.meshes.get_mut(&id).expect("a packed mesh is held").resident = true;
        }
        let walk = self.retag || !pack.resident.is_empty();
        self.retag = false;
        for entry in entries.iter().filter(|entry| entry.flags & ScatterEntry::FREE != 0) {
            self.untag(entry.slot.index());
        }
        if walk {
            self.stats.retags += 1;
            for (slot, holder) in slots.iter() {
                self.tag(&mut pack.tags, slot, &holder);
            }
        } else {
            for entry in entries.iter().filter(|entry| entry.flags & ScatterEntry::FREE == 0) {
                if let Some(holder) = slots.holder(entry.slot) {
                    self.tag(&mut pack.tags, entry.slot, &holder);
                }
            }
        }
        self.skin(&mut pack, slots);
        let carried = self.pools.counts_mut(Pool::ArrivalBytes);
        carried.used = pack.len;
        carried.peak = carried.peak.max(pack.len);
        let mut written = Vec::new();
        for id in &pack.textures {
            let entry = self.textures.get_mut(id).expect("a packed texture is held");
            if !entry.written {
                written.push((entry.slot, entry.image));
                entry.written = true;
            }
        }
        self.pack = Some(pack);
        for (slot, image) in written {
            device.write_heap_slot(HeapSlot(slot), image)?;
        }
        Ok(())
    }

    /// Tags `slot`'s line with the resident mesh `holder` names, where it was last tagged
    /// otherwise. The line keeps its range of the pre-pass's output only for the same
    /// holder and beside the same mesh, at the same version and record, that it was sized
    /// for; else the range is given back and the entry writes `NO_SKIN`.
    fn tag(&mut self, tags: &mut Vec<TagEntry>, slot: Slot, holder: &SlotHolder) {
        let (resolved, boned, vertices, version) = match self.meshes.get(&holder.mesh.id()) {
            Some(entry) if entry.resident => {
                (entry.records.0 as u32, entry.bones != 0, entry.vertices.1, Some(entry.version))
            }
            _ => (InstancePlace::NO_MESH, false, 0, None),
        };
        let index = slot.index() as usize;
        let was = self.lines[index];
        let held = (holder.kind, KeyBits::of(holder.key));
        let asset = (holder.mesh.id(), version);
        // The length is a defence: the same mesh at its version has the same count.
        let skin = was
            .filter(|was| was.holder == held && was.asset == asset)
            .filter(|was| was.mesh == resolved && boned)
            .and_then(|was| was.skin)
            .filter(|&(_, len)| u64::from(len) == vertices);
        let line = Line { holder: held, asset, mesh: resolved, boned, skin };
        if was.is_some_and(|was| (was.mesh, was.boned, was.skin) == (resolved, boned, skin)) {
            // The same bytes for the line: a new holder of a line with no range needs none.
            self.lines[index] = Some(line);
            return;
        }
        self.set_line(index, Some(line));
        let skin = skin.map_or(InstancePlace::NO_SKIN, |(first, _)| first);
        tags.push(TagEntry { slot, mesh: resolved, skin, scale: 1.0 });
    }

    /// Forgets the tag of a freed slot's line, and gives back its range.
    fn untag(&mut self, slot: u32) {
        self.set_line(slot as usize, None);
    }

    /// Sets dynamic slot `index`'s line: gives back the range the line named where the new
    /// one does not name it, and keeps `SceneStats::{unresolved, unskinned}`.
    fn set_line(&mut self, index: usize, line: Option<Line>) {
        let was = core::mem::replace(&mut self.lines[index], line);
        if let Some((first, len)) = was.and_then(|was| was.skin)
            && line.and_then(|line| line.skin) != Some((first, len))
        {
            self.pools.ranges_mut(Pool::SkinnedVertices).free(u64::from(first), u64::from(len));
        }
        let ((from_unresolved, from_unskinned), (to_unresolved, to_unskinned)) =
            (Line::counts(was), Line::counts(line));
        let stats = &mut self.stats;
        stats.unresolved = stats.unresolved - from_unresolved + to_unresolved;
        stats.unskinned = stats.unskinned - from_unskinned + to_unskinned;
    }

    /// `Renderer::palette` on a renderer with a scene, after its arguments are checked:
    /// `open` is whether a region is open.
    pub(crate) fn palette(
        &mut self,
        open: bool,
        kind: WorldKind,
        key: StableKey,
        bones: &[BoneTransform],
    ) -> Result<()> {
        if !open {
            self.stats.palettes_dropped += 1;
            return Ok(());
        }
        let stride = BoneTransform::BYTES as usize;
        let first = self.given_bytes.len() / stride;
        let pool = self.pools.counts_mut(Pool::PaletteBones);
        if (first + bones.len()) as u64 > pool.capacity {
            pool.refused += 1;
            return Err(Error::new(ErrorKind::ResourceExhausted, "the region's palettes are full"));
        }
        self.given_bytes.extend(bones.iter().flat_map(BoneTransform::to_bytes));
        // Within `palette_bones`, a `u32`.
        let (first, bones) = (first as u32, bones.len() as u32);
        self.given.push(Given { kind, key, first, bones });
        Ok(())
    }

    /// Drops the palettes the sealed frame was given, at an error of `Renderer::prepare`
    /// before [`Scene::prepare`] took them: the frame is torn, and a palette given after
    /// the error is the next frame's.
    pub(crate) fn drop_given(&mut self) {
        self.stats.palettes_dropped += self.given.len() as u64;
        self.given.clear();
        self.given_bytes.clear();
    }

    /// Resolves the palettes the frame was given (`README.md`, "Skinning"): the last for
    /// each instance is skinned where it can be, a dispatch of the pack, and every other
    /// palette is counted dropped.
    fn skin(&mut self, pack: &mut Pack, slots: &SlotTable) {
        let given = core::mem::take(&mut self.given);
        pack.palettes = core::mem::take(&mut self.given_bytes);
        let bones = self.pools.counts_mut(Pool::PaletteBones);
        bones.used = (pack.palettes.len() / BoneTransform::BYTES as usize) as u64;
        bones.peak = bones.peak.max(bones.used);
        let mut seen = HashSet::new();
        let mut last = vec![false; given.len()];
        for (at, palette) in given.iter().enumerate().rev() {
            last[at] = seen.insert((palette.kind, KeyBits::of(palette.key)));
        }
        for (palette, last) in given.iter().zip(last) {
            match last.then(|| self.resolve(pack, slots, palette)).flatten() {
                Some(run) => {
                    pack.skins.push(run);
                    self.stats.palettes += 1;
                }
                None => self.stats.palettes_dropped += 1,
            }
        }
    }

    /// The dispatch that skins `palette`, or `None` where it is dropped. At an instance's
    /// first palette skinned it takes the range, lowest fit, and the line is tagged with
    /// it by the frame's one entry for the slot.
    fn resolve(&mut self, pack: &mut Pack, slots: &SlotTable, palette: &Given) -> Option<SkinRun> {
        self.objects.skin?;
        let slot = slots.get(palette.kind, palette.key)?;
        let holder = slots.holder(slot)?;
        let entry = self.meshes.get(&holder.mesh.id())?;
        if !entry.resident || entry.bones == 0 || entry.bones != palette.bones {
            return None;
        }
        // Each within its pool's capacity, a `u32`.
        let (vertex_first, skin_first) = (entry.vertices.0 as u32, entry.skins.0 as u32);
        let count = entry.vertices.1 as u32;
        let index = slot.index() as usize;
        let line =
            self.lines[index].expect("a held slot's line is tagged by the frame that gave it");
        let output_first = match line.skin {
            Some((first, _)) => first,
            None => {
                let ranges = self.pools.ranges_mut(Pool::SkinnedVertices);
                let Some(first) = ranges.take(u64::from(count)) else {
                    ranges.counts_mut().refused += 1;
                    return None;
                };
                let first = first as u32;
                self.set_line(index, Some(Line { skin: Some((first, count)), ..line }));
                match pack.tags.iter_mut().rfind(|tag| tag.slot == slot) {
                    Some(tag) => tag.skin = first,
                    None => {
                        pack.tags.push(TagEntry { slot, mesh: line.mesh, skin: first, scale: 1.0 })
                    }
                }
                first
            }
        };
        Some(SkinRun {
            vertex_first,
            skin_first,
            output_first,
            palette_first: palette.first,
            count,
        })
    }

    /// The arrival bytes a frame packs, `SceneDesc::arrival_bytes`: where the seed's four
    /// zero bytes lie in a region's arrival buffer.
    pub(crate) const fn arrival_bytes(&self) -> u32 {
        self.arrival_bytes
    }

    /// Forgets every line's tag and gives back every range of the pre-pass's output: the
    /// slots were all freed by a torn frame.
    pub(crate) fn forget(&mut self) {
        for index in 0..self.lines.len() {
            self.set_line(index, None);
        }
    }

    /// Packs up to `arrival_bytes` from the oldest item not carried, never passing over
    /// one (`README.md`, "Arrival and departure").
    fn pack_arrivals(&self, pack: &mut Pack) {
        let mut room = u64::from(self.arrival_bytes);
        let mut lanes = [0_u32; LANE_MIPS as usize];
        'items: for item in &self.queue {
            let mut at = item.done;
            let mut start = 0;
            for segment in &item.segments {
                let end = start + segment.len;
                if at >= end {
                    start = end;
                    continue;
                }
                let from = at - start;
                let rest = segment.len - from;
                let len = match segment.target {
                    Target::Image { mips, .. } => {
                        let lane = &mut lanes[mips as usize - 1];
                        if rest > room || *lane == self.lanes {
                            break;
                        }
                        *lane += 1;
                        rest
                    }
                    _ => rest.min(room / segment.unit * segment.unit),
                };
                if len == 0 {
                    break;
                }
                let source = pack.len;
                match segment.target {
                    Target::Table(table) => pack.copies[table as usize].push(BufferCopy {
                        source_offset: source,
                        destination_offset: segment.offset + from,
                        size: len,
                    }),
                    Target::Image { image, width, height, mips, texture } => {
                        pack.textures.extend(texture);
                        let mut offset = source;
                        let copies = (0..mips)
                            .map(|mip| {
                                let extent = Extent {
                                    width: (width >> mip).max(1),
                                    height: (height >> mip).max(1),
                                };
                                let copy = BufferImageCopy {
                                    buffer_offset: offset,
                                    mip,
                                    layer: 0,
                                    rect: Rect { x: 0, y: 0, extent },
                                };
                                offset += texel_bytes(extent.width, extent.height, 1);
                                copy
                            })
                            .collect();
                        pack.images.push((image, mips, copies));
                    }
                    Target::Lines { first } => {
                        let (instance, count) = (from / 96, len / 96);
                        let line = u64::from(first) + instance;
                        pack.copies[Table::Places as usize].push(BufferCopy {
                            source_offset: source,
                            destination_offset: line * u64::from(InstancePlace::BYTES),
                            size: count * 64,
                        });
                        pack.copies[Table::Turns as usize].push(BufferCopy {
                            source_offset: source + count * 64,
                            destination_offset: line * 32,
                            size: count * 32,
                        });
                    }
                }
                pack.len += len;
                room -= len;
                at += len;
                if len < rest {
                    break;
                }
                start = end;
            }
            if at > item.done {
                pack.advanced.push((item.id, at));
                if let (Of::Mesh(id), true) = (item.of, at == item.total) {
                    pack.resident.push(id);
                }
            }
            if at < item.total {
                break 'items;
            }
        }
    }

    /// Writes the prepared frame's arrival bytes, tag batch and palettes into region
    /// `region`'s buffers, and flushes them.
    pub(crate) fn upload(&self, device: &dyn Device, region: u32) -> Result<()> {
        let pack = self.pack.as_ref().expect("a frame is prepared");
        let buffers = self.regions_buffers[region as usize];
        if pack.len > 0 {
            let mut fill_pack = |out: &mut [u8]| self.fill_pack(pack, out);
            device.write_buffer(buffers.arrival, 0, pack.len, &mut fill_pack)?;
            device.flush_buffer(buffers.arrival, 0, pack.len)?;
        }
        if !pack.tags.is_empty() {
            let len = pack.tags.len() as u64 * u64::from(TagEntry::BYTES);
            let mut fill = |out: &mut [u8]| {
                let (chunks, _) = out.as_chunks_mut::<{ TagEntry::BYTES as usize }>();
                for (out, tag) in chunks.iter_mut().zip(&pack.tags) {
                    *out = tag.to_bytes();
                }
            };
            device.write_buffer(buffers.tags, 0, len, &mut fill)?;
            device.flush_buffer(buffers.tags, 0, len)?;
        }
        if !pack.palettes.is_empty() {
            let len = pack.palettes.len() as u64;
            let mut fill = |out: &mut [u8]| out.copy_from_slice(&pack.palettes);
            device.write_buffer(buffers.palettes, 0, len, &mut fill)?;
            device.flush_buffer(buffers.palettes, 0, len)?;
        }
        Ok(())
    }

    /// The packed bytes, in the order [`Scene::pack_arrivals`] laid them out.
    fn fill_pack(&self, pack: &Pack, out: &mut [u8]) {
        let mut at = 0;
        for &(id, done) in &pack.advanced {
            let item = self.item(id).expect("an item packed this frame is queued");
            let mut start = 0;
            for segment in &item.segments {
                let end = start + segment.len;
                let (from, to) = (item.done.max(start), done.min(end));
                if from < to {
                    let len = (to - from) as usize;
                    fill(&segment.source, from - start, &mut out[at..at + len]);
                    at += len;
                }
                start = end;
            }
        }
    }

    fn item(&self, id: u64) -> Option<&Item> {
        let at = self.queue.binary_search_by_key(&id, |item| item.id).ok()?;
        Some(&self.queue[at])
    }

    /// The prepared frame was submitted and declared: what it carried is carried.
    pub(crate) fn carried(&mut self) {
        let Some(pack) = self.pack.take() else { return };
        self.first &= !pack.first;
        self.stats.carried += pack.len;
        for (id, done) in pack.advanced {
            if let Ok(at) = self.queue.binary_search_by_key(&id, |item| item.id) {
                self.queue[at].done = done;
            }
        }
        // The handles of what is whole are dropped with their items.
        self.queue.retain(|item| item.done < item.total);
    }

    /// The prepared frame carried nothing: its vacates, its tags' meshes and its arrivals
    /// are the next frame's again.
    pub(crate) fn torn(&mut self) {
        let Some(mut pack) = self.pack.take() else { return };
        // The frame's palettes are skinned nowhere; `forget` gives back their ranges.
        let skinned = pack.skins.len() as u64;
        self.stats.palettes -= skinned;
        self.stats.palettes_dropped += skinned;
        let full = usize::from(pack.first);
        pack.vacates.drain(..full);
        pack.vacates.append(&mut self.vacates);
        self.vacates = pack.vacates;
        for id in pack.resident {
            if let Some(entry) = self.meshes.get_mut(&id) {
                entry.resident = false;
            }
        }
        // A slot written stays written: it is written once, before any frame lists it.
    }

    /// The end of the highest static run held, from `D`: what the triangle pass draws
    /// past the dynamic slots.
    pub(crate) fn static_extent(&self) -> u32 {
        let runs = self.regions.values().filter_map(|held| held.block);
        runs.map(|run| run.first.index() + run.count - self.dynamic).max().unwrap_or(0)
    }

    pub(crate) fn region(&self, region: RegionId) -> Option<RegionStatus> {
        let held = self.regions.get(&region)?;
        let pending = self.queue.iter().filter(|item| item.owner == Some(region));
        let pending = pending.map(|item| item.total - item.done).sum();
        Some(RegionStatus { block: held.block, pending })
    }

    pub(crate) fn nth_region(&self, at: usize) -> Option<(RegionId, RegionStatus)> {
        let (&id, _) = self.regions.iter().nth(at)?;
        Some((id, self.region(id)?))
    }

    pub(crate) fn admitted(&mut self, accepted: bool) {
        if accepted {
            self.stats.admitted += 1;
        } else {
            self.stats.refused += 1;
        }
    }

    pub(crate) fn stats(&self) -> SceneStats {
        let pending = self.queue.iter().map(|item| item.total - item.done).sum();
        SceneStats { pending, ..self.stats }
    }

    /// Every pool's counts but the dynamic slots', and the scene's image bytes.
    pub(crate) fn report(&self, report: &mut MemoryReport) {
        for pool in Pool::ALL {
            if pool != Pool::DynamicSlots {
                report.pools[pool as usize] = self.pools.counts(pool);
            }
        }
        report.image_bytes = self.image_bytes;
        for ((range, &capacity), &read) in
            report.compacted.iter_mut().zip(&self.triangles).zip(&self.compacted)
        {
            *range = PoolUse { capacity: u64::from(capacity), ..read };
        }
    }

    /// A frame of region `region` with a cull was submitted: its report is read once the
    /// region's point is reached.
    pub(crate) fn cull_submitted(&mut self, region: u32) {
        if self.objects.cull.is_some() {
            self.cull_frames += 1;
            self.unread[region as usize] = Some(self.cull_frames);
        }
    }

    /// Reads the report region `region` holds unread, its point reached, into the latest
    /// report and the counts of a frame that dropped anything or overflowed a light bin
    /// (`README.md`, "The cull's outputs").
    pub(crate) fn read_report(&mut self, device: &dyn Device, region: u32) -> Result<()> {
        let Some(frame) = self.unread[region as usize] else { return Ok(()) };
        let Some(report) = self.regions_buffers[region as usize].report else { return Ok(()) };
        let len = u64::from(CullCounts::BYTES);
        device.invalidate_buffer(report, 0, len)?;
        let mut bytes = [0; CullCounts::BYTES as usize];
        device.read_buffer(report, 0, len, &mut |read| bytes.copy_from_slice(read))?;
        self.unread[region as usize] = None;
        let counts = CullCounts::from_bytes(&bytes);
        let word = CullCounts::BINS_OVERFLOWED;
        let bins_overflowed = u32::from_le_bytes([0, 1, 2, 3].map(|at| bytes[word + at]));
        let ranges =
            PipelineRange::table(&self.triangles).expect("`with_scene` held the range table");
        let mut drawn = [0; crate::Pipeline::COUNT];
        let mut dropped = [0; crate::Pipeline::COUNT];
        for (axes, range) in (0..).zip(ranges) {
            let pipeline = crate::Pipeline::new(axes).expect("sixteen pipelines");
            let at = axes as usize;
            drawn[at] = counts.drawn(pipeline, range);
            dropped[at] = counts.dropped(pipeline, range);
        }
        let clusters_dropped = counts.clusters_dropped(self.entries);
        let entries = self.pools.counts_mut(Pool::Entries);
        entries.used = u64::from(counts.placed(self.entries));
        entries.peak = entries.peak.max(entries.used);
        entries.refused += u64::from(clusters_dropped);
        for ((range, &drawn), &dropped) in self.compacted.iter_mut().zip(&drawn).zip(&dropped) {
            range.used = u64::from(drawn);
            range.peak = range.peak.max(range.used);
            range.refused += u64::from(dropped);
        }
        let triangles: u64 = dropped.iter().map(|&count| u64::from(count)).sum();
        if triangles > 0 || clusters_dropped > 0 {
            self.stats.overflow_frames += 1;
            self.stats.triangles_dropped += triangles;
            self.stats.clusters_dropped += u64::from(clusters_dropped);
        }
        self.stats.bin_overflow_frames += u64::from(bins_overflowed > 0);
        // Regions are read in the order their points are reached, which is the order the
        // frames were submitted in, but a later report is never replaced by an earlier.
        if self.latest.is_none_or(|latest| latest.frame < frame) {
            self.latest = Some(CullReport {
                frame,
                counts,
                drawn,
                dropped,
                clusters_dropped,
                bins_overflowed,
            });
        }
        Ok(())
    }

    /// The latest report read.
    pub(crate) fn cull_report(&self) -> Option<CullReport> {
        self.latest
    }

    /// The pipelines a resident mesh has a part in, a bit for each by `Pipeline::index`:
    /// those the geometry pass draws.
    pub(crate) fn drawn_pipelines(&self) -> u32 {
        let resident = self.meshes.values().filter(|entry| entry.resident);
        resident.fold(0, |bits, entry| bits | entry.pipelines)
    }

    /// The heap slots a pass of frame `frame` that samples materials lists: the defaults'
    /// once they are carried, by this frame or an earlier one, and each written texture's,
    /// a leaving one's while `frame` is at or before the last frame that may list it
    /// (`README.md`, "The heap", "What a pass lists"). Before the defaults are carried
    /// their images are undefined, and a provider's draw in the geometry pass would
    /// sample them.
    pub(crate) fn listed_slots(&self, frame: u64) -> Vec<HeapSlot> {
        let first = self.heap.texture_first();
        let carried = match self.queue.iter().find(|item| item.of == Of::Defaults) {
            // Carried whole by this frame: the arrivals pass copies them before any draw.
            Some(item) => self.pack.as_ref().is_some_and(|pack| {
                pack.advanced.iter().any(|&(id, done)| id == item.id && done == item.total)
            }),
            None => true,
        };
        let defaults = [first, first + 1].into_iter().filter(|_| carried);
        let leaving = self.leaving.iter().filter(|(_, last)| *last >= frame);
        let leaving = leaving.map(|(entry, _)| entry);
        let textures = self.textures.values().chain(leaving).filter(|entry| entry.written);
        defaults.chain(textures.map(|entry| entry.slot)).map(HeapSlot).collect()
    }

    /// The heap slots the scene has written and not cleared: the defaults' and each
    /// texture's, leaving ones among them, for the renderer's drop.
    pub(crate) fn written_slots(&self) -> Vec<u32> {
        let first = self.heap.texture_first();
        let leaving = self.leaving.iter().map(|(entry, _)| entry);
        let textures = self.textures.values().chain(leaving).filter(|entry| entry.written);
        [first, first + 1].into_iter().chain(textures.map(|entry| entry.slot)).collect()
    }

    /// The images the scene holds, leaving ones among them, for the renderer's drop.
    pub(crate) fn images(&self) -> Vec<ImageHandle> {
        let textures = self.textures.values().map(|entry| entry.image);
        let leaving = self.leaving.iter().map(|(entry, _)| entry.image);
        let objects = &self.objects;
        textures
            .chain(leaving)
            .chain(objects.defaults)
            .chain(objects.scratch.iter().copied())
            .collect()
    }

    /// The items of the queue that hold an asset's handle, for the unit test of their life.
    #[cfg(test)]
    pub(crate) fn queued(&self) -> usize {
        let holds = |segment: &Segment| !matches!(segment.source, Source::Bytes(_));
        self.queue.iter().filter(|item| item.segments.iter().any(holds)).count()
    }

    /// The unit of each queued segment a frame carries whole but a texture's, whose bound is
    /// `arrival_bytes` itself.
    #[cfg(test)]
    pub(crate) fn units(&self) -> Vec<u64> {
        let units = self.queue.iter().flat_map(|item| &item.segments);
        let units = units.filter(|segment| !matches!(segment.target, Target::Image { .. }));
        units.map(|segment| segment.unit).collect()
    }

    /// The pool's free ranges: how a cycle of regions fragments it.
    #[cfg(test)]
    pub(crate) fn free_ranges(&self, pool: Pool) -> &[(u64, u64)] {
        self.pools.ranges(pool).free_ranges()
    }
}

/// The default sampler: nearest and repeating.
pub(crate) const DEFAULT_SAMPLER: SamplerDesc = SamplerDesc {
    magnify: Filter::Nearest,
    minify: Filter::Nearest,
    mip: Filter::Nearest,
    address_u: AddressMode::Repeat,
    address_v: AddressMode::Repeat,
};
