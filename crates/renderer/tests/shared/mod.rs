//! What the renderer's device tests and `lactose-app-client`'s `scene-500k` share, included by
//! `#[path]` in the one test target of each: the device a run asks for and its cooked shaders,
//! keys and passes, a job, the field on a rig with the cull's reference ([`field`]), and the
//! loop its frames are timed in ([`band`], [`filled`]).
//!
//! The renderer may name neither the asset store nor the cook (`crate-tiers.toml`), so a frame
//! read through the store is the client's test. These files name each other through `super`
//! alone, as neither target's root is theirs.

#![allow(dead_code, reason = "each test target uses part of the shared module")]

pub mod band;
pub mod field;
#[cfg(target_os = "macos")]
pub mod filled;

use std::num::NonZeroU64;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use lactose_core::{NetId, StableKey, Tick};
use lactose_ecs::{RegionId, WorldKind};
use lactose_present_api::{ExtractPass, InstanceRow, InstanceSink};
use lactose_renderer::Renderer;
use lactose_rhi_api::{
    CookedShader, Device, DeviceRequest, Format, HEAP_SLOTS_DEFAULT, Message, MessageSink,
    SAMPLERS_DEFAULT,
};
#[cfg(target_os = "macos")]
use lactose_rhi_metal::MetalDevice;
use lactose_rhi_vulkan::VulkanDevice;
use lactose_task::{Executor, GraphBuilder, GraphNode, JobContext};

/// The longest a test waits for a point or its job.
pub const PATIENCE: Duration = Duration::from_secs(20);

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The colour target's format every test uses.
pub const TARGET: Format = Format::Rgba8Unorm;

// ---- The device and its shaders ----

/// A sink that keeps what it is sent and prints each message in the form the run's judge
/// counts.
#[derive(Default)]
pub struct Kept(pub Mutex<Vec<String>>);

impl MessageSink for Kept {
    fn message(&self, message: &Message<'_>) {
        eprintln!("message: {message:?}");
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{message:?}"));
    }
}

/// Whether the run asks for native Metal: `LACTOSE_GPU_BACKEND` is `metal`, as the Metal step
/// of `cargo xtask gpu` sets it. Otherwise the device is Vulkan's.
pub fn on_metal() -> bool {
    std::env::var("LACTOSE_GPU_BACKEND").is_ok_and(|backend| backend == "metal")
}

/// A device of the backend [`on_metal`] names, on the adapter `LACTOSE_GPU_ADAPTER` names or
/// the first, with the default heap and sampler table and no surface.
pub fn make_device(sink: &Arc<Kept>) -> Arc<dyn Device> {
    let request = DeviceRequest {
        adapter: std::env::var("LACTOSE_GPU_ADAPTER").ok(),
        surface: None,
        heap_slots: HEAP_SLOTS_DEFAULT,
        samplers: SAMPLERS_DEFAULT,
        pipeline_cache: Vec::new(),
        messages: Arc::clone(sink) as _,
    };
    if on_metal() {
        #[cfg(target_os = "macos")]
        return Arc::new(MetalDevice::new(request).expect("a Metal device"));
        #[cfg(not(target_os = "macos"))]
        panic!("native Metal is asked for off macOS");
    }
    Arc::new(VulkanDevice::new(request).expect("a Vulkan device"))
}

/// The extension of the cooked shaders of the backend [`on_metal`] names.
pub fn cooked_extension() -> &'static str {
    if on_metal() { "msl" } else { "spirv" }
}

/// The cooked shader `<dir>/<source>.<entry>` for the device's backend, which `cargo xtask
/// gpu` cooks from `shaders/` into the directory `LACTOSE_GPU_SHADERS` names.
pub fn cooked(name: &str) -> CookedShader {
    let dir = std::env::var_os("LACTOSE_GPU_SHADERS").expect("LACTOSE_GPU_SHADERS is set");
    let path = std::path::Path::new(&dir).join(format!("{name}.{}", cooked_extension()));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    CookedShader::decode(&bytes).expect("a cooked shader")
}

// ---- Keys and passes ----

pub const REGION: RegionId = RegionId(1);

pub fn key(n: u64) -> StableKey {
    StableKey::Net(NetId::runtime(NonZeroU64::new(n).expect("non-zero")).expect("a key"))
}

/// One pass of a world, written through a sink of the test's own.
pub fn world_pass(
    renderer: &Renderer,
    kind: WorldKind,
    tick: Tick,
    full: bool,
    rows: &[InstanceRow],
) {
    let mut sink = renderer.sink();
    sink.begin(ExtractPass { kind, tick, full });
    sink.write(rows);
    sink.end();
}

// ---- A job ----

pub fn executor(workers: u32) -> Executor {
    Executor::builder().frame_workers(workers).background_workers(1).build().expect("an executor")
}

pub type Body = Box<dyn FnOnce(&mut JobContext<'_>) + Send>;

/// One unit that runs a closure once.
pub struct Job(Mutex<Option<Body>>);

impl GraphNode for Job {
    fn name(&self) -> &'static str {
        "test::frame"
    }

    fn units(&self) -> u32 {
        1
    }

    fn run(&self, _units: Range<u32>, ctx: &mut JobContext<'_>) {
        let body = lock(&self.0).take().expect("one unit, run once");
        body(ctx);
    }
}

/// Runs `body` as a job of `executor`'s and returns what it returned. A job that has not
/// returned within [`PATIENCE`] aborts the process with a message, so that a wait inside
/// the frame fails the test at the bound rather than at nextest's kill.
pub fn in_job<R: Send + 'static>(
    executor: &Executor,
    body: impl FnOnce(&mut JobContext<'_>) -> R + Send + 'static,
) -> R {
    let (done, returned) = mpsc::channel();
    let body: Body = Box::new(move |ctx| {
        // The receiver is gone only where the test thread has aborted.
        let _ = done.send(body(ctx));
    });
    let mut builder = GraphBuilder::new();
    builder.add_node(Arc::new(Job(Mutex::new(Some(body)))));
    let run = executor.run_graph(builder.build().expect("one node"));
    match returned.recv_timeout(PATIENCE) {
        Ok(out) => {
            executor.block_on(run).expect("the job runs");
            out
        }
        Err(error) => {
            eprintln!("the test's job did not return: {error}");
            std::process::abort();
        }
    }
}
