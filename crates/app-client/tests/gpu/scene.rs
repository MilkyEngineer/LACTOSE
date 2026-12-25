//! `scene-500k` (the milestone 3 plan's section 4; its criteria 2 and 3): the GPU's time for a
//! frame of `field-500k`, cooked in memory, packed, mounted in a `lactose-asset` store and
//! admitted to the renderer region by region from the store's handles. `cargo xtask measure
//! scene-500k` runs it on each backend with no validator, writing one file a backend; `cargo
//! xtask gpu` runs it short under the validators, whose figures it discards.
//!
//! The frame is the band's (`lactose-renderer`'s `device::cull`), drawn by the same rig: the
//! scatter of the 50,000 moving rows, each moved since the frame before, the cull, the
//! compaction, the G-buffer and the lighting, at 2560 by 1440 offscreen. One thing differs:
//! the band admits one block of the whole field and this the block of each region, so the
//! static instances lie in the slots region by region. The slots' count, the tables, the
//! passes and the dispatches are the same.
//!
//! Everything that is no timed frame comes first: the arrival, then at each station the cull's
//! verdict against the host's reference and the counts, with no light and lit by [`LIGHTS`].
//! The GPU then idles for [`IDLE`], and each station is read with no light and then lit: ten
//! seconds of frames and, with no pause, sixty more, each prepared and recorded while the one
//! before it is on the GPU and submitted when that one has completed (decision 5.17):
//!
//! - on Metal in the band's loop, [`filled`](crate::shared::filled::filled), each frame's time
//!   from its first command buffer's start to its last's end;
//! - under Vulkan by two of `lactose-rhi-vulkan`'s timestamps ([`Layout`]), the ten seconds
//!   back to back. The bracket reads the frame with what lies between its three submits: the
//!   queue's handoffs, and the host's latch and submit of the frame, made after the first
//!   timestamp's submit. `floor`, a frame that clears the target and draws nothing, is read in
//!   the same layout. Its submit is shorter, so it is no measure of what the bracket adds to a
//!   loaded frame.
//!
//! After each loop, its every frame completed, the cull's report of the last one is held to the
//! counts of the station's checked frame ([`drew`]), and after the last loop the renderer's own
//! counts give the cull's high-water marks ([`marks`]).
//!
//! The pipelines are read apart, [`the_fields_pipelines`], in a process of their own for a cold
//! cache and another for a warm one.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_app_client::client_loaders;
use lactose_asset::{PackBuilder, RegionBaseline, Storage, Store};
use lactose_asset_api::{AssetCatalog, LoadPriority, PinnedTable, Readiness, UntypedHandle};
use lactose_bundle::RegionLayout;
use lactose_ecs::RegionId;
use lactose_io::{Io, IoConfig};
use lactose_present_api::InstanceRow;
use lactose_render_graph::{
    ColourUse, FrameDecl, FrameEdge, ImageImport, RecordedFrame, RenderPassDecl, TransientMemory,
};
use lactose_renderer::{
    CullCounts, InstancePlace, LightBin, MemoryReport, Pool, RegionArrival, Target,
};
#[cfg(target_os = "macos")]
use lactose_rhi_api::ComputePipelineHandle;
use lactose_rhi_api::{
    CacheStart, Device, DeviceRequest, Encoder, HEAP_SLOTS_DEFAULT, ImageState, Load, MessageSink,
    QueueRole, SAMPLERS_DEFAULT, Sharing, Submit, TimelinePoint,
};
#[cfg(target_os = "macos")]
use lactose_rhi_metal::MetalDevice;
use lactose_rhi_vulkan::{StageTimes, VulkanDevice};
use lactose_scene_gen::Field;
use lactose_task::{Executor, JobContext};

use crate::shared::band::{Pace, Serial, idle_intervals};
use crate::shared::field::{
    Compared, Content, Ends, Out, Pose, Read, Rig, compare, lights_about, moving_sets, on, print,
    the_field, words,
};
#[cfg(target_os = "macos")]
use crate::shared::filled::{FILL_MOST, Fillers, filled, filler_pipeline};
use crate::shared::{PATIENCE, TARGET, executor, in_job, on_metal};
use crate::timing::{Messages, figure, identity, short};

use super::written;

/// The variable naming the layout a Vulkan driver's frames are read in, [`Layout::name`]'s: the
/// one `cargo xtask measure` found the driver to hold.
const LAYOUT_VAR: &str = "LACTOSE_MEASURE_LAYOUT";
/// The variable naming the file of the pipeline cache [`the_fields_pipelines`] starts from
/// where it exists, and writes where it does not.
const CACHE_VAR: &str = "LACTOSE_MEASURE_PIPELINE_CACHE";

