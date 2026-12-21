//! The provider on null (`README.md`, "Proof"): what `Terrain::new` refuses and that it
//! leaves nothing made, the buffers' usages and classes, `admit`'s whole refusals with the
//! pools and the counters, and a stage held to its row. Every write of the staging buffer is
//! followed by a flush of its range, read from a device that wraps null.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lactose_asset_api::{Asset, AssetVersion, UntypedHandle};
use lactose_core::{Error, ErrorKind, Result};
use lactose_ecs::RegionId;
use lactose_renderer::{PoolUse, RegionArrival, StagePair, Target};
use lactose_rhi_api::{
    BufferDesc, BufferHandle, BufferUsage, Capabilities, ComputePipelineDesc,
    ComputePipelineHandle, ConstantSlot, ConstantType, CookedShader, Device, DeviceInfo,
    DeviceRequest, Encoder, Format, GraphicsPipelineDesc, GraphicsPipelineHandle, HeapArray,
    HeapArrayKind, HeapForm, HeapSlot, HeapUse, ImageDesc, ImageHandle, MemoryBlockDesc,
    MemoryBlockHandle, MemoryClass, Message, MessageSink, PipelineStats, Placement, QueueRole,
    SamplerDesc, SamplerIndex, ShaderStage, ShaderTarget, Submit, Swapchain, SwapchainDesc,
    TimelineHandle, TimelinePoint,
};
use lactose_rhi_null::NullDevice;
use lactose_terrain::{
    HeightTile, Terrain, TerrainDesc, TerrainMemory, TerrainPool, TerrainPush, TerrainStats,
    TerrainSurface, TileEntry, TileStatus, tile_asset,
};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Silent;

impl MessageSink for Silent {
    fn message(&self, _: &Message<'_>) {}
}

/// What [`Watched`] saw.
#[derive(Default)]
struct Seen {
    /// The creates of any kind so far.
    creates: u64,
    /// The create, counted from one, that fails.
    fail_at: Option<u64>,
    /// Whether every `write_buffer` fails.
    fail_writes: bool,
    /// The objects made and not destroyed.
    live: i64,
    /// Each buffer made: its label, size, usage and class.
    buffers: Vec<(String, BufferHandle, u64, BufferUsage, MemoryClass)>,
    /// The graphics pipelines made, by label.
    pipelines: Vec<String>,
    /// Each host write and flush, in order: whether it was a flush, the buffer and range.
    host: Vec<(bool, BufferHandle, u64, u64)>,
    /// The bytes of each host write, in order.
    bytes: Vec<Vec<u8>>,
}

/// A null device that counts what is made and destroyed, can fail a create or every write,
/// and records each buffer made and each host write and flush.
struct Watched {
    inner: NullDevice,
    seen: Mutex<Seen>,
}

impl Watched {
    fn new(coherent: bool) -> Arc<Self> {
        let capabilities = Capabilities {
            colour_attachments: 6,
            coherent_host_memory: coherent,
            ..Capabilities::LEAST
        };
        let request = DeviceRequest {
            adapter: None,
            surface: None,
            heap_slots: 0,
            samplers: 0,
            pipeline_cache: Vec::new(),
            messages: Arc::new(Silent),
        };
        let inner = NullDevice::new(request, capabilities).expect("a null device");
        Arc::new(Self { inner, seen: Mutex::default() })
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        lock(&self.seen)
    }

    fn create<T>(&self, create: impl FnOnce() -> Result<T>) -> Result<T> {
        {
            let mut seen = self.seen();
            seen.creates += 1;
            if seen.fail_at == Some(seen.creates) {
                return Err(Error::new(ErrorKind::ResourceExhausted, "the test's failed create"));
            }
        }
        let made = create()?;
        self.seen().live += 1;
        Ok(made)
    }

    fn destroy(&self, result: Result<()>) -> Result<()> {
        if result.is_ok() {
            self.seen().live -= 1;
        }
        result
    }
}

impl Device for Watched {
    fn info(&self) -> &DeviceInfo {
        self.inner.info()
    }

    fn capabilities(&self) -> &Capabilities {
        self.inner.capabilities()
    }

    fn is_lost(&self) -> bool {
        self.inner.is_lost()
    }

    fn create_buffer(&self, desc: &BufferDesc<'_>) -> Result<BufferHandle> {
        let buffer = self.create(|| self.inner.create_buffer(desc))?;
        let made = (desc.label.to_owned(), buffer, desc.size, desc.usage, desc.memory);
        self.seen().buffers.push(made);
        Ok(buffer)
    }

    fn destroy_buffer(&self, buffer: BufferHandle) -> Result<()> {
        self.destroy(self.inner.destroy_buffer(buffer))
    }

    fn buffer_address(&self, buffer: BufferHandle) -> Result<u64> {
        self.inner.buffer_address(buffer)
    }

