//! The recovery after a lost device (`README.md`, "Recovery"; D172, D183), and a region
//! admitted, released and admitted again (D182), on the lit rig of `device::lighting` and
//! criterion 1(c)'s emissive scene, whose pixels are exact against the reference: each
//! channel 0 or 255. The region's set is the rig's, its two textures of its own among it,
//! and a static block whose one instance is the scene's first; the other 63 are rows of a
//! full pass. Each frame is lit by one light too dim to move a byte, so that the bin table
//! read back shows the frame's lights given.
//!
//! The loss is the GPU's watchdog's, on native Metal alone (`lactose-rhi-metal`'s README,
//! "Loss"): Vulkan's suite loses no device (`lactose-rhi-vulkan`'s `tests/conformance.rs`),
//! and under Vulkan that test says why and returns.

use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_asset_api::{AssetId, AssetRef, UntypedHandle};
use lactose_ecs::RegionId;
use lactose_present_api::InstanceRow;
use lactose_renderer::{LightRecord, StaticBlock, StaticInstance, ViewData};
use lactose_rhi_api::{Device, QueueRole, Submit, TimelinePoint};

use super::lighting::{
    BOOM, EXTENT, LIT_CLEAR, PROJECTION, Placed, RANGE, Read, Rig, Set, assets, check_bins,
    compare, emissive_scene, header, light_at, pivot, placed_rig, records, reference, rows, run,
    shaded,
};
use super::{Kept, make_device, on_metal};
use crate::common::{REGION, executor, in_job};
use crate::shared::field::{handle, point};

/// The scene's instance the region's static block holds.
const STATIC: usize = 0;

/// The region's set: the rig's, and a static block of the scene's instance at [`STATIC`],
/// placed as its row would place it.
fn region(scene: &[Placed]) -> Vec<UntypedHandle> {
    let transform = rows(scene, 0)[STATIC].transform;
    let instance = StaticInstance { transform, mesh: 0, scale: 1.0 };
    let mesh = AssetRef::new(AssetId::from_name(scene[STATIC].mesh));
    let block = StaticBlock { meshes: vec![mesh], instances: vec![instance] };
    let mut set = assets();
    set.push(handle("recovery/block.static", block));
    set
}

/// The full pass: every instance of the scene but the block's.
fn dynamic(scene: &[Placed]) -> Vec<InstanceRow> {
    let mut rows = rows(scene, 0);
    rows.remove(STATIC);
    rows
}

/// The frames' set: criterion 1(c)'s, no ambient and an exposure of one, and one point light
/// before the wall, reaching every instance, too dim to move a byte.
fn lit() -> Set {
    let light = light_at([0.0, 0.0, 1.0], 0, point([1.0; 3], 1e-6, 20.0));
    Set { lights: vec![light], ambient: [0.0; 3], exposure: 1.0 }
}

/// What a frame from `pivot(0)` is held to: the view, the reference image, which the light
/// leaves the emissive scene's, and the light's record.
struct Want {
    view: ViewData,
    image: Vec<Option<[u8; 4]>>,
    records: Vec<LightRecord>,
}

impl Want {
    fn new(scene: &[Placed], set: &Set) -> Self {
        let view = ViewData::orbit(pivot(0), 0.0, 0.0, BOOM, PROJECTION, EXTENT, RANGE);
        let pixels = reference(scene, 0, &view, EXTENT);
        let records = records(&set.lights);
        assert_eq!(records.len(), 1);
        let image = shaded(&pixels, &view, &header(set, 1), &records);
        let unlit = shaded(&pixels, &view, &header(set, 0), &[]);
        assert_eq!(image, unlit, "the light moves no byte of the reference");
        assert!(image.iter().flatten().all(|p| p.iter().all(|&c| c == 0 || c == 255)));
        Self { view, image, records }
    }

    /// `read` against the reference, exactly, its bin table the rule's for the light, and the
    /// light in some bin.
    fn check(&self, what: &str, read: &Read) {
        assert_eq!(read.view, self.view, "{what}");
        let (_, compared) = compare(what, &read.pixels, &self.image, 0);
        check_bins(what, &read.bins, &self.view, &self.records);
        assert!(read.bins.iter().any(|bin| bin.count == 1), "{what}: the light is binned");
        eprintln!("{what}: exact at {compared} compared pixels");
    }
}

/// The region placed on `rig` and a frame read back from `pivot(0)`: the rig and the frame.
fn placed_and_read(
    ctx: &mut lactose_task::JobContext<'_>,
    rig: Rig,
    scene: &[Placed],
    set: Set,
) -> (Rig, Read) {
    let mut rig = placed_rig(ctx, rig, &region(scene), dynamic(scene), 0, Some(set));
    let read = rig.frame(ctx, pivot(0), true);
    (rig, read)
}