/// How long the GPU idles between what is not timed and the first timed frame, so that every
/// reading starts from a machine as cool.
const IDLE: Duration = Duration::from_secs(120);
/// The frame workers of the test's executor, the band's.
const WORKERS: u32 = 2;
/// The lights of a lit frame.
const LIGHTS: u32 = 256;
/// The regions of `field-500k`.
const REGIONS: usize = 144;
/// The pipelines a renderer with the lighting and no skinning makes.
const PIPELINES: u64 = 58;
/// The stations, in the order they are read.
const STATIONS: [&str; 3] = ["near", "far", "away"];
/// What lights a frame, in the order it is read: its name among the figures, and the lights.
const SETTINGS: [(&str, u32); 2] = [("unlit", 0), ("lit", LIGHTS)];

/// `field-500k`'s frame through the store, timed. Asserts on counts alone: every region
/// admitted and nothing left pending, each station's triangles and instances the host's own,
/// the cull's verdict, a light in some bin of every lit frame and in none of the others, the
/// bins the renderer reports past what one holds the bin table's own, the same draw and the
/// same report at the end of each timed loop, no overflow, no frame without a time, no
/// pipeline made after the load, and no message.
#[test]
#[ignore = "needs a device: cargo xtask measure scene-500k"]
fn the_fields_frame_at_each_station() {
    let messages = Arc::new(Messages::default());
    let gpu = Gpu::open(Vec::new(), &messages);
    let device = gpu.device();
    identity(&*device);
    figure("frame_workers", WORKERS);
    let executor = executor(WORKERS);
    let content = Arc::new(Content::new(the_field(&*device)));
    let regions = stored(&executor, &content.field);
    let sets = Arc::new(moving_sets(&content));
    let poses = STATIONS.map(|name| {
        let station = content.field.stations.iter().find(|station| station.name == name);
        Pose::of(station.expect("a station"))
    });

    let (held, rows, made) = (Arc::clone(&content), Arc::clone(&sets), Arc::clone(&device));
    let (mut rig, frames, admitted) =
        in_job(&executor, move |ctx| arrived(ctx, &made, &held, &rows[0], &regions, poses[0]));
    figure("scene.regions", admitted);
    figure("scene.instances", content.field.instances);
    figure("scene.moving", content.field.moving);
    figure("scene.arrival_frames", frames);
    figure("scene.carried_bytes", rig.renderer.scene_stats().carried);
    let mut drawn = Vec::new();
    for (name, pose) in STATIONS.into_iter().zip(poses) {
        let (counts, past);
        (rig, counts, past) = checked(&executor, rig, &content, &sets[0], name, pose);
        drawn.push((counts, past));
    }

    let mut loops = Loops::start(&gpu);
    let pipelines = device.pipeline_stats().pipelines;
    let mut untimed = 0;
    if !short() {
        std::thread::sleep(IDLE);
    }
    let began = Instant::now();
    for (setting, lights) in SETTINGS {
        for ((name, pose), &(counts, past)) in STATIONS.into_iter().zip(poses).zip(&drawn) {
            rig.lights = Some(lights_about(pose.pivot, lights));
            let (sets, mut held) = (Arc::clone(&sets), loops);
            let serial;
            (rig, loops, serial) = in_job(&executor, move |ctx| {
                let frame = |rig: &mut Rig, ctx: &mut JobContext<'_>, ends: Ends<'_>| {
                    rig.pass(&sets[(rig.tick % 2) as usize], &[]);
                    rig.record_between(ctx, false, ends).frame
                };
                let sent = |rig: &mut Rig, recorded| rig.send(recorded, pose).0;
                let serial = held.read(&mut rig, ctx, &frame, &sent);
                (rig, held, serial)
            });
            untimed += report(&format!("{name}.{setting}"), &serial);
            let past = if lights == 0 { 0 } else { past };
            drew(&mut rig, &format!("{name}.{setting}"), &counts, past);
            let lit = rig.renderer.memory().pool(Pool::Lights).used;
            assert_eq!(lit, u64::from(lights), "{name}.{setting}: the last frame's lights");
        }
    }
    figure("load.seconds", format!("{:.1}", began.elapsed().as_secs_f64()));
    let floor;
    (rig, floor) = loops.end(&executor, rig);
    untimed += floor;

    assert_eq!(rig.renderer.scene_stats().overflow_frames, 0, "within the capacities");
    marks(&rig.renderer.memory());
    rig.renderer.prepare().expect("the frame prepares");
    rig.renderer.torn();
    assert_eq!(device.pipeline_stats().pipelines, pipelines, "no pipeline after the load");
    rig.finish();
    executor.shutdown();
    drop(device);
    gpu.close();
    messages.assert_none();
    // A full run's figures say how many, and `cargo xtask measure` writes no file of them.
    assert!(!short() || untimed == 0, "{untimed} frames read no time");
}

