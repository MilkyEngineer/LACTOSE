//! The streaming driver over the client's loader list, on `lactose-rhi-null` (`lactose-app`'s
//! README, "Proof for D175", the row on the cooked block; D178): `field-500k` cooked in
//! memory into one pack, mounted in a `lactose-asset` store with [`client_loaders`], and a
//! shown world `Anchored` over its layout with three regions pinned. The block of each
//! region, as the driver offers it to the scene, equals byte for byte `StaticBlock::encode`
//! of the block `lactose-scene-gen`'s builder makes of that region's placements. The scene
//! is a recording object of the test's own that keeps each arrival's handles and admits
//! nothing to a renderer, so no pool is sized for `field-500k`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lactose_app::{
    CookedWorld, Draw, FrameCounts, FrameTime, PresentSide, Region, RegionScene, RenderSide, Shown,
    Start, Submitted, TICK_PERIOD, Workers, WorldConfig, build_shown, start_executor,
};
use lactose_app_client::{ClientPresent, ClientRender, GAME, client_loaders};
use lactose_asset::{PackBuilder, Storage, Store};
use lactose_asset_api::{Asset, AssetCatalog, LoadPriority, Readiness, UntypedHandle};
use lactose_bundle::RegionLayout;
use lactose_core::{ErrorKind, Result};
use lactose_ecs::RegionId;
use lactose_input_host::LatestSample;
use lactose_io::{Io, IoConfig};
use lactose_math::Scalar;
use lactose_platform::present_thread;
use lactose_present_api::{InstanceSink, PresentFrame};
use lactose_renderer::{HeapLayout, Pipeline, SceneDesc, StaticBlock};
use lactose_rhi_api::{Capabilities, Extent, QueuePath, SwapchainDesc};
use lactose_scene_gen::{Field, Placement};
use lactose_sim::{RegionAtlas, RegionControl, TickInput};
use lactose_task::JobContext;

use crate::support::{bounded, lock, null_device, null_shaders};

const EXTENT: Extent = Extent { width: 64, height: 48 };

/// What the recording scene was offered: each region's handles, as the last `admit` of it
/// carried them.
type Offered = Arc<Mutex<BTreeMap<RegionId, Vec<UntypedHandle>>>>;

/// A render side that draws as the client's does and records the scene's arrivals in place
/// of admitting them: `admit` keeps the handles and answers no bytes.
struct Recording {
    inner: ClientRender,
    offered: Offered,
}

impl RegionScene for Recording {
    fn admit(&mut self, region: RegionId, assets: &[UntypedHandle]) -> Result<u64> {
        lock(&self.offered).insert(region, assets.to_vec());
        Ok(0)
    }

    fn release(&mut self, region: RegionId) -> Result<()> {
        lock(&self.offered).remove(&region);
        Ok(())
    }

    fn epoch(&self) -> u64 {
        0
    }
}

impl RenderSide for Recording {
    fn present_queue(&self) -> QueuePath {
        self.inner.present_queue()
    }

    fn open(&mut self, ctx: &mut JobContext<'_>) -> Result<Region> {
        self.inner.open(ctx)
    }

    fn sink(&mut self) -> Box<dyn InstanceSink> {
        self.inner.sink()
    }

    fn present(
        &mut self,
        ctx: &mut JobContext<'_>,
        frame: &PresentFrame<'_>,
        time: FrameTime,
    ) -> Result<()> {
        self.inner.present(ctx, frame, time)
    }

    fn draw(&mut self, ctx: &mut JobContext<'_>, draw: Draw) -> Result<FrameCounts> {
        self.inner.draw(ctx, draw)
    }

    fn submit(&mut self) -> Result<Submitted> {
        self.inner.submit()
    }
}

/// The region cell of `placement` in regions of `side`, by the cook's rule
/// (`tools/cook/README.md`), written here from its statement.
fn cell(side: Scalar, placement: &Placement) -> (i32, i32) {
    let axis = |value: Scalar| (value.to_f64() / side.to_f64()).floor() as i32;
    let translation = placement.transform.translation;
    (axis(translation.x), axis(translation.z))
}

