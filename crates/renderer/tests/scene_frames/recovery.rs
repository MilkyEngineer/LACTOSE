//! The recovery after a lost device on null (`README.md`, "Recovery"; D172): a renderer that
//! held regions and drew a full pass loses its device; `regions` reads what it held with no
//! device call; a renderer made on a new device with the same descriptions, given each region
//! again in `regions`' order and the same rows in a full pass, holds the same tables and
//! streams, byte for byte. With a G-buffer and the lighting, the light buffer and the bin
//! table are the new device's, the frame's lights are given again, and the first frame's
//! motion is its own camera's with a step of zero.
//!
//! Null moves bytes for buffer copies alone and runs no shader, so the bytes compared are
//! the tables the arrivals' copies carried and the streams as the copies read them back;
//! what a shader writes into them is the device test's (`tests/device/recovery.rs`).

use lactose_renderer::{CameraData, LightHeader, LightSet, MotionView, ViewData};

use super::geometry::lighting::{held, light, lit_rig, records};
use super::geometry::six;
use super::*;

/// The regions of these tests: one whose set holds a static block of three instances, and
/// one with no texture whose block holds two.
fn regions() -> Vec<(RegionId, Vec<UntypedHandle>)> {
    vec![(RegionId(1), set("r1", 2, 3)), (RegionId(2), bare("r2", 1, 2))]
}

/// The dynamic instances of these tests' full passes.
const INSTANCES: [(u64, &str); 3] = [(1, "r1-mesh"), (2, "r1-mesh"), (3, "r2-mesh")];

/// The first byte at which two frames' tables differ: the table's index and the byte's.
fn first_difference(a: &[Vec<u8>], b: &[Vec<u8>]) -> Option<(usize, usize)> {
    a.iter().zip(b).enumerate().find_map(|(table, (a, b))| {
        let byte = a.iter().zip(b).position(|(a, b)| a != b);
        byte.or_else(|| (a.len() != b.len()).then(|| a.len().min(b.len()))).map(|at| (table, at))
    })
}

/// `rig`'s regions admitted in `order`, carried until nothing is pending, and a frame with
/// a full pass of [`INSTANCES`] at tick 2; that frame. With `rows_first`, the carry's
/// frames carry a full pass at tick 1 too, as a run's first frames do.
fn held_and_drawn(
    rig: &mut Rig,
    ctx: &mut JobContext<'_>,
    order: &[RegionId],
    rows_first: bool,
) -> Frame {
    let regions = regions();
    for region in order {
        let (_, assets) = regions.iter().find(|(held, _)| held == region).expect("a region");
        ok(rig.renderer.admit(&arrival(region.0, assets)));
    }
    if rows_first {
        rig.dynamic(1, &INSTANCES);
    }
    rig.carry(ctx, 16);
    rig.dynamic(2, &INSTANCES);
    ok(rig.frame(ctx))
}

/// The device lost, and `regions` read from the lost renderer, which makes no device call.
fn lose(rig: &Rig) -> Vec<RegionId> {
    assert!(rig.device.control().lose(), "the device is gone");
    let calls = rig.device.calls();
    let held: Vec<RegionId> = rig.renderer.regions().map(|(region, _)| region).collect();
    assert_eq!(rig.device.calls(), calls, "`regions` calls no device");
    held
}

/// The scene's tables and streams after a full pass, before a loss and on a renderer made
/// again on a new device from `regions`, are equal byte for byte. Allocation is a function
/// of the calls (`allocation_is_the_lowest_first_fit_and_a_function_of_the_calls`), so the
/// same calls on the new renderer give the same slots, runs and record indices.
#[test]
fn a_renderer_made_again_from_its_regions_holds_the_same_tables_and_streams() {
    run(|ctx| {
        let mut rig = Rig::new(roomy);
        let ids: Vec<RegionId> = regions().iter().map(|(region, _)| *region).collect();
        let before = held_and_drawn(&mut rig, ctx, &ids, true).tables;
        assert!(rig.renderer.scene_stats().pending == 0, "carried whole before the loss");
        let held = lose(&rig);
        assert_eq!(held, ids, "the regions held, in ascending order");
        let stats = rig.renderer.scene_stats();
        drop(rig);

        let mut again = Rig::new(roomy);
        let after = held_and_drawn(&mut again, ctx, &held, false).tables;
        let regions: Vec<RegionId> = again.renderer.regions().map(|(region, _)| region).collect();
        assert_eq!(regions, held);
        assert_eq!(again.renderer.scene_stats().pending, stats.pending);
        assert_eq!(before.len(), TABLES);
        assert_eq!(first_difference(&before, &after), None, "the table and byte that differ");
        assert!(before[PLACES..=TURNS].iter().all(|stream| !stream.is_empty()));
    });
}