/// The pipelines of the field's renderer, made once: with [`CACHE_VAR`] naming no file, or one
/// that does not exist, on a device whose cache starts empty, and then written there; with one
/// that exists, on a device whose cache starts from it. A lookup in Metal's archive fails where
/// the archive lacks a stage, so a hit there is a pipeline the archive alone made; under Vulkan
/// a hit is the driver's word. *Cold* is cold in the cache the engine keeps: Metal's own
/// per-user shader cache lies below it, unseen (`gpu-cost`).
#[test]
#[ignore = "needs a device: cargo xtask measure scene-500k"]
fn the_fields_pipelines() {
    let path = super::directory(CACHE_VAR);
    let kept = path.as_ref().filter(|path| path.exists());
    let kept = kept.map(|path| std::fs::read(path).expect("the pipeline cache's file"));
    let (name, start) = match &kept {
        Some(_) => ("warm", CacheStart::Loaded),
        None => ("cold", CacheStart::Empty),
    };
    let messages = Arc::new(Messages::default());
    let gpu = Gpu::open(kept.unwrap_or_default(), &messages);
    let device = gpu.device();
    identity(&*device);
    let content = Content::new(Field::field_5k());
    let field = &content.field;
    let needed = content.needed(&[field.view(&field.stations[0])]);
    let lights = Some(lights_about(Pose::of(&field.stations[0]).pivot, LIGHTS));
    let rig = Rig::made(&device, &content, field.instances, field.moving, needed, lights);
    let stats = device.pipeline_stats();
    assert_eq!((stats.cache, stats.pipelines), (start, PIPELINES), "{name}");
    figure(&format!("pipelines.{name}.count"), stats.pipelines);
    figure(&format!("pipelines.{name}.creation_ms"), ms(stats.creation));
    figure(&format!("pipelines.{name}.stage_hits"), stats.stage_hits);
    figure(&format!("pipelines.{name}.stage_misses"), stats.stage_misses);
    if on_metal() && start == CacheStart::Loaded {
        assert_eq!(stats.stage_misses, 0, "the archive holds every stage it was written with");
    }
    if let Some(times) = gpu.stage_times() {
        for (stage, time) in
            [("vertex", times.vertex), ("fragment", times.fragment), ("compute", times.compute)]
        {
            let time = time.map_or_else(|| "unreported".to_owned(), ms);
            figure(&format!("pipelines.{name}.feedback_{stage}_ms"), time);
        }
    }
    rig.finish();
    if let Some(path) = path.filter(|_| start == CacheStart::Empty) {
        let cache = device.pipeline_cache().expect("the pipeline cache's bytes");
        figure("pipelines.cache_bytes", cache.len());
        std::fs::write(path, cache).expect("the pipeline cache's file");
    }
    drop(device);
    gpu.close();
    messages.assert_none();
}

/// A time in milliseconds, to a microsecond.
fn ms(time: Duration) -> String {
    format!("{:.3}", time.as_secs_f64() * 1e3)
}

// ---- The device ----

/// The device of the run's backend, held as its own type too: the GPU's time is outside the
/// facade on both.
enum Gpu {
    #[cfg(target_os = "macos")]
    Metal(Arc<MetalDevice>),
    Vulkan(Arc<VulkanDevice>),
}

impl Gpu {
    /// A device of the backend [`on_metal`] names, its pipeline cache started from `cache`.
    fn open(cache: Vec<u8>, messages: &Arc<Messages>) -> Self {
        let request = DeviceRequest {
            adapter: std::env::var("LACTOSE_GPU_ADAPTER").ok(),
            surface: None,
            heap_slots: HEAP_SLOTS_DEFAULT,
            samplers: SAMPLERS_DEFAULT,
            pipeline_cache: cache,
            messages: Arc::clone(messages) as Arc<dyn MessageSink>,
        };
        if on_metal() {
            #[cfg(target_os = "macos")]
            return Self::Metal(Arc::new(MetalDevice::new(request).expect("a Metal device")));
            #[cfg(not(target_os = "macos"))]
            panic!("native Metal is asked for off macOS");
        }
        Self::Vulkan(Arc::new(VulkanDevice::new(request).expect("a Vulkan device")))
    }

    fn device(&self) -> Arc<dyn Device> {
        match self {
            #[cfg(target_os = "macos")]
            Self::Metal(metal) => Arc::clone(metal) as _,
            Self::Vulkan(vulkan) => Arc::clone(vulkan) as _,
        }
    }

    /// The time of each stage by the driver's creation feedback, which Metal has none of.
    fn stage_times(&self) -> Option<StageTimes> {
        match self {
            #[cfg(target_os = "macos")]
            Self::Metal(_) => None,
            Self::Vulkan(vulkan) => Some(vulkan.stage_times()),
        }
    }

