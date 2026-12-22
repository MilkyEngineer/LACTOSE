//! The provider on null (`README.md`, "Proof"): what `Terrain::new` refuses and that it
//! leaves nothing made, the buffers' usages and classes, `admit`'s whole refusals with the
//! pools and the counters, and a stage held to its row; `geometry`'s four shapes and the
//! provider's first frame, alone through `GeometryDraws::declare` and in a renderer's frame,
//! recorded and submitted through the graph under one queue and several; no staging range
//! written while a frame in flight reads it, with frames held; and the copy and the
//! geometry pass in one submit under each queue layout, which a compute pass between them
//! splits. Every write of the staging buffer is followed by a flush of its range, read from
//! a device that wraps null.

use std::sync::Arc;

use lactose_asset_api::{Asset, AssetVersion, UntypedHandle};
use lactose_core::{Error, ErrorKind, Result};
use lactose_ecs::RegionId;
use lactose_renderer::graph::{BufferAccess, BufferImport, BufferUse, ComputePassDecl, FrameDecl};
use lactose_renderer::{
    FeatureView, GeometryDraws, PoolUse, RegionArrival, RenderFeature, StagePair, Target,
};
use lactose_rhi_api::{
    BufferCopy, BufferDesc, BufferHandle, BufferState, BufferUsage, ConstantSlot, ConstantType,
    CookedShader, Device, HeapArray, HeapArrayKind, HeapForm, HeapUse, MemoryClass, QueueLayout,
    QueuePath, QueueRole, ShaderStage, ShaderTarget, Sharing, StateOn, TimelineHandle,
    TimelinePoint,
};
use lactose_task::JobContext;
use lactose_terrain::{
    HeightTile, Terrain, TerrainDesc, TerrainMemory, TerrainPool, TerrainPush, TerrainStats,
    TerrainSurface, TileEntry, TileStatus, clipmap, tile_asset,
};

use frames::{Alone, End, InRenderer, LIT, PATIENCE, run};
use watched::{Command, Submitted, Watched};

mod frames;
mod watched;

/// A stage null takes: the smallest SPIR-V module it reads, with the terrain's row of
/// `stage`.
fn stage(stage: ShaderStage) -> CookedShader {
    let outputs = if stage == ShaderStage::Fragment { Target::G_BUFFER_MASK } else { 0 };
    CookedShader {
        stage,
        target: ShaderTarget::SpirV,
        entry: "main".to_owned(),
        code: [0x0723_0203_u32, 0x0001_0000, 0, 1, 0]
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect(),
        heap: None,
        constants: Vec::new(),
        push_bytes: TerrainPush::BYTES,
        inputs: 0,
        outputs,
        workgroup: None,
        varyings: Vec::new(),
    }
}

/// The terrain's two stages as null takes them.
fn stages() -> [CookedShader; 2] {
    [ShaderStage::Vertex, ShaderStage::Fragment].map(stage)
}

const SURFACE: TerrainSurface = TerrainSurface { base_colour: [0.25, 0.5, 0.75], roughness: 0.875 };

/// A description of side 32 over `stages`: a capacity of three, a table two wide and one
/// staging slot.
fn desc(stages: &[CookedShader; 2]) -> TerrainDesc<'_> {
    TerrainDesc {
        side: 32,
        capacity: 3,
        table: 2,
        staging: 1,
        stages: StagePair { vertex: &stages[0], fragment: &stages[1] },
        lit: LIT,
        surface: SURFACE,
    }
}

fn ok<T>(result: Result<T>) -> T {
    result.unwrap_or_else(|error| panic!("{error}"))
}

fn refused<T>(result: Result<T>) -> Error {
    match result {
        Ok(_) => panic!("refused"),
        Err(error) => error,
    }
}

/// The bytes a tile of side 32 queues: its samples and its entry.
const QUEUED: u64 = 4 * 33 * 33 + 16;

/// A tile of side `side` on `cell`, every sample `height`.
fn tile(cell: [i32; 2], side: u32, height: f32) -> HeightTile {
    let samples = vec![height; (side as usize + 1) * (side as usize + 1)];
    ok(HeightTile::new(cell, side, samples))
}

/// Region `n`'s tile handle.
fn handle(n: u64, tile: HeightTile) -> UntypedHandle {
    let version = AssetVersion::from_bits(1).expect("non-zero");
    UntypedHandle::new(tile_asset(RegionId(n)).id(), version, tile)
}

/// Every state `admit` may change but the counts: what a whole refusal leaves as it was.
fn held(terrain: &Terrain, regions: &[u64]) -> (Vec<Option<TileStatus>>, [(u64, u64); 3]) {
    let statuses = regions.iter().map(|&n| terrain.region(RegionId(n))).collect();
    let pools = terrain.memory().pools.map(|pool| (pool.used, pool.peak));
    (statuses, pools)
}

/// Each host write of the staging buffer is followed at once by a flush of its range.
fn each_write_flushed(device: &Watched) {
    let seen = device.seen();
    let mut host = seen.host.iter();
    while let Some(&(flush, buffer, offset, len)) = host.next() {
        assert!(!flush, "a flush with no write before it");
        assert_eq!(host.next(), Some(&(true, buffer, offset, len)), "the write's flush");
    }
}