/// Loses `device` by the GPU's watchdog, as `lactose-rhi-metal`'s conformance suite does: a
/// submit that waits for a point nothing signals, and a wait past the watchdog's bound for
/// what it signals, which the loss ends. Every call is `rhi-api`'s. The time from the submit
/// to the wait's return.
fn lose(device: &dyn Device) -> Duration {
    let gate = device.create_timeline(0).expect("a timeline");
    let done = device.create_timeline(0).expect("a timeline");
    let start = Instant::now();
    device
        .submit(
            QueueRole::Graphics,
            Submit {
                encoders: &mut [],
                waits: &[TimelinePoint { timeline: gate, value: 1 }],
                signals: &[TimelinePoint { timeline: done, value: 1 }],
            },
        )
        .expect("the gated submit");
    let waited =
        device.wait_timeline(TimelinePoint { timeline: done, value: 1 }, Duration::from_secs(20));
    let lost = start.elapsed();
    assert!(device.is_lost(), "the watchdog loses the device: the wait returned {waited:?}");
    lost
}

/// On native Metal: a frame read back; the watchdog's loss; `regions` on the lost renderer;
/// the renderer, its graph and every clone of the device dropped; a new device with the same
/// sink, `with_g_buffer` with the same descriptions, each region admitted again in
/// `regions`' order and carried, a full pass of the same rows; the frame from the same pivot,
/// read back. The two frames are equal byte for byte, each is the reference's, and the
/// second's bin table, the new device's, holds the light given again.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn a_renderer_made_again_after_the_watchdog_s_loss_draws_what_it_drew() {
    const TEST: &str = "a_renderer_made_again_after_the_watchdog_s_loss_draws_what_it_drew";
    if !on_metal() {
        eprintln!(
            "{TEST}: skipped, the watchdog's loss is native Metal's here, and Vulkan's suite \
             loses no device"
        );
        return;
    }
    let scene = emissive_scene();
    let want = Want::new(&scene, &lit());
    let sink = Arc::new(Kept::default());
    let executor = executor(2);

    let first = make_device(&sink);
    let rig = Rig::new(&first, EXTENT, 64, 0);
    let (held, before) = (scene.clone(), lit());
    let (rig, before) = in_job(&executor, move |ctx| placed_and_read(ctx, rig, &held, before));
    want.check("before the loss", &before);
    let lost = lose(rig.device().as_ref());
    eprintln!("{TEST}: the watchdog lost the device {lost:?} after the gated submit");
    let regions: Vec<RegionId> = rig.renderer.regions().map(|(region, _)| region).collect();
    assert_eq!(regions, [REGION], "the lost renderer's regions");
    drop(rig);
    assert_eq!(Arc::strong_count(&first), 1, "the test holds the lost device's last reference");
    drop(first);

    let second = make_device(&sink);
    let rig = Rig::new(&second, EXTENT, 64, 0);
    let (held, again) = (scene.clone(), lit());
    let (rig, after) = in_job(&executor, move |ctx| placed_and_read(ctx, rig, &held, again));
    want.check("after the recovery", &after);
    assert!(after.pixels == before.pixels, "the frame after the recovery is the frame before");
    rig.finish();
    executor.shutdown();
    assert_eq!(Arc::strong_count(&second), 1, "the test holds the device's last reference");
    drop(second);
    let texts = sink.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(texts.is_empty(), "the layer or the driver spoke: {texts:?}");
    eprintln!("{TEST}: passed");
}

/// Row 300 (D182): frame A read back; the region released, and a frame read back in which
/// the block's instance no longer shows where it drew, nor anything of the region; the
/// region admitted again and carried until nothing is pending; frame B read back. A and B
/// are equal byte for byte, and each is the reference's. The region holds a static block,
/// undrawn until frames carry it again, and two textures of its own, held twice until a later
/// `open`.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn a_region_released_and_admitted_again_draws_what_it_drew() {
    const TEST: &str = "a_region_released_and_admitted_again_draws_what_it_drew";
    let scene = emissive_scene();
    let want = Want::new(&scene, &lit());
    // Where the block's instance alone covers a compared pixel.
    let alone = reference(&scene[STATIC..=STATIC], 0, &want.view, EXTENT);
    let alone = shaded(&alone, &want.view, &header(&lit(), 0), &[]);
    let covered: Vec<usize> =
        (0..alone.len()).filter(|&p| alone[p].is_some_and(|p| p != LIT_CLEAR)).collect();
    assert!(!covered.is_empty(), "the block's instance is in view");
    run(TEST, move |ctx, _, rig| {
        let (mut rig, a) = placed_and_read(ctx, rig, &scene, lit());
        want.check("A", &a);
        rig.renderer.release(REGION).expect("the region is released");
        let gone = rig.frame(ctx, pivot(0), true);
        assert!(
            covered.iter().all(|&p| gone.pixels[p] == LIT_CLEAR),
            "the released region's block no longer shows where it drew"
        );
        let shown = gone.pixels.iter().filter(|&&p| p != LIT_CLEAR).count();
        assert_eq!(shown, 0, "nothing of the released region is drawn");
        rig.arrive(ctx, pivot(0), &region(&scene));
        let b = rig.frame(ctx, pivot(0), true);
        want.check("B", &b);
        assert!(b.pixels == a.pixels, "B is A");
        rig.finish();
    });
}