    /// Drops the device, which nothing else holds.
    fn close(self) {
        let held = match &self {
            #[cfg(target_os = "macos")]
            Self::Metal(metal) => Arc::strong_count(metal),
            Self::Vulkan(vulkan) => Arc::strong_count(vulkan),
        };
        assert_eq!(held, 1, "the test holds the device's last reference");
    }
}

// ---- The scene ----

/// `field` cooked in memory into one pack, mounted in a store with the client's loaders, and
/// every region of its layout pinned: each region's handles, as the streaming driver gives a
/// region's to the renderer. The store and its pack are gone by the return; the handles keep
/// the content.
fn stored(executor: &Executor, field: &Field) -> Vec<(RegionId, Vec<UntypedHandle>)> {
    let sources = field.sources().expect("the field's sources");
    let sources = sources.into_iter().map(|source| (source.path, source.bytes)).collect();
    let cooked = lactose_cook::cook_in_memory(&sources).expect("the field cooks");
    let mut pack = PackBuilder::new();
    for (published, asset) in &cooked {
        pack.add(published.id, asset, Storage::Raw).expect("an asset packs");
    }
    let pack = pack.finish().expect("the pack");
    drop(cooked);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("scene-500k")
        .join(std::process::id().to_string());
    std::fs::create_dir_all(&dir).expect("the pack's directory");
    let path = dir.join("field.pack");
    std::fs::write(&path, &pack).expect("the pack's file");
    figure("scene.pack_bytes", pack.len());
    drop(pack);

    let platform = executor.platform();
    let io = Io::start(&**platform, IoConfig::for_platform(&**platform)).expect("the IO pool");
    let store = Store::new(executor.clone(), io.clone(), client_loaders()).expect("a store");
    executor.block_on(store.mount(path)).expect("the pack mounts");
    let priority = LoadPriority(u8::MAX);
    let newest = |id| match store.newest(id) {
        Readiness::Ready(handle) => handle,
        other => panic!("{id:?} is published: {other:?}"),
    };
    store.request_newest(RegionLayout::ID, priority);
    executor.block_on(store.settled());
    let layout = newest(RegionLayout::ID).downcast::<RegionLayout>().expect("the layout");
    for entry in layout.entries() {
        store.request_newest(RegionBaseline::id(entry.baseline), priority);
    }
    executor.block_on(store.settled());
    let baselines: Vec<_> = layout
        .entries()
        .iter()
        .map(|entry| {
            let baseline = newest(RegionBaseline::id(entry.baseline));
            let baseline = baseline.downcast::<RegionBaseline>().expect("a baseline");
            (RegionId(entry.region), Arc::clone(baseline.baseline()))
        })
        .collect();
    for id in baselines.iter().flat_map(|(_, baseline)| baseline.assets().iter()) {
        store.request_newest(id, priority);
    }
    executor.block_on(store.settled());
    let regions = baselines
        .iter()
        .map(|(region, baseline)| {
            let Readiness::Ready(table) = store.resolve(baseline.assets()) else {
                panic!("region {}'s assets resolve", region.0);
            };
            let Readiness::Ready(pinned) = PinnedTable::pin(&store, &table) else {
                panic!("region {}'s assets are published", region.0);
            };
            (*region, pinned.handles().to_vec())
        })
        .collect();
    drop(store);
    io.shutdown();
    std::fs::remove_dir_all(&dir).expect("the pack's directory");
    regions
}

/// A lit rig of `content`'s capacities at every station, with every one of `regions` admitted
/// and `rows` written, once nothing is pending; the frames the arrival took and the regions
/// admitted.
fn arrived(
    ctx: &mut JobContext<'_>,
    device: &Arc<dyn Device>,
    content: &Content,
    rows: &[InstanceRow],
    regions: &[(RegionId, Vec<UntypedHandle>)],
    pose: Pose,
) -> (Rig, u32, u64) {
    let field = &content.field;
    let views: Vec<_> = field.stations.iter().map(|station| field.view(station)).collect();
    let needed = content.needed(&views);
    let statics = field.instances - field.moving;
    let lights = Some(lights_about(pose.pivot, LIGHTS));
    let mut rig = Rig::made(device, content, statics, rows.len() as u32, needed, lights);
    rig.lights = Some(Vec::new());
    rig.pass(rows, &[]);
    for (region, assets) in regions {
        rig.renderer
            .admit(&RegionArrival { region: *region, assets })
            .unwrap_or_else(|e| panic!("region {} is admitted: {e}", region.0));
    }
    if field.instances == Field::field_500k().instances {
        assert_eq!(regions.len(), REGIONS, "the regions of field-500k");
    }
    let frames = rig.settle(ctx, pose);
    let stats = rig.renderer.scene_stats();
    assert_eq!((stats.admitted, stats.refused), (regions.len() as u64, 0), "every region");
    assert_eq!((stats.pending, stats.unresolved), (0, 0), "nothing is pending");
    (rig, frames, stats.admitted)
}