    fn write_buffer(
        &self,
        buffer: BufferHandle,
        offset: u64,
        len: u64,
        fill: &mut dyn FnMut(&mut [u8]),
    ) -> Result<()> {
        if self.seen().fail_writes {
            return Err(Error::new(ErrorKind::ResourceExhausted, "the test's failed write"));
        }
        let mut written = Vec::new();
        self.inner.write_buffer(buffer, offset, len, &mut |out| {
            fill(out);
            written.extend_from_slice(out);
        })?;
        let mut seen = self.seen();
        seen.host.push((false, buffer, offset, len));
        seen.bytes.push(written);
        Ok(())
    }

    fn read_buffer(
        &self,
        buffer: BufferHandle,
        offset: u64,
        len: u64,
        read: &mut dyn FnMut(&[u8]),
    ) -> Result<()> {
        self.inner.read_buffer(buffer, offset, len, read)
    }

    fn flush_buffer(&self, buffer: BufferHandle, offset: u64, len: u64) -> Result<()> {
        self.inner.flush_buffer(buffer, offset, len)?;
        self.seen().host.push((true, buffer, offset, len));
        Ok(())
    }

    fn invalidate_buffer(&self, buffer: BufferHandle, offset: u64, len: u64) -> Result<()> {
        self.inner.invalidate_buffer(buffer, offset, len)
    }

    fn create_image(&self, desc: &ImageDesc<'_>) -> Result<ImageHandle> {
        self.create(|| self.inner.create_image(desc))
    }

    fn destroy_image(&self, image: ImageHandle) -> Result<()> {
        self.destroy(self.inner.destroy_image(image))
    }

    fn image_memoryless(&self, image: ImageHandle) -> Result<bool> {
        self.inner.image_memoryless(image)
    }

    fn image_placement(&self, desc: &ImageDesc<'_>) -> Result<Placement> {
        self.inner.image_placement(desc)
    }

    fn create_memory_block(&self, desc: &MemoryBlockDesc<'_>) -> Result<MemoryBlockHandle> {
        self.create(|| self.inner.create_memory_block(desc))
    }

    fn destroy_memory_block(&self, block: MemoryBlockHandle) -> Result<()> {
        self.destroy(self.inner.destroy_memory_block(block))
    }

    fn write_heap_slot(&self, slot: HeapSlot, image: ImageHandle) -> Result<()> {
        self.inner.write_heap_slot(slot, image)
    }

    fn clear_heap_slot(&self, slot: HeapSlot) -> Result<()> {
        self.inner.clear_heap_slot(slot)
    }

    fn create_sampler(&self, desc: &SamplerDesc) -> Result<SamplerIndex> {
        self.create(|| self.inner.create_sampler(desc))
    }

    fn destroy_sampler(&self, sampler: SamplerIndex) -> Result<()> {
        self.destroy(self.inner.destroy_sampler(sampler))
    }

    fn create_graphics_pipeline(
        &self,
        desc: &GraphicsPipelineDesc<'_>,
    ) -> Result<GraphicsPipelineHandle> {
        let pipeline = self.create(|| self.inner.create_graphics_pipeline(desc))?;
        self.seen().pipelines.push(desc.label.to_owned());
        Ok(pipeline)
    }

    fn create_compute_pipeline(
        &self,
        desc: &ComputePipelineDesc<'_>,
    ) -> Result<ComputePipelineHandle> {
        self.create(|| self.inner.create_compute_pipeline(desc))
    }

    fn destroy_graphics_pipeline(&self, pipeline: GraphicsPipelineHandle) -> Result<()> {
        self.destroy(self.inner.destroy_graphics_pipeline(pipeline))
    }

    fn destroy_compute_pipeline(&self, pipeline: ComputePipelineHandle) -> Result<()> {
        self.destroy(self.inner.destroy_compute_pipeline(pipeline))
    }

    fn pipeline_cache(&self) -> Result<Vec<u8>> {
        self.inner.pipeline_cache()
    }

    fn pipeline_stats(&self) -> PipelineStats {
        self.inner.pipeline_stats()
    }

    fn create_timeline(&self, initial: u64) -> Result<TimelineHandle> {
        self.create(|| self.inner.create_timeline(initial))
    }

    fn destroy_timeline(&self, timeline: TimelineHandle) -> Result<()> {
        self.destroy(self.inner.destroy_timeline(timeline))
    }

    fn timeline_value(&self, timeline: TimelineHandle) -> Result<u64> {
        self.inner.timeline_value(timeline)
    }

    fn signal_timeline(&self, point: TimelinePoint) -> Result<()> {
        self.inner.signal_timeline(point)
    }

    fn wait_timeline(&self, point: TimelinePoint, timeout: Duration) -> Result<bool> {
        self.inner.wait_timeline(point, timeout)
    }

    fn create_encoder(&self, queue: QueueRole, label: &str) -> Result<Box<dyn Encoder>> {
        self.inner.create_encoder(queue, label)
    }

    fn submit(&self, queue: QueueRole, submit: Submit<'_>) -> Result<()> {
        self.inner.submit(queue, submit)
    }

    fn create_swapchain(&self, desc: &SwapchainDesc) -> Result<Box<dyn Swapchain>> {
        self.inner.create_swapchain(desc)
    }
}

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
        lit: Format::Rgba16Float,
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
        assert_eq!(seen.pipelines, ["terrain"]);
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