/// The camera record the last frame wrote, of `cameras`, the buffers `rig`'s latch writes:
/// the one whose bytes moved since `seen`.
fn written(rig: &Rig, cameras: &[String], seen: &mut Vec<Vec<u8>>) -> Vec<u8> {
    let now: Vec<Vec<u8>> = cameras.iter().map(|camera| rig.device.written_to(camera)).collect();
    let changed = now.iter().zip(seen.iter()).position(|(now, was)| now != was);
    let bytes = now[changed.expect("the latch wrote a camera")].clone();
    *seen = now;
    bytes
}

/// The camera a record's view holds.
fn camera_of(bytes: &[u8]) -> CameraData {
    CameraData {
        clip_from_cell: std::array::from_fn(|at| {
            f32::from_le_bytes(bytes[4 * at..4 * at + 4].try_into().expect("four"))
        }),
        cell: std::array::from_fn(|at| word(bytes, 16 + at).cast_signed()),
    }
}

/// With a G-buffer and the lighting, before a loss and on a renderer made again with
/// `with_g_buffer` from `regions`: the tables equal byte for byte; the first frame after the
/// rebuild lit by no light, since a frame's lights are given again by the frames that
/// follow, and given the same set the next frame holds the same light records; that frame's
/// light buffer and bin table the new device's, which null would refuse from another device
/// (D158); and the first frame's motion record its own camera's with a step of zero.
#[test]
fn a_lit_renderer_made_again_gives_its_lights_again_and_starts_with_no_motion() {
    run(|ctx| {
        let (a, b) = (light(1.0, 5.0), light(2.0, 6.0));
        let give = |rig: &mut Rig| {
            rig.before_prepare = Some(Box::new(move |renderer: &mut Renderer| {
                let set = LightSet { lights: &[a, b], ambient: [0.25, 0.5, 0.125], exposure: 2.0 };
                assert_eq!(ok(renderer.lights(&set)).lit, 2);
            }));
        };
        let header = LightHeader { count: 2, ambient: [0.25, 0.5, 0.125], exposure: 2.0 };
        let none = LightHeader { count: 0, ambient: [0.0; 3], exposure: 1.0 };
        let ids: Vec<RegionId> = regions().iter().map(|(region, _)| *region).collect();

        let mut rig = lit_rig(six(), 4);
        let drawn = held_and_drawn(&mut rig, ctx, &ids, true);
        give(&mut rig);
        let lit = ok(rig.frame(ctx));
        assert_eq!(held(&rig.device, &lit), (header, records(&[a, b])));
        let held_regions = lose(&rig);
        let lost = Arc::clone(&rig.device);
        drop(rig);

        let device = six();
        let mut again = lit_rig(Arc::clone(&device), 4);
        let cameras = again.device.labelled("cheddar::camera");
        let mut seen: Vec<Vec<u8>> = cameras.iter().map(|_| Vec::new()).collect();
        // The first frame, which carries the regions' first bytes: its own camera, no
        // motion, and no lights.
        again.fraction = 0.75;
        let regions = regions();
        for region in &held_regions {
            let (_, assets) = regions.iter().find(|(held, _)| held == region).expect("a region");
            ok(again.renderer.admit(&arrival(region.0, assets)));
        }
        let first = ok(again.frame(ctx));
        let bytes = written(&again, &cameras, &mut seen);
        assert_eq!(bytes.len(), MotionView::VIEW_BYTES as usize);
        let motion = MotionView { before: camera_of(&bytes), step: 0.0 }.to_bytes();
        assert_eq!(bytes[ViewData::BYTES as usize..], motion[..], "no motion");
        assert_eq!(held(&again.device, &first), (none, Vec::new()), "no lights given yet");
        // A later frame moves: the motion record is the latch's, not a constant.
        again.fraction = 0.25;
        again.carry(ctx, 16);
        again.fraction = 1.0;
        again.dynamic(2, &INSTANCES);
        let drawn_again = ok(again.frame(ctx));
        assert_eq!(first_difference(&drawn.tables, &drawn_again.tables), None, "table, byte");
        give(&mut again);
        let relit = ok(again.frame(ctx));
        assert_eq!(held(&again.device, &relit), (header, records(&[a, b])), "given again");
        let lights = again.device.labelled("cheddar::lights");
        assert!(lights.contains(&super::geometry::lighting::lights_of(&relit)), "{lights:?}");
        assert_eq!(again.device.labelled("cheddar::bins").len(), 1, "the new bin table");
        assert!(!Arc::ptr_eq(&lost, &device), "a new device");
        // The rig's own readbacks and target, which it never destroys, are all that is left.
        let rigs = [i64::try_from(TABLES).expect("a count"), 1, 0, 0, 0];
        assert_eq!(lost.live(), rigs, "nothing of the lost renderer is left on its device");
    });
}