/// Station `name` drawn with no light and then lit, untimed: the first frame held to the host's
/// reference and to the field's own count of what the station draws, and the second's largest
/// bin read; and each frame's report held to its bin table. Prints both, and at the first
/// station the plan's memory; returns what the cull counted, the same in the two frames, and the
/// lit frame's bins past what one holds.
fn checked(
    executor: &Executor,
    mut rig: Rig,
    content: &Content,
    rows: &[InstanceRow],
    name: &str,
    pose: Pose,
) -> (Rig, CullCounts, u32) {
    let written = rows.to_vec();
    rig.lights = Some(Vec::new());
    let (back, unlit) = in_job(executor, move |ctx| {
        rig.canary(ctx);
        rig.pass(&written, &[]);
        let read = rig.frame(ctx, pose, true).expect("a read");
        (rig, read)
    });
    rig = back;
    let field = &content.field;
    let live = |place: &[u8; 64]| InstancePlace::from_bytes(place).flags & InstancePlace::LIVE != 0;
    let live = unlit.of(Out::Places).as_chunks::<64>().0.iter().filter(|place| live(place)).count();
    assert_eq!(live, field.instances as usize, "{name}: every instance of the field is placed");
    let compared = compare(&rig, &unlit, false);
    print(name, &unlit, &compared);
    let station = field.stations.iter().find(|station| station.name == name).expect("a station");
    let host = content.cooked.count(&content.placements, &field.view(station)).expect("a count");
    let Compared { slots, triangles, either, differ, reference, .. } = compared;
    assert_eq!(reference.iter().sum::<u64>(), host.triangles, "{name}: the host's two counts");
    if differ == 0 {
        // An instance within the margin of a boundary may fall on its other side.
        assert_eq!((triangles, slots), (host.triangles, host.survivors), "{name}: drawn");
    }
    figure(&format!("{name}.triangles"), triangles);
    figure(&format!("{name}.instances"), slots);
    figure(&format!("{name}.within_a_margin"), either);
    figure(&format!("{name}.drawn_otherwise"), differ);
    figure(&format!("{name}.verdict"), "held");
    if name == STATIONS[0] {
        memory(&unlit);
    }
    assert_eq!(bins(&unlit), (0, 0), "{name}: no light is in a bin of an unlit frame");
    drew(&mut rig, &format!("{name}, checked unlit"), &unlit.counts, 0);

    rig.lights = Some(lights_about(pose.pivot, LIGHTS));
    let (mut rig, lit) = in_job(executor, move |ctx| {
        let read = rig.frame(ctx, pose, true).expect("a read");
        (rig, read)
    });
    assert_eq!(lit.counts, unlit.counts, "{name}: the lights change nothing drawn");
    let (largest, past) = bins(&lit);
    assert!(largest > 0, "{name}: a light is in some bin of a lit frame");
    figure(&format!("{name}.largest_bin"), largest);
    figure(&format!("{name}.bins_past_{}", LightBin::LIGHTS), past);
    drew(&mut rig, &format!("{name}, checked lit"), &lit.counts, past);
    (rig, lit.counts, past)
}

/// Holds the last frame of `name`, a loop's or a checked one's, to `counts` and to `past`, the
/// bins past what one holds: a loop whose frames drew something else than its station's checked
/// frame timed something else. The frames have completed and their times are taken: the open that
/// reads the report is in no interval, and it is the one the next frame would make.
///
/// The timed frames alternate two sets of the moving rows a centimetre apart, the checked frame
/// drew the first, and which the last one drew follows from how many the warm-up fitted in: on a
/// device that draws an instance within a margin in one set alone, this fails in some runs and
/// passes in others.
fn drew(rig: &mut Rig, name: &str, counts: &CullCounts, past: u32) {
    rig.open();
    let last = rig.reported.expect("a report");
    assert_eq!(last.frame, rig.culled, "{name}: the report is the last frame's");
    assert_eq!(last.counts, *counts, "{name}: drawn otherwise than the checked frame");
    assert_eq!(last.bins_overflowed, past, "{name}: the bins reported past what one holds");
}

/// The most lights a bin of `read`'s table counts, and the bins that count more than one holds.
fn bins(read: &Read) -> (u32, u32) {
    let table = words(read.bins.as_ref().expect("the bin table"));
    let bins = table.as_chunks::<{ LightBin::BYTES as usize / 4 }>().0;
    let counts = bins.iter().map(|bin| bin[0]);
    let past = counts.clone().filter(|&count| count > LightBin::LIGHTS).count();
    (counts.max().expect("a bin"), past as u32)
}