#[test]
fn a_cooked_block_through_the_store_equals_the_builders() {
    let started = Instant::now();
    let field = Field::field_500k();
    let sources = field.sources().unwrap().into_iter().map(|s| (s.path, s.bytes)).collect();
    let cooked = lactose_cook::cook_in_memory(&sources).expect("the scene's sources cook");
    let mut pack = PackBuilder::new();
    for (published, asset) in &cooked {
        pack.add(published.id, asset, Storage::Raw).unwrap();
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("streaming")
        .join(std::process::id().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("field-500k.pack");
    std::fs::write(&path, pack.finish().unwrap()).unwrap();
    drop(cooked);

    let executor = start_executor(Workers { frame_workers: Some(2), ..Workers::default() })
        .expect("an executor");
    let platform = Arc::clone(executor.platform());
    let io = Io::start(&*platform, IoConfig::for_platform(&*platform)).unwrap();
    let store = Store::new(executor.clone(), io.clone(), client_loaders()).unwrap();
    executor.block_on(store.mount(path)).unwrap();
    store.request_newest(RegionLayout::ID, LoadPriority(u8::MAX));
    executor.block_on(store.settled());
    let Readiness::Ready(layout) = store.newest(RegionLayout::ID) else {
        panic!("the pack publishes the layout");
    };
    let layout = layout.downcast::<RegionLayout>().unwrap();

    // The first region of the layout, its last, and one between.
    let entries = layout.entries();
    let compared: Vec<_> =
        [0, entries.len() / 2, entries.len() - 1].map(|at| entries[at]).into_iter().collect();
    let mut world = WorldConfig::shown();
    world.regions = RegionControl::Anchored {
        atlas: RegionAtlas::from_layout(&layout).unwrap(),
        pinned: compared.iter().map(|entry| RegionId(entry.region)).collect(),
    };
    let cooked = CookedWorld { store: Arc::new(store), layout };

    let (device, _control, _said) = null_device(Capabilities::LEAST);
    let swapchain = device.create_swapchain(&SwapchainDesc { extent: EXTENT }).unwrap();
    let shaders = null_shaders();
    let input = Arc::new(LatestSample::new());
    let inner = ClientRender::new(&device, &shaders, Arc::clone(&input), None).unwrap();
    let offered = Offered::default();
    let render = Recording { inner, offered: Arc::clone(&offered) };
    let present = ClientPresent::new(Arc::clone(&device), swapchain, &shaders).unwrap();
    let (lane, thread) =
        present_thread(&*platform, Box::new(present) as Box<dyn PresentSide>).unwrap();
    let mut shown: Shown =
        build_shown(&executor, &GAME, world, Start::Fresh, cooked, Box::new(render), lane)
            .expect("the shown world");

    // Frames until the scene was offered every pinned region: `Free`, so a frame does not
    // wait for the store.
    let start = Instant::now();
    let mut steps = 0;
    while lock(&offered).len() < compared.len() {
        assert!(steps < 20_000, "the scene was offered {:?}", lock(&offered).keys());
        input.publish(lactose_app_client::FIXED_SAMPLE);
        let time = FrameTime { now: start + TICK_PERIOD * steps, fraction: 0.5 };
        let stepped = shown.step(&executor, TickInput::default(), time, Some(EXTENT));
        let (next, output, _) = bounded(&executor, stepped, "a step").expect("the step");
        assert!(output.failures.is_empty(), "{:?}", output.failures);
        assert!(output.refusals.is_empty(), "{:?}", output.refusals);
        shown = next;
        steps += 1;
        std::thread::sleep(Duration::from_millis(1));
    }

    let builder = field.cook().unwrap();
    let mut placements: BTreeMap<(i32, i32), Vec<Placement>> = BTreeMap::new();
    for placement in field.placements().unwrap() {
        placements.entry(cell(field.region, &placement)).or_default().push(placement);
    }
    for entry in &compared {
        let region = RegionId(entry.region);
        let handles = lock(&offered)[&region].clone();
        let mut blocks = handles.into_iter().filter(|handle| handle.kind() == StaticBlock::KIND);
        let block = blocks.next().expect("the region's block is offered");
        assert!(blocks.next().is_none(), "one block a region");
        let block = block.downcast::<StaticBlock>().unwrap();
        let expected = builder.block(&placements[&(entry.x, entry.y)]).unwrap();
        assert!(block.encode() == expected.encode(), "the block of region {}", entry.region);
    }
    println!(
        "regions {:?} compared, {steps} frames, in {:?}",
        compared.iter().map(|entry| entry.region).collect::<Vec<_>>(),
        started.elapsed()
    );

    let stopped = bounded(&executor, shown.stop(), "the stop").expect("stopped");
    drop(bounded(&executor, thread.stop(), "the present thread's stop"));
    drop(stopped);
    io.shutdown();
    executor.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The present side takes the heap's first two slots (`HEAP`): a scene whose `heap.caller`
/// leaves it fewer is refused before any renderer is made.
#[test]
fn a_scene_that_leaves_the_present_side_no_slots_is_refused() {
    let (device, _control, _said) = null_device(Capabilities::LEAST);
    let shaders = null_shaders();
    for caller in [0, 1] {
        let scene = SceneDesc {
            static_instances: 64,
            mesh_records: 16,
            clusters: 64,
            vertices: 1 << 12,
            index_bytes: 1 << 12,
            skin_vertices: 0,
            materials: 16,
            textures: 16,
            texture_bytes: 1 << 20,
            entries: 1 << 12,
            triangles: [1 << 12; Pipeline::COUNT],
            skinned_vertices: 0,
            palette_bones: 0,
            arrival_bytes: 1 << 20,
            texture_lanes: 1,
            heap: HeapLayout { caller, transients: 14 },
            shaders: None,
        };
        let input = Arc::new(LatestSample::new());
        let error = ClientRender::with_scene(&device, &shaders, &scene, input, None)
            .err()
            .expect("refused");
        assert_eq!(error.kind(), ErrorKind::InvalidData, "caller {caller}: {error:?}");
    }
}