/// `new` makes the two buffers, each with its usage and class and the description's
/// bytes, writes the staging buffer's empty table and flushes it, and makes one pipeline;
/// it refuses each row of its description, the first of two faults, with nothing made;
/// a create that fails at any step leaves nothing made; and the drop destroys all of it.
#[test]
fn new_refuses_each_row() {
    let stages = stages();
    let device = Watched::new(true);
    let terrain = ok(Terrain::new(device.clone(), &desc(&stages)));
    let table = 16 * 2 * 2;
    let (device_bytes, upload_bytes) = (table + 3 * 4 * 33 * 33, table + QUEUED);
    assert_eq!(desc(&stages).tile_bytes(), 4 * 33 * 33);
    assert_eq!(desc(&stages).device_bytes(), device_bytes);
    assert_eq!(desc(&stages).upload_bytes(), upload_bytes);
    {
        let seen = device.seen();
        let buffers: Vec<_> = seen
            .buffers
            .iter()
            .map(|(label, _, size, usage, memory)| (label.as_str(), *size, *usage, *memory))
            .collect();
        let tiles = BufferUsage::DEVICE_ADDRESS.union(BufferUsage::COPY_DESTINATION);
        let want = [
            ("terrain tiles", device_bytes, tiles, MemoryClass::Device),
            ("terrain staging", upload_bytes, BufferUsage::COPY_SOURCE, MemoryClass::Upload),
        ];
        assert_eq!(buffers, want);
        let staging = seen.buffers[1].1;
        assert_eq!(seen.host, [(false, staging, 0, table), (true, staging, 0, table)]);
        let pipelines: Vec<&str> = seen.pipelines.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(pipelines, ["terrain"]);
        assert_eq!(seen.live, 3);
    }
    let memory = terrain.memory();
    assert_eq!((memory.device_bytes, memory.upload_bytes), (device_bytes, upload_bytes));
    let capacities = memory.pools.map(|pool| pool.capacity);
    assert_eq!(capacities, [3, 4, 1]);
    assert_eq!(memory.pools.map(|pool| pool.used), [0; 3]);
    assert_eq!(terrain.stats(), TerrainStats::default());
    drop(terrain);
    assert_eq!(device.seen().live, 0, "the drop destroys the buffers and the pipeline");

    // Each row, refused by its field with nothing made.
    type Edit = fn(&mut TerrainDesc<'_>);
    let rows: [(&str, Edit); 17] = [
        ("`side`", |desc| desc.side = 0),
        ("`side`", |desc| desc.side = 48),
        ("`side`", |desc| desc.side = 2048),
        ("`capacity`", |desc| desc.capacity = 0),
        ("`table`", |desc| desc.table = 0),
        ("`table`", |desc| desc.table = 3),
        ("`table`", |desc| desc.table = 512),
        ("`staging`", |desc| desc.staging = 0),
        ("`staging`", |desc| desc.staging = 4),
        // A tiles buffer of 4 GiB or more: 1022 tiles of side 1024 beside the widest table.
        ("`capacity`", |desc| {
            (desc.side, desc.table, desc.capacity, desc.staging) = (1024, 256, 1022, 1);
        }),
        ("`surface.base_colour`", |desc| desc.surface.base_colour[0] = 1.5),
        ("`surface.base_colour`", |desc| desc.surface.base_colour[1] = -0.25),
        ("`surface.base_colour`", |desc| desc.surface.base_colour[2] = f32::NAN),
        ("`surface.roughness`", |desc| desc.surface.roughness = 1.0 + f32::EPSILON),
        ("`surface.roughness`", |desc| desc.surface.roughness = f32::NAN),
        // The first of two faults.
        ("`capacity`", |desc| (desc.capacity, desc.table) = (0, 3)),
        ("`table`", |desc| (desc.table, desc.surface.roughness) = (3, 2.0)),
    ];
    for (field, edit) in rows {
        let device = Watched::new(true);
        let mut desc = desc(&stages);
        edit(&mut desc);
        let error = refused(Terrain::new(device.clone(), &desc));
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
        assert!(error.message().contains(field), "{field}: {error}");
        assert_eq!(device.seen().creates, 0, "{field}: nothing made");
    }
    // The bound itself: 1021 such tiles are below 2^32 bytes, 1022 are not.
    let mut wide = desc(&stages);
    (wide.side, wide.table, wide.capacity) = (1024, 256, 1021);
    assert!(wide.device_bytes() < 1 << 32);
    wide.capacity = 1022;
    assert!(wide.device_bytes() >= 1 << 32);

    // A create that fails at each step, and the empty table's write, leave nothing made.
    for at in 1..=3 {
        let device = Watched::new(true);
        device.seen().fail_at = Some(at);
        let error = refused(Terrain::new(device.clone(), &desc(&stages)));
        assert_eq!(error.kind(), ErrorKind::ResourceExhausted, "create {at}: {error}");
        assert_eq!(device.seen().live, 0, "create {at}");
    }
    let device = Watched::new(true);
    device.seen().fail_writes = true;
    let error = refused(Terrain::new(device.clone(), &desc(&stages)));
    assert_eq!(error.message(), "the test's failed write");
    let seen = device.seen();
    assert_eq!((seen.live, seen.pipelines.len()), (0, 0));
}

/// `admit`'s refusals, each whole and in the README's order, on a device that reports
/// `coherent_host_memory` and on one that does not; the pools, their peaks and refusals;
/// the counters; `region`; a tile that waits for a staging slot; and `release`.
#[test]
fn each_refusal_is_whole_and_counted() {
    for coherent in [true, false] {
        refusals(coherent);
    }
}

fn refusals(coherent: bool) {
    let stages = stages();
    let device = Watched::new(coherent);
    let mut terrain = ok(Terrain::new(device.clone(), &desc(&stages)));
    let regions = [1, 2, 3, 4, 5, 6];
    let admit = |terrain: &mut Terrain, n: u64, assets: &[UntypedHandle]| {
        terrain.admit(&RegionArrival { region: RegionId(n), assets })
    };

    // A set with no tile holds nothing and answers zero, and is no refusal.
    assert_eq!(ok(admit(&mut terrain, 9, &[])), 0);
    assert_eq!(terrain.region(RegionId(9)), None);

    // Region 1, staged at once into the one slot.
    assert_eq!(ok(admit(&mut terrain, 1, &[handle(1, tile([0, 0], 32, 1.0))])), QUEUED);
    let status = TileStatus { cell: [0, 0], pending: QUEUED };
    assert_eq!(terrain.region(RegionId(1)), Some(status));
    let pool = |capacity, used, peak, refused| PoolUse { capacity, used, peak, refused };
    let memory = terrain.memory();
    assert_eq!(memory.pools, [pool(3, 1, 1, 0), pool(4, 1, 1, 0), pool(1, 1, 1, 0)]);

    // Each refusal, whole: what is held and the pools' uses and peaks are as they were.
    let before = held(&terrain, &regions);
    let index = UntypedHandle::from_index(
        tile_asset(RegionId(2)).id(),
        AssetVersion::from_bits(1).expect("non-zero"),
        HeightTile::KIND,
    );
    let cases: [(u64, Vec<UntypedHandle>, ErrorKind, &str); 4] = [
        (1, vec![handle(1, tile([3, 3], 32, 1.0))], ErrorKind::InvalidData, "already"),
        (2, vec![index], ErrorKind::InvalidData, "not a loaded height tile"),
        (2, vec![handle(2, tile([1, 0], 64, 1.0))], ErrorKind::InvalidData, "side 64"),
        (2, vec![handle(2, tile([0, 0], 32, 1.0))], ErrorKind::InvalidData, "cell"),
    ];
    for (count, (n, assets, kind, names)) in (1..).zip(cases) {
        let error = refused(admit(&mut terrain, n, &assets));
        assert_eq!((error.kind(), error.message().contains(names)), (kind, true), "{error}");
        assert_eq!(held(&terrain, &regions), before, "{error}");
        assert_eq!(terrain.stats().refused, count);
    }
    // A cell two table widths away shares region 1's entry.
    let error = refused(admit(&mut terrain, 2, &[handle(2, tile([2, 0], 32, 1.0))]));
    assert_eq!(error.kind(), ErrorKind::ResourceExhausted);
    assert!(error.message().contains("Table"), "{error}");
    assert_eq!(held(&terrain, &regions), before);
    assert_eq!(terrain.memory().pools.map(|pool| pool.refused), [0, 1, 0]);

    // Two more take the tile slots, and wait for the one staging slot.
    assert_eq!(ok(admit(&mut terrain, 2, &[handle(2, tile([1, 0], 32, 2.0))])), QUEUED);
    assert_eq!(ok(admit(&mut terrain, 3, &[handle(3, tile([0, 1], 32, 3.0))])), QUEUED);
    let memory = terrain.memory();
    assert_eq!(memory.pools, [pool(3, 3, 3, 0), pool(4, 3, 3, 1), pool(1, 1, 1, 0)]);
    let pending = |n| terrain.region(RegionId(n)).map(|status| status.pending);
    assert_eq!([pending(1), pending(2), pending(3)], [Some(QUEUED); 3]);

    // No tile slot: `Tiles`; and on an entry held too, `Tiles` named and both counted.
    let before = held(&terrain, &regions);
    let error = refused(admit(&mut terrain, 4, &[handle(4, tile([1, 1], 32, 4.0))]));
    assert_eq!(error.kind(), ErrorKind::ResourceExhausted);
    assert!(error.message().contains("Tiles"), "{error}");
    assert_eq!(terrain.memory().pools.map(|pool| pool.refused), [1, 1, 0]);
    let error = refused(admit(&mut terrain, 5, &[handle(5, tile([2, 2], 32, 4.0))]));
    assert!(error.message().contains("Tiles"), "{error}");
    assert_eq!(terrain.memory().pools.map(|pool| pool.refused), [2, 2, 0]);
    assert_eq!(held(&terrain, &regions), before);

    // A write the device refuses: room is made by releasing region 3, which waited.
    assert!(terrain.release(RegionId(3)));
    assert!(!terrain.release(RegionId(3)), "a region not held");
    assert_eq!(terrain.region(RegionId(3)), None);
    let used = terrain.memory().pools.map(|pool| pool.used);
    assert_eq!(used, [2, 2, 1]);
    let stats = terrain.stats();
    let want = TerrainStats { admitted: 3, refused: 7, released: 1, waited: 2, carried: 0 };
    assert_eq!(stats, want);
    each_write_flushed(&device);
    flushes_with_a_slot_free(coherent);
}

/// The device's refusal of the staging write is the arrival's, whole and counted; with the
/// write allowed again the same arrival is taken.
fn flushes_with_a_slot_free(coherent: bool) {
    let stages = stages();
    let device = Watched::new(coherent);
    let mut terrain = ok(Terrain::new(device.clone(), &desc(&stages)));
    let assets = [handle(6, tile([0, 0], 32, 6.0))];
    let arrival = RegionArrival { region: RegionId(6), assets: &assets };
    device.seen().fail_writes = true;
    let error = refused(terrain.admit(&arrival));
    assert_eq!(error.message(), "the test's failed write");
    assert_eq!(terrain.region(RegionId(6)), None);
    assert_eq!(terrain.memory().pools.map(|pool| pool.used), [0; 3]);
    assert_eq!(terrain.memory().pools.map(|pool| pool.refused), [0; 3]);
    assert_eq!(terrain.stats().refused, 1);
    device.seen().fail_writes = false;
    assert_eq!(ok(terrain.admit(&arrival)), QUEUED);
    let memory: TerrainMemory = terrain.memory();
    assert_eq!(memory.pools.map(|pool| pool.used), [1, 1, 1]);

    // The slot's bytes: the entry, then the samples, written and flushed as one range.
    let seen = device.seen();
    let staging = seen.buffers[1].1;
    let slot = (true, staging, 64, QUEUED);
    assert_eq!(seen.host.last(), Some(&slot));
    drop(seen);
    each_write_flushed(&device);
    let bytes = device.seen().bytes.last().cloned().expect("the slot's write");
    // Tile slot 0 begins after the table's four entries: word 16.
    let entry = TileEntry { cell: [0, 0], first: 16, reserved: 0 };
    assert_eq!(bytes[..16], entry.to_bytes());
    assert_eq!(bytes.len() as u64, QUEUED);
    assert!(bytes[16..].as_chunks::<4>().0.iter().all(|word| *word == 6.0f32.to_le_bytes()));
}

/// Each stage held to its row, one column at a time: its kind, its push block, no heap, no
/// constant, its `inputs` and its `outputs`; each refused by the stage and the column, with
/// nothing made.
#[test]
fn a_stage_that_misses_its_row_is_refused() {
    type Edit = fn(&mut CookedShader);
    let columns: [(&str, Edit); 6] = [
        ("stage", |shader| shader.stage = ShaderStage::Compute),
        ("push block", |shader| shader.push_bytes = TerrainPush::BYTES - 8),
        ("heap", |shader| {
            shader.heap = Some(HeapUse {
                form: HeapForm::FixedArray,
                set: 0,
                arrays: vec![HeapArray {
                    kind: HeapArrayKind::SampledImage2d,
                    binding: 0,
                    capacity: 1,
                }],
            });
        }),
        ("constants", |shader| {
            shader.constants = vec![ConstantSlot { id: 0, ty: ConstantType::Float }];
        }),
        ("inputs", |shader| shader.inputs = Target::G_BUFFER_MASK),
        ("outputs", |shader| shader.outputs ^= 0b10),
    ];
    for (index, name) in [(0, "vertex"), (1, "fragment")] {
        for (column, edit) in columns {
            let mut stages = stages();
            edit(&mut stages[index]);
            let device = Watched::new(true);
            let error = refused(Terrain::new(device.clone(), &desc(&stages)));
            assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
            let names = format!("the terrain's {name} stage's {column}: ");
            assert!(error.message().starts_with(&names), "{names}: {error}");
            assert_eq!(device.seen().creates, 0, "{name} {column}: nothing made");
        }
    }
    // The pools' order is the refusal's naming order.
    assert_eq!(TerrainPool::ALL.map(TerrainPool::index), [0, 1, 2]);
}

// ---- Frames ----

/// The label of the renderer's geometry pass, which its frame records the terrain's draw in.
const GEOMETRY_PASS: &str = "cheddar::geometry";

/// The staging buffer's and the tiles buffer's layout for a description of side 32 and a
/// table two wide: the copy's regions a frame is held to.
const TABLE: u64 = 16 * 2 * 2;
const TILE: u64 = 4 * 33 * 33;
const STAGED: u64 = 16 + TILE;

/// The whole empty table, alone.
const EMPTY_TABLE: BufferCopy = BufferCopy { source_offset: 0, destination_offset: 0, size: TABLE };

/// Entry `entry` written from staging slot `slot`.
fn entry(entry: u64, slot: u64) -> BufferCopy {
    let source_offset = TABLE + slot * STAGED;
    BufferCopy { source_offset, destination_offset: 16 * entry, size: 16 }
}

/// Tile slot `tile`'s samples written from staging slot `slot`.
fn samples(tile: u64, slot: u64) -> BufferCopy {
    let source_offset = TABLE + slot * STAGED + 16;
    BufferCopy { source_offset, destination_offset: TABLE + tile * TILE, size: TILE }
}

/// Entry `entry` emptied, from the staging buffer's empty table.
fn emptied(entry: u64) -> BufferCopy {
    BufferCopy { source_offset: 16 * entry, destination_offset: 16 * entry, size: 16 }
}

/// The terrain's part of a frame, read from the frame's submits.
#[derive(Debug, Default)]
struct Part {
    /// Each `copy_buffer` call into the tiles buffer: its regions.
    copies: Vec<Vec<BufferCopy>>,
    /// Each draw of the terrain's pipeline: the commands from its bind to its draw.
    draws: Vec<Vec<Command>>,
    /// The state the frame's first transition of the tiles buffer takes it from.
    tiles_from: Option<BufferState>,
    /// The same of the staging buffer.
    staging_from: Option<BufferState>,
    /// The submits the frame made.
    submits: usize,
    /// The submit each copy is in.
    copy_submits: Vec<usize>,
}

impl Part {
    /// Reads the terrain's part of `submits`, and holds it to what every frame keeps: the
    /// tiles buffer named on the graphics queue alone, and copied from the staging buffer
    /// alone; at most one copy, before every draw; and the copy's regions disjoint in the
    /// tiles buffer.
    fn of(device: &Watched, submits: &[Submitted]) -> Self {
        let (tiles, staging, pipeline) = {
            let seen = device.seen();
            (seen.buffer("terrain tiles"), seen.buffer("terrain staging"), seen.pipeline("terrain"))
        };
        let mut part = Self { submits: submits.len(), ..Self::default() };
        let (mut copied, mut drawn) = (Vec::new(), Vec::new());
        for (at, submit) in submits.iter().enumerate() {
            let mut bound = false;
            let mut since = Vec::new();
            for (index, command) in submit.commands.iter().enumerate() {
                let names = match command {
                    Command::Transition(transition) => transition.buffer == tiles,
                    Command::Copy { destination, .. } => *destination == tiles,
                    Command::PushAddress(_, buffer) => *buffer == tiles,
                    _ => false,
                };
                let queue = submit.queue;
                assert!(!names || queue == QueueRole::Graphics, "{command:?} on {queue:?}");
                match command {
                    Command::Transition(transition) => {
                        if transition.buffer == tiles {
                            assert_eq!(transition.from.queue, QueueRole::Graphics);
                            part.tiles_from.get_or_insert(transition.from.state);
                        } else if transition.buffer == staging {
                            part.staging_from.get_or_insert(transition.from.state);
                        }
                    }
                    Command::Copy { source, destination, regions } if *destination == tiles => {
                        assert_eq!(*source, staging, "the tiles buffer is copied from staging");
                        part.copies.push(regions.clone());
                        part.copy_submits.push(at);
                        copied.push((at, index));
                    }
                    Command::RenderPass(_) | Command::ComputePass => bound = false,
                    Command::Bind(bind) => {
                        bound = *bind == pipeline;
                        since = vec![command.clone()];
                    }
                    Command::Draw(..) if bound => {
                        since.push(command.clone());
                        part.draws.push(core::mem::take(&mut since));
                        drawn.push((at, index));
                        bound = false;
                    }
                    _ if bound => since.push(command.clone()),
                    _ => {}
                }
            }
        }
        assert!(part.copies.len() <= 1, "at most one copy a frame: {:?}", part.copies);
        let first = copied.iter().all(|copy| drawn.iter().all(|draw| copy < draw));
        assert!(first, "the copy before the draw: {copied:?}, {drawn:?}");
        for regions in &part.copies {
            for (n, one) in regions.iter().enumerate() {
                for other in &regions[n + 1..] {
                    let disjoint = one.destination_offset + one.size <= other.destination_offset
                        || other.destination_offset + other.size <= one.destination_offset;
                    assert!(disjoint, "{one:?} and {other:?} overlap: {regions:?}");
                }
            }
        }
        part
    }

    /// Whether the frame drew the terrain, its one draw held to its commands: the
    /// pipeline, the camera's address, the tiles buffer's, the tail and the draw.
    fn drew(&self, device: &Watched) -> bool {
        let Some(draw) = self.draws.first() else { return false };
        assert_eq!(self.draws.len(), 1, "one draw: {:?}", self.draws);
        let (tiles, pipeline) = {
            let seen = device.seen();
            (seen.buffer("terrain tiles"), seen.pipeline("terrain"))
        };
        let push = TerrainPush {
            view: 0,
            tiles: 0,
            base_colour: SURFACE.base_colour,
            roughness: SURFACE.roughness,
            side: 32,
            table: 2,
        };
        assert_eq!(draw.len(), 5, "{draw:?}");
        assert_eq!(draw[0], Command::Bind(pipeline));
        assert!(matches!(draw[1], Command::PushAddress(0, _)), "{draw:?}");
        assert_eq!(draw[2], Command::PushAddress(8, tiles));
        assert_eq!(draw[3], Command::PushBytes(TerrainPush::TAIL, push.tail().to_vec()));
        assert_eq!(draw[4], Command::Draw(0..clipmap::VERTICES, 0..1));
        true
    }

    /// The copy's regions, or none.
    fn copied(&self) -> Option<&[BufferCopy]> {
        self.copies.first().map(Vec::as_slice)
    }
}

/// Where the terrain's frames are declared.
#[derive(Clone, Copy, Debug)]
enum Mode {
    /// Alone, through `GeometryDraws::declare`.
    Alone,
    /// In a renderer's frame, the terrain registered with it.
    InRenderer,
}

/// A terrain on a watched null, and where its frames are declared.
struct Rig {
    device: Arc<Watched>,
    on: On,
}

enum On {
    Alone(Box<Alone>, Box<Terrain>),
    InRenderer(Box<InRenderer>),
}

impl Rig {
    /// `desc`'s terrain with `staging` staging slots, on a watched null of `queues`.
    fn new(mode: Mode, queues: QueueLayout, staging: u32) -> Self {
        let device = Watched::with(true, queues);
        let stages = stages();
        let mut desc = desc(&stages);
        desc.staging = staging;
        let terrain = ok(Terrain::new(device.clone(), &desc));
        let on = match mode {
            Mode::Alone => On::Alone(Box::new(Alone::new(&device)), Box::new(terrain)),
            Mode::InRenderer => On::InRenderer(Box::new(InRenderer::new(&device, terrain, None))),
        };
        Self { device, on }
    }

    fn terrain(&mut self) -> &mut Terrain {
        match &mut self.on {
            On::Alone(_, terrain) => terrain,
            On::InRenderer(rig) => rig.terrain(),
        }
    }

    /// Admits region `n`'s tile on `cell`; the bytes it answers.
    fn admit(&mut self, n: u64, cell: [i32; 2]) -> u64 {
        let assets = [handle(n, tile(cell, 32, n as f32))];
        ok(self.terrain().admit(&RegionArrival { region: RegionId(n), assets: &assets }))
    }

    /// How many bytes region `n`'s tile owes, where the terrain holds one.
    fn pending(&mut self, n: u64) -> Option<u64> {
        self.terrain().region(RegionId(n)).map(|status| status.pending)
    }

    /// A frame declared, recorded and ended as `end` says, submitted and waited for but
    /// where it is torn: the terrain's part of it.
    fn frame(&mut self, end: End, ctx: &mut JobContext<'_>) -> Part {
        self.device.take_submits();
        match &mut self.on {
            On::Alone(alone, terrain) => {
                let point = ok(alone.frame(terrain, None, end != End::Torn, ctx));
                match (end, point) {
                    (End::Torn, _) => terrain.torn(),
                    (_, Some(point)) => {
                        assert!(ok(self.device.wait_timeline(point, PATIENCE)));
                        if end == End::Submitted {
                            terrain.submitted(point);
                        }
                    }
                    (_, None) => panic!("a submitted frame has a point"),
                }
            }
            On::InRenderer(rig) => {
                ok(rig.frame(end, ctx));
            }
        }
        Part::of(&self.device, &self.device.take_submits())
    }
}

/// `geometry`'s four shapes, each recorded and submitted through the graph, alone and in a
/// renderer's frame, under one queue and under a queue for each role: the copy alone, which
/// is the provider's first frame; nothing; the copy and the draw; the draw alone; a released
/// tile's entry emptied, the copy alone; after a torn frame whose tile was released and
/// whose tile slot and entry are taken by a tile carried next, a copy computed from what
/// the provider holds then; and after a first frame ended by neither call, the empty table
/// copied again. Each frame holds to `Part::of`'s rules, and imports a buffer from
/// `Undefined` exactly where the README says.
#[test]
fn geometry_declares_one_of_four_shapes() {
    for queues in [QueueLayout::ONE, QueueLayout::SEVERAL] {
        for mode in [Mode::Alone, Mode::InRenderer] {
            run(move |ctx| shapes(mode, queues, ctx));
        }
    }
}

fn shapes(mode: Mode, queues: QueueLayout, ctx: &mut JobContext<'_>) {
    let case = format!("{mode:?} under {queues:?}");
    let mut rig = Rig::new(mode, queues, 3);
    let device = rig.device.clone();
    let undefined = Some(BufferState::Undefined);

    // The first frame: the copy alone, of the empty table, both buffers from `Undefined`.
    let part = rig.frame(End::Submitted, ctx);
    assert_eq!((part.copied(), part.drew(&device)), (Some(&[EMPTY_TABLE][..]), false), "{case}");
    assert_eq!((part.tiles_from, part.staging_from), (undefined, undefined), "{case}");

    // Nothing held and nothing owed: nothing.
    let part = rig.frame(End::Submitted, ctx);
    assert_eq!((part.copied(), part.drew(&device)), (None, false), "{case}");
    assert_eq!((part.tiles_from, part.staging_from), (None, None), "{case}");

    // A tile: the copy and the draw, the tiles buffer from `ShaderRead`.
    assert_eq!(rig.admit(1, [0, 0]), QUEUED);
    let part = rig.frame(End::Submitted, ctx);
    let want = [entry(0, 0), samples(0, 0)];
    assert_eq!((part.copied(), part.drew(&device)), (Some(&want[..]), true), "{case}");
    assert_eq!(part.tiles_from, Some(BufferState::ShaderRead), "{case}");
    assert_eq!(rig.pending(1), Some(0), "{case}");

    // The draw alone.
    let part = rig.frame(End::Submitted, ctx);
    assert_eq!((part.copied(), part.drew(&device)), (None, true), "{case}");
    assert_ne!(part.tiles_from, undefined, "{case}");

    // A draw-only frame torn: the next draw-only frame imports the tiles buffer from
    // `Undefined`, and the one after it from the state that one left.
    let part = rig.frame(End::Torn, ctx);
    assert_eq!(part.submits, 0, "{case}: a torn frame submits nothing");
    let part = rig.frame(End::Submitted, ctx);
    assert_eq!((part.copied(), part.drew(&device)), (None, true), "{case}");
    assert_eq!(part.tiles_from, undefined, "{case}: the draw-only frame after the torn one");
    let part = rig.frame(End::Submitted, ctx);
    assert_eq!((part.copied(), part.drew(&device)), (None, true), "{case}");
    assert_ne!(part.tiles_from, undefined, "{case}: a draw-only frame after a draw-only one");

    // The tile released: its entry emptied, the copy alone, from the state the draws left.
    assert!(rig.terrain().release(RegionId(1)));
    let part = rig.frame(End::Submitted, ctx);
    let want = [emptied(0)];
    assert_eq!((part.copied(), part.drew(&device)), (Some(&want[..]), false), "{case}");
    assert_eq!(part.tiles_from, Some(BufferState::ShaderRead), "{case}: the copy after the draws");

    // A torn frame: tiles 2 and 3 staged and named, the frame torn, tile 2 released and its
    // tile slot and entry taken at once by tile 4, carried next with tile 3. The frame after
    // imports both buffers from `Undefined`.
    assert_eq!(rig.admit(2, [1, 0]), QUEUED);
    assert_eq!(rig.admit(3, [0, 1]), QUEUED);
    let part = rig.frame(End::Torn, ctx);
    assert_eq!(part.submits, 0, "{case}: a torn frame submits nothing");
    assert!(rig.terrain().release(RegionId(2)));
    // Entry 1, two table widths west of tile 2's cell.
    assert_eq!(rig.admit(4, [-1, 0]), QUEUED);
    let part = rig.frame(End::Submitted, ctx);
    let want = [entry(1, 2), samples(0, 2), entry(2, 1), samples(1, 1)];
    assert_eq!((part.copied(), part.drew(&device)), (Some(&want[..]), true), "{case}");
    assert_eq!((part.tiles_from, part.staging_from), (undefined, undefined), "{case}");
    let part = rig.frame(End::Submitted, ctx);
    assert_eq!((part.copied(), part.drew(&device)), (None, true), "{case}");
    let stats = rig.terrain().stats();
    let want = TerrainStats { admitted: 4, refused: 0, released: 2, waited: 0, carried: 3 };
    assert_eq!(stats, want, "{case}");

    // A first frame ended by neither call: the next copies the empty table again, alone,
    // from `Undefined`; the one after carries the tiles admitted before the first.
    let mut rig = Rig::new(mode, queues, 3);
    let device = rig.device.clone();
    assert_eq!(rig.admit(1, [0, 0]), QUEUED);
    assert_eq!(rig.admit(2, [1, 1]), QUEUED);
    let part = rig.frame(End::Neither, ctx);
    assert_eq!((part.copied(), part.drew(&device)), (Some(&[EMPTY_TABLE][..]), false), "{case}");
    let part = rig.frame(End::Submitted, ctx);
    assert_eq!((part.copied(), part.drew(&device)), (Some(&[EMPTY_TABLE][..]), false), "{case}");
    assert_eq!((part.tiles_from, part.staging_from), (undefined, undefined), "{case}");
    let part = rig.frame(End::Submitted, ctx);
    let want = [entry(0, 0), samples(0, 0), entry(3, 1), samples(1, 1)];
    assert_eq!((part.copied(), part.drew(&device)), (Some(&want[..]), true), "{case}");
    assert_eq!(part.tiles_from, Some(BufferState::ShaderRead), "{case}");
}

/// The provider's first frame, with tiles admitted before it, records and submits as the
/// copy of the empty table alone and draws nothing; the second carries the tiles and draws
/// them. Alone and in a renderer's frame, under one queue and under a queue for each role.
#[test]
fn the_first_frame_copies_the_empty_table_alone() {
    for queues in [QueueLayout::ONE, QueueLayout::SEVERAL] {
        for mode in [Mode::Alone, Mode::InRenderer] {
            run(move |ctx| {
                let case = format!("{mode:?} under {queues:?}");
                let mut rig = Rig::new(mode, queues, 2);
                let device = rig.device.clone();
                assert_eq!(rig.admit(1, [0, 0]), QUEUED);
                assert_eq!(rig.admit(2, [-1, -1]), QUEUED);
                let first = rig.frame(End::Submitted, ctx);
                let shape = (first.copied(), first.drew(&device));
                assert_eq!(shape, (Some(&[EMPTY_TABLE][..]), false), "{case}");
                let pending = [rig.pending(1), rig.pending(2)];
                assert_eq!(pending, [Some(QUEUED); 2], "{case}: owed after the first frame");
                let second = rig.frame(End::Submitted, ctx);
                let want = [entry(0, 0), samples(0, 0), entry(3, 1), samples(1, 1)];
                assert_eq!((second.copied(), second.drew(&device)), (Some(&want[..]), true));
                let pending = [rig.pending(1), rig.pending(2)];
                assert_eq!(pending, [Some(0); 2], "{case}: carried by the second frame");
                assert_eq!(rig.terrain().stats().carried, 2, "{case}");
            });
        }
    }
}

/// Frames of a terrain alone on a watched null, a frame's submit held where the test asks
/// behind a point of a timeline of the test's own, so that it is pending until the test
/// signals the point.
struct Flight {
    device: Arc<Watched>,
    alone: Alone,
    hold: TimelineHandle,
    held: u64,
}

impl Flight {
    fn new(device: &Arc<Watched>) -> Self {
        let hold = ok(device.create_timeline(0));
        Self { device: device.clone(), alone: Alone::new(device), hold, held: 0 }
    }

    /// A frame submitted behind a point not yet signalled: its point, that point and its
    /// part.
    fn held(
        &mut self,
        terrain: &Terrain,
        ctx: &mut JobContext<'_>,
    ) -> (TimelinePoint, TimelinePoint, Part) {
        self.held += 1;
        let hold = TimelinePoint { timeline: self.hold, value: self.held };
        let point = ok(self.alone.frame(terrain, Some(hold), true, ctx)).expect("submitted");
        (point, hold, Part::of(&self.device, &self.device.take_submits()))
    }

    /// A frame submitted with no hold of its own, pending until every frame before it on
    /// the queue has run: its point and its part.
    fn free(&mut self, terrain: &Terrain, ctx: &mut JobContext<'_>) -> (TimelinePoint, Part) {
        let point = ok(self.alone.frame(terrain, None, true, ctx)).expect("submitted");
        (point, Part::of(&self.device, &self.device.take_submits()))
    }

    /// A frame recorded and dropped, as a torn frame is: no submit.
    fn recorded(&mut self, terrain: &Terrain, ctx: &mut JobContext<'_>) {
        assert!(ok(self.alone.frame(terrain, None, false, ctx)).is_none());
        assert!(self.device.take_submits().is_empty());
    }

    /// Signals `hold`, and waits for `point`.
    fn release(&self, hold: TimelinePoint, point: TimelinePoint) {
        ok(self.device.signal_timeline(hold));
        assert!(ok(self.device.wait_timeline(point, PATIENCE)));
    }

    /// No host write so far overlapped a range a submit not complete reads.
    fn clean(&self, step: &str) {
        let overlaps = core::mem::take(&mut self.device.seen().overlaps);
        assert!(overlaps.is_empty(), "{step}: {overlaps:?}");
    }
}

/// No staging range is written while a submit that reads it is pending, with frames held
/// in flight, on a device that reports `coherent_host_memory` and on one that does not,
/// where null refuses a copy of a range written and not flushed. Over one staging slot: a
/// slot a frame named is free once its point is reached, at that point and not at
/// `submitted`; nor at
/// `release` while that frame is pending; nor at `torn`; an unended frame's slot is held
/// past the next `geometry`, and its released tile's past a later frame's `torn`; and a
/// `torn` with no `geometry` since the last frame ended changes nothing the next frame
/// carries. A released tile slot is reused at once; the frame after a torn one carries
/// what the provider holds then; and every write is flushed.
#[test]
fn no_frame_in_flight_reads_a_write() {
    for coherent in [true, false] {
        run(move |ctx| in_flight(coherent, ctx));
    }
}

/// Region `n`'s tile on `cell` admitted; the bytes it answers.
fn admit(terrain: &mut Terrain, n: u64, cell: [i32; 2]) -> u64 {
    let assets = [handle(n, tile(cell, 32, n as f32))];
    ok(terrain.admit(&RegionArrival { region: RegionId(n), assets: &assets }))
}

/// What region `n`'s tile owes, and the staging slots in use.
fn waits(terrain: &Terrain, n: u64) -> (Option<u64>, u64) {
    let staging = terrain.memory().pools[TerrainPool::Staging.index()].used;
    (terrain.region(RegionId(n)).map(|status| status.pending), staging)
}

fn in_flight(coherent: bool, ctx: &mut JobContext<'_>) {
    let stages = stages();
    let device = Watched::new(coherent);
    let mut terrain = ok(Terrain::new(device.clone(), &desc(&stages)));
    let mut flight = Flight::new(&device);
    let undefined = Some(BufferState::Undefined);
    let wait = |point| assert!(ok(device.wait_timeline(point, PATIENCE)));

    // The first frame, the empty table's.
    let (point, part) = flight.free(&terrain, ctx);
    assert_eq!(part.copied(), Some(&[EMPTY_TABLE][..]));
    wait(point);
    terrain.submitted(point);

    // A slot a frame named is free once its point is reached, not at `submitted`.
    assert_eq!(admit(&mut terrain, 1, [0, 0]), QUEUED);
    assert_eq!(admit(&mut terrain, 2, [1, 0]), QUEUED);
    let (point, hold, part) = flight.held(&terrain, ctx);
    assert_eq!(part.copied(), Some(&[entry(0, 0), samples(0, 0)][..]));
    terrain.submitted(point);
    assert_eq!(waits(&terrain, 2), (Some(QUEUED), 1));
    flight.clean("at `submitted`");
    // At its point, and not only past it: the frame's point reached and no frame since, a
    // `submitted` with no `geometry` since frees the slot, and tile 2 takes it.
    flight.release(hold, point);
    terrain.submitted(point);
    flight.clean("tile 2 staged");

    // Nor at `release` while the frame that named it is pending. Tile 3 takes tile 2's
    // tile slot at once, and waits for the staging slot.
    let (point, hold, part) = flight.held(&terrain, ctx);
    let want = [entry(1, 0), samples(1, 0)];
    assert_eq!(part.copied(), Some(&want[..]), "tile 2 staged at its slot's point");
    assert!(terrain.release(RegionId(2)));
    assert_eq!(admit(&mut terrain, 3, [0, 1]), QUEUED);
    assert_eq!(waits(&terrain, 3), (Some(QUEUED), 1));
    terrain.submitted(point);
    flight.clean("at `release`");
    flight.release(hold, point);
    let (point, part) = flight.free(&terrain, ctx);
    assert_eq!(part.copied(), Some(&[emptied(1)][..]));
    wait(point);
    terrain.submitted(point);
    flight.clean("tile 3 staged");

    // Nor at `torn`. The frame after the torn one imports both buffers from `Undefined`,
    // and carries what the provider holds then: tile 3's entry emptied, its samples not at
    // all.
    let (_, hold, part) = flight.held(&terrain, ctx);
    assert_eq!(part.copied(), Some(&[entry(2, 0), samples(1, 0)][..]), "a slot reused at once");
    terrain.torn();
    assert!(terrain.release(RegionId(3)));
    assert_eq!(admit(&mut terrain, 4, [1, 1]), QUEUED);
    assert_eq!(waits(&terrain, 4), (Some(QUEUED), 1));
    flight.clean("at `torn`");
    let (point, part) = flight.free(&terrain, ctx);
    assert_eq!(part.copied(), Some(&[emptied(2)][..]));
    assert_eq!((part.tiles_from, part.staging_from), (undefined, undefined));
    terrain.submitted(point);
    assert_eq!(waits(&terrain, 4), (Some(QUEUED), 1), "behind the torn frame's submit");
    flight.clean("after `torn`");
    flight.release(hold, point);
    let (point, _) = flight.free(&terrain, ctx);
    wait(point);
    terrain.submitted(point);
    flight.clean("tile 4 staged");

    // An unended frame's slot is held past the next `geometry`.
    let (_, hold, part) = flight.held(&terrain, ctx);
    assert_eq!(part.copied(), Some(&[entry(3, 0), samples(1, 0)][..]));
    assert!(terrain.release(RegionId(4)));
    let (point, part) = flight.free(&terrain, ctx);
    assert_eq!(part.copied(), Some(&[emptied(3)][..]));
    assert_eq!((part.tiles_from, part.staging_from), (undefined, undefined));
    assert_eq!(admit(&mut terrain, 5, [1, 0]), QUEUED);
    assert_eq!(waits(&terrain, 5), (Some(QUEUED), 1));
    terrain.submitted(point);
    flight.clean("at the next `geometry`");
    flight.release(hold, point);
    let (point, _) = flight.free(&terrain, ctx);
    wait(point);
    terrain.submitted(point);
    flight.clean("tile 5 staged");

    // An unended frame's released tile's slot is held past a later frame's `torn`.
    let (_, hold, part) = flight.held(&terrain, ctx);
    assert_eq!(part.copied(), Some(&[entry(1, 0), samples(1, 0)][..]));
    assert!(terrain.release(RegionId(5)));
    flight.recorded(&terrain, ctx);
    terrain.torn();
    assert_eq!(admit(&mut terrain, 6, [0, 1]), QUEUED);
    assert_eq!(waits(&terrain, 6), (Some(QUEUED), 1));
    flight.clean("at a later `torn`");
    let (point, part) = flight.free(&terrain, ctx);
    assert_eq!(part.copied(), Some(&[emptied(1)][..]));
    terrain.submitted(point);
    flight.clean("after a later `torn`");
    flight.release(hold, point);
    let (point, _) = flight.free(&terrain, ctx);
    wait(point);
    terrain.submitted(point);
    flight.clean("tile 6 staged");

    // A `torn` after `submitted` with no `geometry` between changes nothing the next frame
    // carries: its imports are from the states the frame before left.
    let (point, hold, part) = flight.held(&terrain, ctx);
    assert_eq!(part.copied(), Some(&[entry(2, 0), samples(1, 0)][..]));
    terrain.submitted(point);
    terrain.torn();
    flight.release(hold, point);
    assert!(terrain.release(RegionId(6)));
    let (point, part) = flight.free(&terrain, ctx);
    assert_eq!(part.copied(), Some(&[emptied(2)][..]));
    assert_eq!(part.tiles_from, Some(BufferState::ShaderRead));
    wait(point);
    terrain.submitted(point);
    flight.clean("the last frame");

    let stats = terrain.stats();
    let want = TerrainStats { admitted: 6, refused: 0, released: 5, waited: 5, carried: 2 };
    assert_eq!(stats, want);
    each_write_flushed(&device);
}

/// A provider registered after the terrain whose `geometry` declares a compute pass on a
/// buffer of its own, which the graph puts on the compute queue where it has one: between
/// the terrain's copy and the geometry pass in graph order.
struct Between {
    own: BufferHandle,
}

impl RenderFeature for Between {
    fn label(&self) -> &str {
        "between"
    }

    fn declare<'f>(&'f self, _: &mut FrameDecl<'f>, _: &FeatureView) {}

    fn geometry<'f>(
        &'f self,
        frame: &mut FrameDecl<'f>,
        _: &FeatureView,
        _: &mut GeometryDraws<'f>,
    ) {
        let own = frame.import_buffer(&BufferImport {
            label: "between",
            buffer: self.own,
            sharing: Sharing::Exclusive,
            initial: StateOn { state: BufferState::Undefined, queue: QueueRole::Graphics },
            last: StateOn { state: BufferState::ShaderWrite, queue: QueueRole::Graphics },
            ready: None,
        });
        let buffers = [BufferUse { buffer: own, access: BufferAccess::Write }];
        let pass =
            ComputePassDecl { label: "between", sampled: &[], buffers: &buffers, slots: &[] };
        frame.compute_pass(&pass, |_| {});
    }
}