/// The formats and the bytes of a pixel's attachments, and where the plan of `read`'s frame put
/// each transient.
fn memory(read: &Read) {
    figure("lit_target.format", format!("{:?}", Target::Lit.format(TARGET)));
    figure("lit_target.bytes_a_pixel", TARGET.texel_bytes());
    figure("g_buffer.bytes_a_pixel", Target::G_BUFFER_BYTES);
    figure("depth.bytes_a_pixel", Target::DEPTH_BYTES);
    let targets = Target::G_BUFFER.map(|target| format!("{target:?}").to_lowercase());
    for (name, memory) in targets.into_iter().chain(["depth".to_owned()]).zip(read.memory) {
        let memory = match memory {
            Some(TransientMemory::Memoryless) => "memoryless".to_owned(),
            Some(TransientMemory::Own) => "its own".to_owned(),
            Some(TransientMemory::Placed { block, offset, size }) => {
                format!("block {block}: {size} bytes from {offset}")
            }
            None => panic!("{name} is a transient of a kept pass"),
        };
        figure(&format!("memory.{name}"), memory);
    }
    figure("memory.block_bytes", format!("{:?}", read.blocks));
}

/// The most any frame of the run drew of each of the cull's fixed capacities, from `report`,
/// which the renderer keeps from the counts every frame leaves, timed or not: the entry table
/// in entries, and each pipeline's range of the compacted buffer in triangles, by the
/// pipeline's index. A pipeline no mesh of the field has a part in has no range.
fn marks(report: &MemoryReport) {
    let ranges = report.compacted.into_iter().enumerate().filter(|(_, range)| range.capacity > 0);
    let ranges = ranges.map(|(index, range)| (format!("pipeline_{index}"), range));
    let entries = ("entries".to_owned(), report.pool(Pool::Entries));
    for (name, pool) in std::iter::once(entries).chain(ranges) {
        assert!(pool.peak > 0, "{name}: some frame drew of it");
        figure(&format!("marks.{name}.capacity"), pool.capacity);
        figure(&format!("marks.{name}.peak"), pool.peak);
        figure(&format!("marks.{name}.refused"), pool.refused);
    }
}

// ---- The loops ----

/// A frame opened, written, prepared and recorded, with a caller's ends.
type Frame<'a> = &'a dyn Fn(&mut Rig, &mut JobContext<'_>, Ends<'_>) -> RecordedFrame;
/// A recorded frame submitted, and the point it signals.
type Sent<'a> = &'a dyn Fn(&mut Rig, RecordedFrame) -> TimelinePoint;

/// How long a loop warms up and the frames it then reads.
fn pace() -> Pace {
    let (warm, frames) = if short() { (300, 3) } else { (10_000, 60) };
    Pace { warm: Duration::from_millis(warm), frames, gap: Duration::ZERO }
}

/// The backend's loop, for every reading of the run.
enum Loops {
    /// The filler's pipeline beside it.
    #[cfg(target_os = "macos")]
    Filled(Fillers, ComputePipelineHandle),
    Stamped(Arc<VulkanDevice>, Layout),
}

impl Loops {
    /// The loop of `gpu`'s backend. On Metal the filler is sized here, once for the run, while
    /// the GPU still holds the clock of the frames before it, as the band's is.
    fn start(gpu: &Gpu) -> Self {
        match gpu {
            #[cfg(target_os = "macos")]
            Gpu::Metal(metal) => {
                let pipeline = filler_pipeline(&**metal);
                let fillers = Fillers::start(metal, pipeline);
                figure("layout", "Metal's interval");
                figure("fillers.rounds", fillers.rounds);
                figure("fillers.sized_ms", format!("{:.3}", fillers.sized));
                Self::Filled(fillers, pipeline)
            }
            Gpu::Vulkan(vulkan) => {
                let layout = Layout::of_run();
                figure("layout", layout.name());
                Self::Stamped(Arc::clone(vulkan), layout)
            }
        }
    }

    /// One reading, by [`pace`].
    fn read(
        &mut self,
        rig: &mut Rig,
        ctx: &mut JobContext<'_>,
        frame: Frame<'_>,
        sent: Sent<'_>,
    ) -> Serial {
        let pace = pace();
        match self {
            #[cfg(target_os = "macos")]
            Self::Filled(fillers, _) => {
                let moved =
                    |rig: &mut Rig, ctx: &mut JobContext<'_>| frame(rig, ctx, Ends::default());
                let sent = |rig: &mut Rig, recorded| {
                    (sent(rig, recorded), rig.graph.last_frame_points().to_vec())
                };
                filled(rig, ctx, fillers, pace, &moved, &sent)
            }
            Self::Stamped(vulkan, layout) => stamped(rig, ctx, vulkan, *layout, pace, frame, sent),
        }
    }

    /// Reads the floor of the Vulkan layouts, a frame that clears the target and draws nothing,
    /// straight after the last reading and with no warm-up, so that the GPU holds the frames'
    /// clock; then ends the loop. The rig, and the frames of the floor's that read no time.
    fn end(self, executor: &Executor, mut rig: Rig) -> (Rig, usize) {
        match self {
            #[cfg(target_os = "macos")]
            Self::Filled(fillers, pipeline) => {
                fillers.end();
                rig.device().destroy_compute_pipeline(pipeline).expect("a destroy");
                (rig, 0)
            }
            Self::Stamped(vulkan, layout) => {
                let serial;
                (rig, serial) = in_job(executor, move |ctx| {
                    let pace = Pace { warm: Duration::ZERO, ..pace() };
                    let sent = |rig: &mut Rig, recorded| {
                        rig.graph.submit(recorded).expect("the clear submits")
                    };
                    let serial = stamped(&mut rig, ctx, &vulkan, layout, pace, &clear, &sent);
                    (rig, serial)
                });
                (rig, report("floor", &serial))
            }
        }
    }
}

/// A frame of one render pass that clears the rig's target and draws nothing.
fn clear(rig: &mut Rig, ctx: &mut JobContext<'_>, ends: Ends<'_>) -> RecordedFrame {
    let mut decl = FrameDecl::new(1);
    let image = decl.import_image(&ImageImport {
        label: "target",
        image: rig.target,
        mips: 1,
        layers: 1,
        sharing: Sharing::Exclusive,
        initial: on(ImageState::Undefined),
        last: on(ImageState::ColourAttachment),
        handoff: None,
        ready: ends.ready,
    });
    let load = Load::Clear([0.0; 4]);
    let pass = RenderPassDecl {
        label: "clear",
        colour: &[ColourUse { image, mip: 0, layer: 0, load, local_read: false }],
        depth: None,
        sampled: &[],
        buffers: &[],
        slots: &[],
    };
    decl.render_pass(&pass, |_| {});
    let compiled = rig.graph.compile(decl).expect("the clear compiles");
    let recorded = match ends.lend {
        Some(lend) => rig.graph.record_lending(compiled, ctx, lend),
        None => rig.graph.record(compiled, ctx),
    };
    recorded.expect("the clear records")
}

/// Where a Vulkan driver's two timestamps of a frame are written (decision 5.17).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    /// At the two ends of the frame's own commands, in its own submit.
    InSubmit,
    /// In encoders submitted alone on either side of the frame's submit, each submit waiting on
    /// the one before.
    Bracket,
}

impl Layout {
    /// The layout [`LAYOUT_VAR`] names, the bracket where it is not set.
    fn of_run() -> Self {
        let Some(name) = std::env::var_os(LAYOUT_VAR) else { return Self::Bracket };
        let named =
            [Self::InSubmit, Self::Bracket].into_iter().find(|layout| name == layout.name());
        named.unwrap_or_else(|| panic!("{LAYOUT_VAR} is {name:?}, not a layout"))
    }

    const fn name(self) -> &'static str {
        match self {
            Self::InSubmit => "in-submit",
            Self::Bracket => "bracket",
        }
    }
}