/// In a renderer's frame, under each queue layout, the terrain's copy and the geometry pass
/// are in one submit, so the copy's closing transition orders it before every later use of
/// the tiles buffer on that queue. A provider registered after the terrain whose compute
/// pass falls between them splits the submit where compute has a queue of its own. What the
/// torn frame's rule rests on (`README.md`) is the `Undefined` import, in one submit or
/// several; this holds the frame's shape besides.
#[test]
fn the_copy_and_the_geometry_pass_are_one_submit() {
    let paths = [QueuePath::Shared, QueuePath::Own];
    for compute in paths {
        for present in paths {
            for between in [false, true] {
                run(move |ctx| condition(QueueLayout { compute, present }, between, ctx));
            }
        }
    }
}

fn condition(queues: QueueLayout, between: bool, ctx: &mut JobContext<'_>) {
    let case = format!("{queues:?}, a compute pass between: {between}");
    let device = Watched::with(true, queues);
    let stages = stages();
    let terrain = ok(Terrain::new(device.clone(), &desc(&stages)));
    let after = between.then(|| {
        let own = device.create_buffer(&BufferDesc {
            label: "between",
            size: 64,
            usage: BufferUsage::DEVICE_ADDRESS,
            memory: MemoryClass::Device,
            sharing: Sharing::Exclusive,
        });
        Box::new(Between { own: ok(own) }) as Box<dyn RenderFeature>
    });
    let mut rig = InRenderer::new(&device, terrain, after);
    let assets = [handle(1, tile([0, 0], 32, 1.0))];
    ok(rig.terrain().admit(&RegionArrival { region: RegionId(1), assets: &assets }));
    let split = between && queues.compute == QueuePath::Own;
    // The empty table's frame, then the tile's: each with a copy.
    for frame in 0..2 {
        device.take_submits();
        ok(rig.frame(End::Submitted, ctx));
        let submits = device.take_submits();
        let part = Part::of(&device, &submits);
        assert_eq!(part.copy_submits.len(), 1, "{case}, frame {frame}");
        let pass = Command::RenderPass(GEOMETRY_PASS.to_owned());
        let geometry: Vec<usize> =
            (0..submits.len()).filter(|&at| submits[at].commands.contains(&pass)).collect();
        assert_eq!(geometry.len(), 1, "{case}, frame {frame}");
        let one = part.copy_submits[0] == geometry[0];
        assert_eq!(one, !split, "{case}, frame {frame}: {submits:?}");
    }
}