/// The loop under Vulkan: `pace.warm` of frames back to back, then `pace.frames` and one more,
/// whose submit closes the last one's interval, each prepared and recorded by `frame` while the
/// one before it is on the GPU and submitted by `sent` when the last submit of that one's has
/// completed. Each frame's pair of timestamps is its own of one pool, read once every frame has
/// ended.
fn stamped(
    rig: &mut Rig,
    ctx: &mut JobContext<'_>,
    vulkan: &VulkanDevice,
    layout: Layout,
    pace: Pace,
    frame: Frame<'_>,
    sent: Sent<'_>,
) -> Serial {
    let submit = |encoder: &mut Box<dyn Encoder>, waits: &[TimelinePoint], signal| {
        let encoders = std::slice::from_mut(encoder);
        let submit = Submit { encoders, waits, signals: &[signal] };
        vulkan.submit(QueueRole::Graphics, submit).expect("a timestamp's submit");
    };
    let wait = |point| assert!(vulkan.wait_timeline(point, PATIENCE).expect("a wait"), "a frame");
    let count = pace.frames + 1;
    let stamps = vulkan.create_timestamps(QueueRole::Graphics, 2 * count as u32);
    let stamps = stamps.expect("the timestamps");
    let timeline = vulkan.create_timeline(0).expect("a timeline");
    // The bracket's encoders, a frame's two, held until every submit has completed.
    let mut around: Vec<[Box<dyn Encoder>; 2]> = Vec::new();
    if layout == Layout::Bracket {
        around.extend((0..count as u32).map(|at| {
            [0, 1].map(|end| {
                let encoder = vulkan.create_encoder(QueueRole::Graphics, "timestamp");
                let mut encoder = encoder.expect("an encoder");
                stamps.write(&mut *encoder, 2 * at + end).expect("a timestamp");
                encoder
            })
        }));
    }
    let first = |at: usize| TimelinePoint { timeline, value: 2 * at as u64 + 1 };
    let last = |at: usize| TimelinePoint { timeline, value: 2 * at as u64 + 2 };
    let record = |rig: &mut Rig, ctx: &mut JobContext<'_>, at: usize| match layout {
        Layout::Bracket => frame(rig, ctx, Ends { ready: Some(first(at)), lend: None }),
        Layout::InSubmit => {
            let mut write = |edge, encoder: &mut dyn Encoder| {
                stamps.write(encoder, 2 * at as u32 + u32::from(edge == FrameEdge::Last))
            };
            frame(rig, ctx, Ends { ready: None, lend: Some(&mut write) })
        }
    };

    let started = Instant::now();
    let (mut warmed, mut before) = (0, None);
    while started.elapsed() < pace.warm {
        let recorded = frame(rig, ctx, Ends::default());
        before = Some(sent(rig, recorded));
        warmed += 1;
    }
    let mut recorded = record(rig, ctx, 0);
    let (mut submits, mut prepared) = (Vec::new(), Vec::new());
    for at in 0..count {
        if let Some(before) = before {
            wait(before);
        }
        if let Some([encoder, _]) = around.get_mut(at) {
            submit(encoder, &[], first(at));
        }
        let point = sent(rig, recorded);
        submits.push(Instant::now());
        before = Some(point);
        if let Some([_, encoder]) = around.get_mut(at) {
            submit(encoder, &[point], last(at));
            before = Some(last(at));
        }
        if at == pace.frames {
            break;
        }
        let began = Instant::now();
        recorded = record(rig, ctx, at + 1);
        prepared.push(began.elapsed().as_secs_f64() * 1e3);
    }
    wait(before.expect("a frame"));
    drop(around);
    vulkan.destroy_timeline(timeline).expect("a destroy");
    let times: Vec<Option<f64>> = written(&stamps)
        .as_chunks::<2>()
        .0
        .iter()
        .take(pace.frames)
        .map(|&[start, end]| Some(stamps.elapsed(start?, end?).as_secs_f64() * 1e3))
        .collect();
    let idle = idle_intervals(&times, &submits);
    let untimed = times.iter().filter(|time| time.is_none()).count();
    let times = times.into_iter().flatten().collect();
    Serial { warmed, times, untimed, idle, prepared, held: Vec::new() }
}

/// A reading's figures under `name`, every asked-for frame among those timed and those that
/// read no time; returns how many read none.
fn report(name: &str, serial: &Serial) -> usize {
    let Serial { warmed, times, untimed, idle, prepared, held } = serial;
    assert_eq!(times.len() + untimed, pace().frames, "{name}: every frame is accounted for");
    figure(&format!("{name}.warmed"), warmed);
    figure(&format!("{name}.frames_timed"), times.len());
    figure(&format!("{name}.frames_untimed"), untimed);
    // Every time in the frames' order: a quantile does not say how many frames were slow, or when.
    let every: Vec<String> = times.iter().map(|time| format!("{time:.3}")).collect();
    figure(&format!("{name}.gpu_ms"), format!("[{}]", every.join(", ")));
    let quantiles = |part: &str, values: &[f64], at: &[(&str, f64)]| {
        let mut values = values.to_vec();
        values.sort_by(f64::total_cmp);
        let Some(end) = values.len().checked_sub(1) else { return };
        for (quantile, q) in at {
            let value = values[(end as f64 * q).round() as usize];
            figure(&format!("{name}.{part}_{quantile}_ms"), format!("{value:.3}"));
        }
    };
    let ends = [("median", 0.5), ("greatest", 1.0)];
    quantiles("gpu", times, &[("median", 0.5), ("least", 0.0), ("p90", 0.9), ("greatest", 1.0)]);
    quantiles("idle", idle, &ends);
    quantiles("preparation", prepared, &ends);
    #[cfg(target_os = "macos")]
    if !held.is_empty() {
        let mut held = held.clone();
        held.sort_unstable();
        figure(&format!("{name}.fillers_median"), held[(held.len() - 1).div_ceil(2)]);
        figure(&format!("{name}.fillers_least"), held[0]);
        let bounded = held.iter().filter(|&&count| count == FILL_MOST).count();
        figure(&format!("{name}.intervals_at_{FILL_MOST}_fillers"), bounded);
    }
    #[cfg(not(target_os = "macos"))]
    assert!(held.is_empty(), "{name}: no loop but Metal's holds fillers");
    *untimed
}
