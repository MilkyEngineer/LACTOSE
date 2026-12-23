//! The cull on a device (`README.md`, "The scene's proof"): criterion 1(b) at each station of
//! the field against the reference of decision 5.5, the margin, what the cull passes over,
//! the overflow rule by its canary (decision 5.6) and the report. Each runs a renderer made
//! with a G-buffer and without the lighting, whose geometry pass draws what the cull
//! compacted.
//!
//! The field is `field-500k`, placed by `lactose-scene-gen`'s builder, and `field-5k` on
//! lavapipe, the CI runner's driver, which runs it on every pull request (the milestone 3
//! plan, criterion 1(b)). Its static placements arrive as one region's block; its moving
//! ones are dynamic rows, written once and left where they are.
//!
//! **The reference** is the rule of "The cull" evaluated in 64-bit floats from the stored
//! 32-bit values the frame read back: the place stream, the mesh table and the view the latch
//! wrote. For each instance it gives the rule's exact outcome and every outcome the device
//! may have: either side of each boundary the instance is within `ViewData::margin` of, and
//! the exact one elsewhere. An instance is drawn whole or not at all, at one level.
//!
//! **What is compared** in a frame within its capacities: each slot's outcome, read from the
//! entry table, is one the reference allows; each pipeline's arguments draw three times its
//! drawn triangles from its range's first index, once; its range below `3 * drawn` holds
//! exactly the triangles of the slots' outcomes as a multiset, each named by its slot, its
//! cluster and its three local indices as the index pool holds them, so a triangle written
//! twice fails and so does one not written; and the rest of the range is the canary the test
//! wrote before the frame.

use std::sync::Arc;

use lactose_asset_api::{AssetId, AssetRef};
use lactose_math::render::RenderPosition;
use lactose_present_api::{InstanceRow, RenderTransform};
use lactose_renderer::{
    ClusterRecord, InstancePlace, InstanceTurn, MaterialRecord, MeshRecord, Pipeline, Pool,
    RegionArrival, SceneDesc, Vertex, ViewData,
};
use lactose_rhi_api::Device;
#[cfg(target_os = "macos")]
use lactose_scene_gen::Station;
use lactose_scene_gen::{Field, Placement};
use lactose_task::JobContext;

use super::{Kept, make_device};
#[cfg(target_os = "macos")]
use crate::common::PATIENCE;
use crate::common::{REGION, executor, in_job, key};
#[cfg(target_os = "macos")]
use crate::shared::band::{Pace, Serial, idle_intervals};
use crate::shared::field::{
    Content, Out, Pose, Read, Rig, cluster, compare, handle, judge, moving_rows, position, print,
    table_mesh, the_field, words,
};
#[cfg(target_os = "macos")]
use crate::shared::field::{lights_about, moving_sets, sent};
#[cfg(target_os = "macos")]
use crate::shared::filled::{FILL_MOST, Fillers, filled, filler_pipeline};

/// The first key of the rows a test writes beside the field's moving placements.
const SPARE: u64 = 1 << 40;

/// A row at `position`, unturned.
fn spare(n: u64, mesh: AssetId, position: RenderPosition) -> InstanceRow {
    InstanceRow {
        key: key(SPARE + n),
        mesh: AssetRef::new(mesh),
        transform: RenderTransform { position, rotation: [0.0, 0.0, 0.0, 1.0] },
        no_interpolate: true,
    }
}

/// Runs `body` in a job with the test's device, then fails the test on any message.
pub(super) fn run(
    test: &str,
    body: impl FnOnce(&mut JobContext<'_>, &Arc<dyn Device>) + Send + 'static,
) {
    let sink = Arc::new(Kept::default());
    let device = make_device(&sink);
    let executor = executor(2);
    let held = Arc::clone(&device);
    in_job(&executor, move |ctx| body(ctx, &held));
    executor.shutdown();
    assert_eq!(Arc::strong_count(&device), 1, "the test holds the device's last reference");
    drop(device);
    let texts = sink.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(texts.is_empty(), "the layer or the driver spoke: {texts:?}");
    eprintln!("{test}: passed");
}

/// [`run`] for a test of several cases: `setup` on the test thread, then each case a job of
/// its own, so that `in_job`'s bound holds each case and not their sum.
fn run_cases<T: Send + Sync + 'static>(
    test: &str,
    setup: impl FnOnce(&Arc<dyn Device>) -> T,
    cases: usize,
    body: impl Fn(&mut JobContext<'_>, &Arc<dyn Device>, &T, usize) + Send + Sync + 'static,
) {
    let sink = Arc::new(Kept::default());
    let device = make_device(&sink);
    let executor = executor(2);
    let shared = Arc::new(setup(&device));
    let body = Arc::new(body);
    for case in 0..cases {
        let (held, shared, body) = (Arc::clone(&device), Arc::clone(&shared), Arc::clone(&body));
        in_job(&executor, move |ctx| body(ctx, &held, &shared, case));
    }
    executor.shutdown();
    drop(shared);
    assert_eq!(Arc::strong_count(&device), 1, "the test holds the device's last reference");
    drop(device);
    let texts = sink.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(texts.is_empty(), "the layer or the driver spoke: {texts:?}");
    eprintln!("{test}: passed");
}

// ---- The tests ----

/// Criterion 1(b), what the cull passes over and the report: each station of the field
/// drawn as the reference allows, with three rows in front of `near` the cull passes over;
/// the report one frame behind and none for a torn frame.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn each_station_draws_the_references_triangles() {
    run("each_station_draws_the_references_triangles", |ctx, device| {
        let content = Content::new(the_field(&**device));
        let field = &content.field;
        let views: Vec<ViewData> = field.stations.iter().map(|s| field.view(s)).collect();
        let needed = content.needed(&views);
        eprintln!("device: {:?}", device.info());
        eprintln!("capacities: entries {}, triangles {:?}", needed.0, needed.1);
        let rows = moving_rows(&content);
        let statics = field.instances - field.moving;
        let mut rig = Rig::new(device, &content, statics, rows.len() as u32 + 3, needed);
        let station = |name: &str| {
            Pose::of(field.stations.iter().find(|s| s.name == name).expect("a station"))
        };
        // Six metres in front of `near`'s eye, which looks along -z: a row that is removed,
        // one of a mesh never admitted, and one of the mesh with bones, which no pre-pass
        // skins.
        let field_mesh = content.meshes[0].0;
        let never = AssetId::from_name("spare/never.mesh");
        let with_bones = AssetId::from_name("spare/skinned.mesh");
        let mut written = rows.clone();
        let eye = field.stations.iter().find(|s| s.name == "near").expect("near").pivot;
        let before = |x: f64| position([eye.x.to_f64() + x, eye.y.to_f64(), eye.z.to_f64() - 6.0]);
        written.extend([
            spare(0, field_mesh, before(-1.0)),
            spare(1, never, before(0.0)),
            spare(2, with_bones, before(1.0)),
        ]);
        rig.pass(&written, &[]);
        rig.arrive(ctx, &content.assets(true), station("away"));
        rig.pass(&[], &[key(SPARE)]);
        rig.frame(ctx, station("away"), false);

        rig.canary(ctx);
        let near = rig.frame(ctx, station("near"), true).expect("a read");
        let compared = compare(&rig, &near, false);
        print("near", &near, &compared);
        assert!(compared.slots > 0, "near draws");
        // The three rows the cull passes over, each in view.
        let places: Vec<InstancePlace> = near
            .of(Out::Places)
            .as_chunks::<64>()
            .0
            .iter()
            .map(InstancePlace::from_bytes)
            .collect();
        let at = |x: f64| places.iter().position(|p| p.current == before(x));
        let (removed, unmeshed, unskinned) = (at(-1.0), at(0.0), at(1.0));
        let unmeshed = unmeshed.expect("the row of a mesh never admitted holds a line");
        let unskinned = unskinned.expect("the row with bones holds a line");
        assert_eq!(places[unmeshed].mesh, InstancePlace::NO_MESH);
        assert_ne!(places[unmeshed].flags & InstancePlace::LIVE, 0);
        assert_ne!(places[unskinned].flags & InstancePlace::LIVE, 0);
        assert_eq!(places[unskinned].skin, InstancePlace::NO_SKIN);
        let extent = rows.len() + 3;
        if let Some(removed) = removed {
            assert_eq!(places[removed].flags & InstancePlace::LIVE, 0, "the removed row");
            assert!(removed < extent);
        }
        // The field's mesh as the frame's table holds it, from the line of a moving row of
        // it: the reference draws an ordinary instance of it at each of the three places, so
        // that each is passed over for what its row is and not for where it stands.
        let ordinary = content
            .placements
            .iter()
            .filter(|placement| placement.moving)
            .zip(&rows)
            .find(|(placement, _)| placement.mesh == 0)
            .map(|(_, row)| row.transform.position)
            .expect("a moving row of the field's mesh");
        let field_table = places
            .iter()
            .find(|place| place.current == ordinary)
            .map(|place| table_mesh(&words(near.of(Out::Meshes)), place.mesh))
            .expect("the moving row of the field's mesh holds a line");
        for slot in [Some(unmeshed), Some(unskinned), removed].into_iter().flatten() {
            let judged = judge(&near.view, &places[slot], near.fraction, &field_table);
            assert!(judged.exact.is_some(), "slot {slot} is in near's view");
            assert_eq!(compared.outcomes[slot].0, None, "slot {slot} is passed over");
        }
        eprintln!("passed over: removed {removed:?}, NO_MESH {unmeshed}, unskinned {unskinned}");

        // The report: the near frame's at the next open; a torn frame's none.
        rig.torn();
        let report = rig.reported.expect("a report");
        assert_eq!((report.frame, report.counts), (near.frame, near.counts));
        // A torn frame frees every slot: the dynamic instances return as a full pass
        // writes them again (`README.md`, "`torn`").
        rig.pass(&written[..rows.len()], &[]);
        rig.canary(ctx);
        let far = rig.frame(ctx, station("far"), true).expect("a read");
        assert_eq!(rig.reported.map(|r| r.frame), Some(near.frame), "none for the torn frame");
        let compared = compare(&rig, &far, false);
        print("far", &far, &compared);
        rig.canary(ctx);
        let away = rig.frame(ctx, station("away"), true).expect("a read");
        let report = rig.reported.expect("a report");
        assert_eq!((report.frame, report.counts), (far.frame, far.counts));
        let compared = compare(&rig, &away, false);
        print("away", &away, &compared);
        assert_eq!((compared.slots, compared.triangles), (0, 0), "away draws nothing");
        rig.finish();
    });
}

/// The overflow rule: a frame at `near` with too few entries, and one with too small a
/// range for each pipeline it draws. Below `3 * drawn` no index is the canary and at or
/// above it every one is; each triangle drawn is written once and is of an allowed level;
/// `drawn + dropped` is within the reference's; and the next open counts the overflow. Each
/// case is a job of its own.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn a_frame_past_its_capacities_keeps_the_canary_and_counts_what_it_drops() {
    run_cases(
        "a_frame_past_its_capacities_keeps_the_canary_and_counts_what_it_drops",
        |device| Content::new(the_field(&**device)),
        2,
        |ctx, device, content, case| {
            let field = &content.field;
            let near = field.stations.iter().find(|s| s.name == "near").expect("near");
            let (entries, triangles) = content.needed(&[field.view(near)]);
            let rows = moving_rows(content);
            let statics = field.instances - field.moving;
            let half = triangles.map(|t| t / 2);
            let (what, capacities) =
                [("entries", (entries / 2, triangles)), ("ranges", (entries, half))][case];
            let mut rig = Rig::new(device, content, statics, rows.len() as u32, capacities);
            rig.pass(&rows, &[]);
            let away = Pose::of(field.stations.iter().find(|s| s.name == "away").expect("away"));
            rig.arrive(ctx, &content.assets(true), away);
            rig.canary(ctx);
            let read = rig.frame(ctx, Pose::of(near), true).expect("a read");
            let compared = compare(&rig, &read, true);
            print(what, &read, &compared);
            let counts = read.counts;
            let mut dropped = 0u64;
            for (p, range) in rig.ranges.iter().enumerate() {
                let pipeline = Pipeline::new(p as u32).expect("below COUNT");
                let (drawn, lost) =
                    (counts.drawn(pipeline, *range), counts.dropped(pipeline, *range));
                let all = u64::from(drawn) + u64::from(lost);
                assert!(
                    (compared.least[p]..=compared.most[p]).contains(&all),
                    "{what}: pipeline {p}: drawn {drawn} + dropped {lost} outside [{}, {}]",
                    compared.least[p],
                    compared.most[p]
                );
                dropped += u64::from(lost);
            }
            assert!(dropped > 0, "{what}: the frame dropped triangles");
            if what == "entries" {
                assert!(counts.clusters_dropped(rig.entries) > 0, "the entries overflowed");
            } else {
                assert_eq!(counts.clusters_dropped(rig.entries), 0, "no entry overflowed");
            }
            rig.open();
            let stats = rig.renderer.scene_stats();
            assert_eq!(stats.overflow_frames, 1, "{what}");
            assert_eq!(stats.triangles_dropped, dropped, "{what}");
            assert_eq!(
                stats.clusters_dropped,
                u64::from(counts.clusters_dropped(rig.entries)),
                "{what}"
            );
            // The pools the report fills: the entry table's and each pipeline's range.
            let memory = rig.renderer.memory();
            let table = memory.pool(Pool::Entries);
            assert_eq!(table.capacity, u64::from(rig.entries), "{what}: the entries' capacity");
            assert_eq!(table.used, u64::from(counts.placed(rig.entries)), "{what}: entries used");
            let refused = u64::from(counts.clusters_dropped(rig.entries));
            assert_eq!(table.refused, refused, "{what}: entries refused");
            assert!(table.peak >= table.used, "{what}: the entries' peak");
            for (p, (range, pool)) in rig.ranges.iter().zip(memory.compacted).enumerate() {
                let pipeline = Pipeline::new(p as u32).expect("below COUNT");
                let (drawn, lost) =
                    (counts.drawn(pipeline, *range), counts.dropped(pipeline, *range));
                assert_eq!(pool.capacity, u64::from(range.capacity), "{what}: range {p}");
                assert_eq!(pool.used, u64::from(drawn), "{what}: range {p}'s used");
                assert_eq!(pool.refused, u64::from(lost), "{what}: range {p}'s refused");
                assert!(pool.peak >= pool.used, "{what}: range {p}'s peak");
            }
            rig.renderer.prepare().expect("the frame prepares");
            rig.renderer.torn();
            rig.finish();
        },
    );
}

/// The margin: instances placed in 64-bit floats on a sweep from 0.25 to 2 `ulp(m)`, in
/// steps of 0.125, on each side of each frustum plane within the range, of the range and
/// of each level's switch; every outcome that differs from the reference's exact one is
/// within its boundary's margin, and the run prints, for each boundary, the farthest an
/// outcome differed at, in `ulp(m)`.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn instances_about_each_boundary_differ_only_within_its_margin() {
    run("instances_about_each_boundary_differ_only_within_its_margin", |ctx, device| {
        let content = Content::new(the_field(&**device));
        let field = &content.field;
        let pose = Pose {
            pivot: RenderPosition { cell: [0; 3], offset: [0.0, 1.7, 0.0] },
            yaw: 0.0,
            pitch: 0.0,
            boom: 0.0,
        };
        let view = ViewData::orbit(
            pose.pivot,
            pose.yaw,
            pose.pitch,
            pose.boom,
            field.projection,
            field.extent,
            field.range,
        );
        let (mesh_id, mesh) = &content.meshes[0];
        let r = f64::from(mesh.radius);
        let eye = view.eye.map(f64::from);
        // Along -z: yaw and pitch zero.
        let along = move |t: f64| -> [f64; 3] { [eye[0], eye[1], eye[2] - t] };
        // Each boundary: its name, the plane it is or `None` for a distance, and the centre
        // at signed distance `delta` past it in metres, outside a plane, beyond the range
        // or beyond a switch for `delta` above zero.
        type Centre = Box<dyn Fn(f64) -> [f64; 3]>;
        let mut boundaries: Vec<(String, Option<usize>, Centre)> = Vec::new();
        let anchor = along(30.0);
        for (i, plane) in view.planes.iter().enumerate() {
            let n = [plane[0], plane[1], plane[2]].map(f64::from);
            let s0 = (0..3).map(|a| n[a] * anchor[a]).sum::<f64>() + f64::from(plane[3]);
            let nn = (0..3).map(|a| n[a] * n[a]).sum::<f64>();
            let centre = move |delta: f64| -> [f64; 3] {
                let t = (-r - delta - s0) / nn;
                core::array::from_fn(|a| anchor[a] + n[a] * t)
            };
            let at = centre(0.0);
            let distance = (0..3).map(|a| (at[a] - eye[a]).powi(2)).sum::<f64>().sqrt();
            // The far plane lies past the range, whose cull decides there.
            if distance < 0.9 * f64::from(view.range) {
                boundaries.push((format!("plane {i}"), Some(i), Box::new(centre)));
            }
        }
        let range = f64::from(view.range);
        boundaries.push(("range".into(), None, Box::new(move |delta| along(range + delta))));
        let size = r * f64::from(view.lod_scale);
        let mut reaches = vec![range];
        for (k, level) in mesh.levels.iter().enumerate().filter(|(_, l)| l.switch > 0.0) {
            let reach = size / f64::from(level.switch);
            reaches.push(reach);
            let centre = move |delta| along(reach + delta);
            boundaries.push((format!("switch {k}"), None, Box::new(centre)));
        }
        // How far past its boundary a stored centre is, in metres, by the rule's terms in
        // 64-bit floats, the camera in the origin's cell.
        let past = |b: usize, at: RenderPosition| -> f64 {
            let c: [f64; 3] = core::array::from_fn(|a| {
                f64::from(at.cell[a]) * f64::from(RenderPosition::CELL_SIZE)
                    + f64::from(at.offset[a])
            });
            match boundaries[b].1 {
                Some(i) => {
                    let plane = view.planes[i];
                    let s = (0..3).map(|a| f64::from(plane[a]) * c[a]).sum::<f64>()
                        + f64::from(plane[3]);
                    -r - s
                }
                None => {
                    let d = (0..3).map(|a| (c[a] - eye[a]).powi(2)).sum::<f64>().sqrt();
                    let first = boundaries.iter().position(|b| b.1.is_none()).expect("a range");
                    d - reaches[b - first]
                }
            }
        };
        // `ulp(m)` from the test's own `m` ("The margin"), not from `ViewData::margin`: a
        // build of other margins moves the reference's margin and leaves the sweep's unit.
        let unit = |b: usize, at: RenderPosition| -> f64 {
            let own = at.relative_to(view.camera.cell).iter().fold(64.0_f32, |m, x| m.max(x.abs()));
            let m = match boundaries[b].1 {
                Some(i) => own.max(view.planes[i][3].abs()).max(mesh.radius.abs()),
                None => view.eye.iter().fold(own, |m, e| m.max(e.abs())),
            };
            f64::from(m.next_up() - m)
        };
        let steps: Vec<i32> = (-16..=16).filter(|k: &i32| k.abs() >= 2).collect();
        let mut rows = Vec::new();
        let mut placed: Vec<(usize, RenderPosition)> = Vec::new();
        for (b, (_, _, centre)) in boundaries.iter().enumerate() {
            let ulp = unit(b, position(centre(0.0)));
            for &k in &steps {
                let at = position(centre(f64::from(k) * 0.125 * ulp));
                rows.push(spare(rows.len() as u64, *mesh_id, at));
                placed.push((b, at));
            }
        }
        let needed = (rows.len() as u32 * 64, [rows.len() as u32 * 1024; Pipeline::COUNT]);
        let mut rig = Rig::new(device, &content, 0, rows.len() as u32, needed);
        rig.pass(&rows, &[]);
        rig.arrive(ctx, &content.assets(false), pose);
        rig.canary(ctx);
        let read = rig.frame(ctx, pose, true).expect("a read");
        assert_eq!(read.view, view, "the latched view is the one the instances were placed by");
        let compared = compare(&rig, &read, false);
        print("sweep", &read, &compared);
        let places: Vec<InstancePlace> = read
            .of(Out::Places)
            .as_chunks::<64>()
            .0
            .iter()
            .map(InstancePlace::from_bytes)
            .collect();
        // For each boundary: the stored centres' distances past it in `ulp(m)`, those whose
        // outcome differed from the exact rule's, and the farthest of those.
        let mut swept: Vec<(f64, f64)> = vec![(f64::INFINITY, f64::NEG_INFINITY); boundaries.len()];
        let mut differed: Vec<Vec<f64>> = vec![Vec::new(); boundaries.len()];
        for (b, stored) in placed {
            let slot = places
                .iter()
                .position(|p| p.flags & InstancePlace::LIVE != 0 && p.current == stored)
                .expect("each placed row holds a line");
            let at = past(b, stored) / unit(b, stored);
            swept[b] = (swept[b].0.min(at), swept[b].1.max(at));
            let (device, judged) = &compared.outcomes[slot];
            if *device != judged.exact {
                differed[b].push(at);
            }
        }
        for (b, (name, _, _)) in boundaries.iter().enumerate() {
            let farthest = differed[b].iter().fold(0.0_f64, |m, at| m.max(at.abs()));
            eprintln!(
                "{name}: stored from {:.3} to {:.3} ulp(m) past it; {} of {} differ from the \
                 exact rule, the farthest {farthest:.3} ulp(m) from it",
                swept[b].0,
                swept[b].1,
                differed[b].len(),
                steps.len(),
            );
        }
        rig.finish();
    });
}

/// The interpolated centre: rows moved across the range between two ticks, drawn at a
/// fraction strictly between them, are culled where the frame draws them. Each row is
/// inside the range at the earlier tick and outside it at the later; at 0.375 the first
/// ten are inside and the rest outside, so a cull at either tick's position fails.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn rows_moved_across_the_range_are_culled_where_the_frame_draws_them() {
    run("rows_moved_across_the_range_are_culled_where_the_frame_draws_them", |ctx, device| {
        let content = Content::new(the_field(&**device));
        let field = &content.field;
        let pivot = RenderPosition { cell: [0; 3], offset: [0.0, 1.7, 0.0] };
        let pose = Pose { pivot, yaw: 0.0, pitch: 0.0, boom: 0.0 };
        let view =
            ViewData::orbit(pivot, 0.0, 0.0, 0.0, field.projection, field.extent, field.range);
        let eye = view.eye.map(f64::from);
        let range = f64::from(view.range);
        // Along -z, `t` metres from the eye; row `k`'s centre at 0.375 is `range - 19 + 2k`.
        let along = |t: f64| position([eye[0], eye[1], eye[2] - t]);
        let mesh = content.meshes[0].0;
        let moved = |k: u64, t: f64, no_interpolate: bool| InstanceRow {
            no_interpolate,
            ..spare(k, mesh, along(t + 2.0 * k as f64))
        };
        let rows = 16;
        let earlier: Vec<InstanceRow> = (0..rows).map(|k| moved(k, range - 49.0, true)).collect();
        let later: Vec<InstanceRow> = (0..rows).map(|k| moved(k, range + 31.0, false)).collect();
        let needed = (rows as u32 * 64, [rows as u32 * 1024; Pipeline::COUNT]);
        let mut rig = Rig::new(device, &content, 0, rows as u32, needed);
        rig.pass(&earlier, &[]);
        rig.arrive(ctx, &content.assets(false), pose);
        rig.pass(&later, &[]);
        rig.fraction = 0.375;
        rig.canary(ctx);
        let read = rig.frame(ctx, pose, true).expect("a read");
        assert_eq!(read.view, view, "the latched view is the one the rows were placed by");
        let compared = compare(&rig, &read, false);
        print("moved", &read, &compared);
        let places: Vec<InstancePlace> = read
            .of(Out::Places)
            .as_chunks::<64>()
            .0
            .iter()
            .map(InstancePlace::from_bytes)
            .collect();
        for (k, (from, to)) in earlier.iter().zip(&later).enumerate() {
            let slot = places
                .iter()
                .position(|p| {
                    p.flags & InstancePlace::LIVE != 0 && p.current == to.transform.position
                })
                .unwrap_or_else(|| panic!("row {k} holds a line"));
            assert_eq!(places[slot].previous, from.transform.position, "row {k} moved");
            let drawn = compared.outcomes[slot].0.is_some();
            assert_eq!(drawn, k < 10, "row {k} is culled where it is drawn");
        }
        rig.finish();
    });
}

// ---- The order carried, on a device ----

/// The spans of the tables' bytes, as `(out, range)`, that the mesh whose record is `mesh`
/// in `reference` takes: its records, its levels' parts, their clusters, each cluster's
/// local indices and the vertices they reach, and each cluster's material record.
fn mesh_spans(reference: &Read, mesh: u32) -> Vec<(Out, core::ops::Range<usize>)> {
    let records = words(reference.of(Out::Meshes));
    let clusters = words(reference.of(Out::Clusters));
    let indices = reference.of(Out::Indices);
    let record = |i: u32| &records[i as usize * 4..i as usize * 4 + 4];
    let line = |i: u32, bytes: u32| (i * bytes) as usize..((i + 1) * bytes) as usize;
    let mut spans = Vec::new();
    let levels = record(mesh)[1];
    for at in mesh..=mesh + levels {
        spans.push((Out::Meshes, line(at, MeshRecord::BYTES)));
    }
    for level in mesh + 1..=mesh + levels {
        let level = record(level);
        for part in level[1]..level[1] + level[2] {
            spans.push((Out::Meshes, line(part, MeshRecord::BYTES)));
            let part = record(part);
            for at in part[1]..part[1] + part[2] {
                spans.push((Out::Clusters, line(at, ClusterRecord::BYTES)));
                let c = cluster(&clusters, at);
                let local = c.index_first as usize..(c.index_first + 3 * c.triangles) as usize;
                let reach = indices[local.clone()].iter().max().map_or(0, |&i| u32::from(i) + 1);
                spans.push((Out::Indices, local));
                let vertices = c.vertex_first * Vertex::BYTES;
                let end = (c.vertex_first + reach) * Vertex::BYTES;
                spans.push((Out::Vertices, vertices as usize..end as usize));
                spans.push((Out::Materials, line(c.material, MaterialRecord::BYTES)));
            }
        }
    }
    spans
}

/// "The order carried" on a device (the scene's proof; `scene-impl`'s null test
/// `the_order_carried_leaves_no_live_line_naming_a_mesh_not_yet_whole`): a region of the
/// field's 64 meshes and a block of some of its static instances, with two dynamic rows,
/// carried under a small `arrival_bytes`, every table and stream read back after each
/// frame. On each readback every `LIVE` line that names a mesh names one whose records,
/// clusters, indices, vertices and material records are the reference's, the same calls
/// carried whole, and every `LIVE` static line and its turn line are the reference's. The
/// field's materials name no texture but the defaults, so no slot is checked here; null's
/// test checks them.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_order_carried_leaves_no_live_line_naming_a_mesh_not_yet_whole() {
    run("the_order_carried_leaves_no_live_line_naming_a_mesh_not_yet_whole", |ctx, device| {
        let mut content = Content::new(Field::field_5k());
        let fixed: Vec<Placement> =
            content.placements.iter().filter(|p| !p.moving).take(256).cloned().collect();
        let mut assets = content.cooked.handles().to_vec();
        assets.push(handle("field/block", content.cooked.block(&fixed).expect("a block")));
        let pose = Pose::of(&content.field.stations[0]);
        let (first, last) = (content.meshes[0].0, content.meshes[63].0);
        let rows = [
            spare(0, first, position([0.0, 1.7, -6.0])),
            spare(1, last, position([2.0, 1.7, -6.0])),
        ];
        let capacities = (64, [64; Pipeline::COUNT]);
        let dynamic = rows.len() as u32;
        let statics = fixed.len() as u32;

        // The reference: the same calls carried whole.
        let mut whole = Rig::new(device, &content, statics, dynamic, capacities);
        whole.pass(&rows, &[]);
        whole.arrive(ctx, &assets, pose);
        let reference = whole.frame(ctx, pose, true).expect("a read");
        whole.finish();
        let all = content.all_meshes();
        let bytes: usize = all
            .map(|m| {
                m.vertices.len() * Vertex::BYTES as usize + m.indices.len() + m.clusters.len() * 24
            })
            .sum();
        // Some forty frames' worth, and never below the largest unit a frame carries whole.
        content.arrival_bytes = SceneDesc::LARGEST_WHOLE_UNIT.max((bytes / 40) as u32 & !3);

        let mut rig = Rig::new(device, &content, statics, dynamic, capacities);
        rig.pass(&rows, &[]);
        rig.renderer
            .admit(&RegionArrival { region: REGION, assets: &assets })
            .expect("the region is admitted");
        let mut named = std::collections::BTreeSet::new();
        let mut frames = 0;
        loop {
            let read = rig.frame(ctx, pose, true).expect("a read");
            frames += 1;
            let lines = read.of(Out::Places).len() / InstancePlace::BYTES as usize;
            for slot in 0..lines {
                let line = |out: Out, bytes: u32| {
                    let span = slot * bytes as usize..(slot + 1) * bytes as usize;
                    (read.of(out)[span.clone()].to_vec(), reference.of(out)[span].to_vec())
                };
                let (bytes, expected) = line(Out::Places, InstancePlace::BYTES);
                let place = InstancePlace::from_bytes(bytes.as_slice().try_into().expect("a line"));
                if place.flags & InstancePlace::LIVE == 0 {
                    continue;
                }
                if slot >= dynamic as usize {
                    assert_eq!(bytes, expected, "frame {frames}: static slot {slot}");
                    let (turn, expected) = line(Out::Turns, InstanceTurn::BYTES);
                    assert_eq!(turn, expected, "frame {frames}: slot {slot}'s turn line");
                }
                if place.mesh == InstancePlace::NO_MESH {
                    continue;
                }
                named.insert(place.mesh);
                for (out, span) in mesh_spans(&reference, place.mesh) {
                    assert_eq!(
                        read.of(out)[span.clone()],
                        reference.of(out)[span.clone()],
                        "frame {frames}: slot {slot}'s mesh {}: {out:?} at {span:?}",
                        place.mesh
                    );
                }
            }
            if rig.renderer.scene_stats().pending == 0 {
                break;
            }
            assert!(frames < 400, "the region arrives within 400 frames");
        }
        eprintln!(
            "carried in {frames} frames of {} bytes; meshes named {}",
            content.arrival_bytes,
            named.len()
        );
        assert!(frames > 10, "a small budget carries over many frames: {frames}");
        let last = rig.frame(ctx, pose, true).expect("a read");
        for out in [
            Out::Meshes,
            Out::Clusters,
            Out::Indices,
            Out::Places,
            Out::Vertices,
            Out::Materials,
            Out::Turns,
        ] {
            assert!(last.of(out) == reference.of(out), "the tables carried whole: {out:?}");
        }
        rig.finish();
    });
}

// ---- The frame's cost ----

/// The far station's range at which the host's count is nearest `weight` triangles.
#[cfg(target_os = "macos")]
fn range_for(content: &Content, far: &Station, weight: u64) -> f32 {
    let mut field = content.field.clone();
    let (mut low, mut high) = (100.0_f32, 4000.0_f32);
    for _ in 0..24 {
        field.range = (low + high) / 2.0;
        let count = content.cooked.count(&content.placements, &field.view(far));
        if count.expect("a count").triangles < weight {
            low = field.range;
        } else {
            high = field.range;
        }
    }
    field.range
}

/// The frame without the lighting on native Metal, by the method of the milestone 3
/// plan's `scene-500k` as D170's addendum reads it. At each reading, ten seconds of frames
/// submitted back to back, without waiting for one to complete; then, with no pause, sixty,
/// each prepared and recorded while the one before it is on the GPU and submitted when that
/// one has completed. Every frame writes the field's moving rows, each moved since the frame
/// before, so that the frame scatters them as the criterion's does. A frame's GPU time is
/// from its first command buffer's GPU start to its last's GPU end
/// (`MetalDevice::gpu_time`), at 2560 by 1440; its idle interval is the time from its
/// submit to the next frame's less its GPU time. The readings: `away`; `far` at 500,000
/// triangles, the field's own range, and at 1,000,000, 1,500,000 and 2,000,000, only the
/// range moved; and `near`; each on a renderer of its own. The run prints each one's
/// triangles, median, least, ninth decile and greatest, the idle interval's median and
/// greatest, and those of the host's preparation of a frame: its open, its rows' write,
/// `prepare`, the declaration and the record. Where the preparation outlasts the frame, the
/// remainder is idle however the loop is ordered. The band's reading is `far:0:all:0` and
/// `near:0:all:0` below, in the release profile, as D170's second addendum has it; a build
/// with the workspace's crates optimised as their dependencies are (`--config
/// profile.dev.opt-level=3`) is steering.
///
/// A measurement, not a check: it runs where `LACTOSE_GPU_CURVE` names a count of rounds,
/// on native Metal without a validator, and anywhere else says it skipped. Where
/// `LACTOSE_GPU_CURVE_AT` names stations (`far,near`), it reads those alone, at the field's
/// own range. Where `LACTOSE_GPU_CURVE_GAPS` names milliseconds (`1,2,5`), it then reads
/// `far` at the field's own range once for each, with that wait added between a frame's
/// completion and the next one's submit. Where `LACTOSE_GPU_CURVE_LIGHTS` names a count of
/// lights, each renderer is made with the lighting and each frame lit by that many
/// ([`lights_about`]): the whole frame, the binning and the lighting's draw among it. Where
/// `LACTOSE_GPU_CURVE_STILL` is set, no frame after the arrival writes a row: the frame
/// without the scatter of moved rows.
///
/// Where `LACTOSE_GPU_CURVE_READINGS` names readings, a comma list of
/// `station:lights:rows:wait[:fill]`, it reads those alone, in the list's order, each on a
/// renderer of its own, and refuses the four variables above beside it. `station` is `away`,
/// `far` or `near`, at the field's own range. `lights` is `-`, a renderer made without the
/// lighting, or a count, a renderer made with the lighting and each frame lit by that many
/// of [`lights_about`]: `0` is decision 5.2's frame, the lighting pass over an empty grid.
/// `rows` is `all`, every frame a full pass of the field's 50,000 moving rows, or a count
/// from 0 to 50,000, that many rows moved a frame, spread evenly over the moving rows in the
/// field's order and written by an incremental pass, so that no row leaves the scene; `0`
/// writes none. `wait` is whole milliseconds added between a frame's completion and the
/// next one's submit. `fill`, where given, reads the frame in the band's loop ([`filled`]):
/// the GPU kept at work between frames by [`Fillers`], in the ten seconds and in the sixty
/// frames alike, each frame submitted when the one before it has completed and read before
/// the next submit. Its line says the ten seconds' frames were submitted one at a time, and
/// gives the rounds of the filler's dispatch, that dispatch's time at its sizing, the
/// fillers each interval held, as their median, least and greatest, and how many intervals
/// held [`FILL_MOST`], past which the GPU idled. Without it a reading is the
/// committed loop's. The band's reading is `far:0:all:0:fill` and `near:0:all:0:fill` (D170's
/// third addendum).
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_frames_gpu_time_at_each_station_and_weight() {
    use std::time::{Duration, Instant};

    use lactose_rhi_api::{DeviceRequest, HEAP_SLOTS_DEFAULT, SAMPLERS_DEFAULT};
    use lactose_rhi_metal::MetalDevice;

    const TEST: &str = "the_frames_gpu_time_at_each_station_and_weight";
    let Ok(rounds) = std::env::var("LACTOSE_GPU_CURVE") else {
        eprintln!("{TEST}: skipped, a measurement run by name with LACTOSE_GPU_CURVE set");
        return;
    };
    let rounds: usize = rounds.parse().expect("LACTOSE_GPU_CURVE is a count of rounds");
    let listed = |name: &str| std::env::var(name).ok().filter(|list| !list.is_empty());
    let named = |at: &str| ["away", "far", "near"].into_iter().find(|&name| name == at);
    let listed_readings = listed("LACTOSE_GPU_CURVE_READINGS");
    if listed_readings.is_some() {
        for name in [
            "LACTOSE_GPU_CURVE_AT",
            "LACTOSE_GPU_CURVE_GAPS",
            "LACTOSE_GPU_CURVE_LIGHTS",
            "LACTOSE_GPU_CURVE_STILL",
        ] {
            assert!(std::env::var_os(name).is_none(), "{name} beside LACTOSE_GPU_CURVE_READINGS");
        }
    }
    let stations: Option<Vec<&'static str>> = listed("LACTOSE_GPU_CURVE_AT")
        .map(|list| list.split(',').map(|at| named(at).expect("away, far or near")).collect());
    let lit: Option<u32> = listed("LACTOSE_GPU_CURVE_LIGHTS")
        .map(|count| count.parse().expect("LACTOSE_GPU_CURVE_LIGHTS is a count of lights"))
        .filter(|&count| count > 0);
    let still_frames = listed("LACTOSE_GPU_CURVE_STILL").is_some();
    let rows_of = if still_frames { Rows::Some(0) } else { Rows::All };
    let gaps: Vec<u64> = listed("LACTOSE_GPU_CURVE_GAPS").map_or_else(Vec::new, |list| {
        list.split(',').map(|ms| ms.parse().expect("whole milliseconds")).collect()
    });
    // A validator serialises the GPU's work and slows it: such a reading is not the frame's.
    let validated = ["MTL_DEBUG_LAYER", "MTL_SHADER_VALIDATION"]
        .iter()
        .any(|name| std::env::var(name).is_ok_and(|value| value != "0"));
    assert!(super::on_metal() && !validated, "{TEST} reads native Metal with no validator");
    let sink = Arc::new(Kept::default());
    let request = DeviceRequest {
        adapter: None,
        surface: None,
        heap_slots: HEAP_SLOTS_DEFAULT,
        samplers: SAMPLERS_DEFAULT,
        pipeline_cache: Vec::new(),
        messages: Arc::clone(&sink) as _,
    };
    let metal = Arc::new(MetalDevice::new(request).expect("a Metal device"));
    let device: Arc<dyn Device> = Arc::clone(&metal) as _;
    let executor = executor(2);
    let content = Arc::new(Content::new(Field::field_500k()));
    let field = &content.field;
    let far = field.stations.iter().find(|s| s.name == "far").expect("far").clone();
    let own = field.range;
    // The 500,000 weight is the field's own range; `away` draws nothing at it.
    let weight_of = |name: &str| if name == "away" { 0 } else { 500_000 };
    let reading = |name, weight, range, gap| Reading {
        name,
        weight,
        range,
        gap,
        lit,
        rows: rows_of,
        fill: false,
    };
    let mut readings: Vec<Reading> = Vec::new();
    if let Some(list) = listed_readings {
        for item in list.split(',') {
            let fields: Vec<&str> = item.split(':').collect();
            let (station, lights, rows, wait, fill) = match fields[..] {
                [station, lights, rows, wait] => (station, lights, rows, wait, false),
                [station, lights, rows, wait, "fill"] => (station, lights, rows, wait, true),
                _ => panic!("{item}: a reading is station:lights:rows:wait[:fill]"),
            };
            let name = named(station).expect("away, far or near");
            let lit = (lights != "-").then(|| lights.parse().expect("- or a count of lights"));
            let rows = if rows == "all" {
                Rows::All
            } else {
                let count: usize = rows.parse().expect("all or a count of rows");
                assert!(count <= field.moving as usize, "{item}: at most the moving rows");
                Rows::Some(count)
            };
            let gap = Duration::from_millis(wait.parse().expect("whole milliseconds"));
            let weight = weight_of(name);
            readings.push(Reading { name, weight, range: own, gap, lit, rows, fill });
        }
    } else if let Some(stations) = stations {
        readings.extend(
            stations.into_iter().map(|name| reading(name, weight_of(name), own, Duration::ZERO)),
        );
    } else {
        readings.push(reading("away", 0, own, Duration::ZERO));
        for weight in [500_000, 1_000_000, 1_500_000, 2_000_000] {
            let range = if weight == 500_000 { own } else { range_for(&content, &far, weight) };
            readings.push(reading("far", weight, range, Duration::ZERO));
        }
        readings.push(reading("near", 500_000, own, Duration::ZERO));
    }
    readings
        .extend(gaps.into_iter().map(|ms| reading("far", 500_000, own, Duration::from_millis(ms))));
    let sets = Arc::new(moving_sets(&content));
    let filler = readings.iter().any(|reading| reading.fill).then(|| filler_pipeline(&*device));
    for round in 0..rounds {
        for &Reading { name, weight, range, gap, lit, rows: moving, fill } in &readings {
            let (content, device, far) = (Arc::clone(&content), Arc::clone(&device), far.clone());
            let held = Arc::clone(&sets);
            // Each phase a job of its own, within `in_job`'s bound.
            let (mut rig, pose) = in_job(&executor, move |ctx| {
                let field = &content.field;
                let at = field.stations.iter().find(|s| s.name == name).expect("a station");
                let mut ranged = field.clone();
                ranged.range = range;
                // `away` draws nothing: its capacities are `far`'s at the same range.
                let needed = content.needed(&[ranged.view(at), ranged.view(&far)]);
                let statics = field.instances - field.moving;
                let rows = held[0].len() as u32;
                let pose = Pose::of(at);
                let lights = lit.map(|lit| lights_about(pose.pivot, lit));
                let mut rig = Rig::made(&device, &content, statics, rows, needed, lights);
                rig.range = range;
                rig.pass(&held[0], &[]);
                rig.arrive(ctx, &content.assets(true), pose);
                (rig, pose)
            });
            let (held, metal) = (Arc::clone(&sets), Arc::clone(&metal));
            in_job(&executor, move |ctx| {
                let device = Arc::clone(rig.device());
                // The next frame opened, its moved rows written, prepared and recorded.
                let all = held[0].len();
                let moved = |rig: &mut Rig, ctx: &mut JobContext<'_>| {
                    let set = &held[(rig.tick % 2) as usize];
                    match moving {
                        Rows::All => rig.pass(set, &[]),
                        Rows::Some(0) => {}
                        Rows::Some(count) => {
                            let spread: Vec<InstanceRow> =
                                (0..count).map(|k| set[k * all / count]).collect();
                            rig.part(&spread);
                        }
                    }
                    rig.record(ctx, false).0
                };
                let mut fillers =
                    filler.filter(|_| fill).map(|pipeline| Fillers::start(&metal, pipeline));
                let serial = if let Some(fillers) = &mut fillers {
                    let pace = Pace { warm: Duration::from_secs(10), frames: 60, gap };
                    filled(&mut rig, ctx, fillers, pace, &moved, &sent(pose))
                } else {
                    let started = Instant::now();
                    let mut warmed = 0;
                    let mut last = None;
                    while started.elapsed() < Duration::from_secs(10) {
                        let recorded = moved(&mut rig, ctx);
                        last = Some(rig.send(recorded, pose).0);
                        warmed += 1;
                    }
                    let mut waited = last.expect("a frame");
                    let mut recorded = moved(&mut rig, ctx);
                    let mut frames = Vec::new();
                    let mut submits = Vec::new();
                    let mut prepared = Vec::new();
                    // Sixty frames and a sixty-first, whose submit closes the sixtieth's
                    // interval.
                    for sent in 0..=60 {
                        assert!(device.wait_timeline(waited, PATIENCE).expect("a wait"), "a frame");
                        let completed = Instant::now();
                        while completed.elapsed() < gap {
                            core::hint::spin_loop();
                        }
                        let (point, _) = rig.send(recorded, pose);
                        submits.push(Instant::now());
                        frames.push(rig.graph.last_frame_points().to_vec());
                        waited = point;
                        if sent == 60 {
                            break;
                        }
                        let began = Instant::now();
                        recorded = moved(&mut rig, ctx);
                        prepared.push(began.elapsed().as_secs_f64() * 1e3);
                    }
                    assert!(device.wait_timeline(waited, PATIENCE).expect("a wait"), "a frame");
                    frames.pop();
                    // Read once every frame has ended, so that none is refused as pending.
                    let times: Vec<Option<f64>> = frames
                        .iter()
                        .map(|points| {
                            let time = metal.gpu_time(points).expect("a reading");
                            time.map(|time| time.as_secs_f64() * 1e3)
                        })
                        .collect();
                    let idle = idle_intervals(&times, &submits);
                    let untimed = times.iter().filter(|time| time.is_none()).count();
                    let times = times.into_iter().flatten().collect();
                    Serial { warmed, times, untimed, idle, prepared, held: Vec::new() }
                };
                let Serial { warmed, mut times, untimed, mut idle, mut prepared, mut held } =
                    serial;
                assert_eq!(untimed, 0, "no frame overlaps another");
                // The filled loop's clause of the line, and its thread ended.
                let (submitted, fillers) = match fillers {
                    Some(fillers) => {
                        held.sort_unstable();
                        let bounded = held.iter().filter(|&&count| count == FILL_MOST).count();
                        let clause = format!(
                            "; fillers of {} rounds, {:.3} ms a dispatch at their sizing, each \
                             interval held median {}, least {}, greatest {}, {bounded} at the \
                             bound of {FILL_MOST}",
                            fillers.rounds,
                            fillers.sized,
                            held[(held.len() - 1).div_ceil(2)],
                            held[0],
                            held[held.len() - 1],
                        );
                        fillers.end();
                        ("one at a time", clause)
                    }
                    None => ("back to back", String::new()),
                };
                let read = rig.frame(ctx, pose, true).expect("a read");
                rig.open();
                let overflowed = rig.renderer.scene_stats().overflow_frames;
                assert_eq!(overflowed, 0, "{name} at {weight} is within its capacities");
                let triangles: u64 = read.counts.reserved.iter().map(|&t| u64::from(t)).sum();
                times.sort_by(f64::total_cmp);
                idle.sort_by(f64::total_cmp);
                prepared.sort_by(f64::total_cmp);
                let at = |values: &[f64], q: f64| {
                    values[((values.len() - 1) as f64 * q).round() as usize]
                };
                let lighting =
                    lit.map_or("without the lighting".to_owned(), |n| format!("lit by {n}"));
                let (count, written) = match moving {
                    Rows::All => (all, "by a full pass"),
                    Rows::Some(0) => (0, "none written"),
                    Rows::Some(count) => (count, "by an incremental pass"),
                };
                eprintln!(
                    "round {round}, {name} at {weight}, {} ms added, {lighting}: range {range:.1} m, \
                     {triangles} triangles of {} instances, {count} rows moved a frame, \
                     {written}; {warmed} frames {submitted} in 10 s; 60 serial: median {:.3} \
                     ms, least {:.3}, p90 {:.3}, greatest {:.3}; idle interval median {:.3} ms, \
                     greatest {:.3}; preparation median {:.3} ms, greatest {:.3}{fillers}",
                    gap.as_millis(),
                    read.counts.instances,
                    at(&times, 0.5),
                    at(&times, 0.0),
                    at(&times, 0.9),
                    at(&times, 1.0),
                    at(&idle, 0.5),
                    at(&idle, 1.0),
                    at(&prepared, 0.5),
                    at(&prepared, 1.0),
                );
                rig.renderer.prepare().expect("the frame prepares");
                rig.renderer.torn();
                rig.finish();
            });
        }
    }
    if let Some(pipeline) = filler {
        device.destroy_compute_pipeline(pipeline).expect("a destroy");
    }
    executor.shutdown();
    drop(content);
    drop(device);
    assert_eq!(Arc::strong_count(&metal), 1, "the test holds the device's last reference");
    drop(metal);
    let texts = sink.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(texts.is_empty(), "the driver spoke: {texts:?}");
    eprintln!("{TEST}: passed");
}

/// No filler overlaps a frame of the band's loop on native Metal (decision 5.17 of the
/// milestone 3 plan, verification row 266): over 36 frames of [`filled`] at `far`, the band's
/// frame with the field's 50,000 moving rows moved every frame, every interval held a filler
/// and every frame read a time before the next submit. `MetalDevice::gpu_time` gives none for
/// a frame whose interval another submit's overlaps, and refuses a read while any submit is
/// pending, so no filler is in flight at the next submit. `cargo xtask gpu` runs it again
/// under API validation alone (`METAL_API_ALONE`): shader validation runs the GPU's work one
/// submit at a time, under which no filler could overlap a frame. It holds that the fillers
/// keep clear of the frames, not that they keep the GPU at work: no filler is timed inside the
/// loop, and only the sizing's figure is held to a floor. Nor can it fail where a filler's
/// wait for the frame is dropped: on the M1 the graphics queue's order ran such a filler after
/// the frame, an order Metal does not promise, and the wait's own proof is a filler on the
/// compute queue without it, which fails this test. Anywhere but native Metal it says it
/// skipped.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn no_filler_overlaps_a_frame_of_the_filled_loop() {
    use std::time::Duration;

    use lactose_rhi_api::{DeviceRequest, HEAP_SLOTS_DEFAULT, SAMPLERS_DEFAULT};
    use lactose_rhi_metal::MetalDevice;

    const TEST: &str = "no_filler_overlaps_a_frame_of_the_filled_loop";
    if !super::on_metal() {
        eprintln!("{TEST}: skipped, the filled loop is native Metal's");
        return;
    }
    let sink = Arc::new(Kept::default());
    let request = DeviceRequest {
        adapter: std::env::var("LACTOSE_GPU_ADAPTER").ok(),
        surface: None,
        heap_slots: HEAP_SLOTS_DEFAULT,
        samplers: SAMPLERS_DEFAULT,
        pipeline_cache: Vec::new(),
        messages: Arc::clone(&sink) as _,
    };
    let metal = Arc::new(MetalDevice::new(request).expect("a Metal device"));
    let device: Arc<dyn Device> = Arc::clone(&metal) as _;
    let executor = executor(2);
    let content = Arc::new(Content::new(the_field(&*device)));
    let sets = Arc::new(moving_sets(&content));
    let pipeline = filler_pipeline(&*device);
    let (made, held) = (Arc::clone(&device), Arc::clone(&sets));
    // The arrival and the loop each a job of its own, within `in_job`'s bound.
    let (mut rig, pose) = in_job(&executor, move |ctx| {
        let field = &content.field;
        let far = field.stations.iter().find(|s| s.name == "far").expect("far");
        let pose = Pose::of(far);
        let needed = content.needed(&[field.view(far)]);
        let statics = field.instances - field.moving;
        let lights = Some(lights_about(pose.pivot, 0));
        let rows = held[0].len() as u32;
        let mut rig = Rig::made(&made, &content, statics, rows, needed, lights);
        rig.pass(&held[0], &[]);
        rig.arrive(ctx, &content.assets(true), pose);
        (rig, pose)
    });
    let held = Arc::clone(&metal);
    in_job(&executor, move |ctx| {
        let mut fillers = Fillers::start(&held, pipeline);
        let moved = |rig: &mut Rig, ctx: &mut JobContext<'_>| {
            rig.pass(&sets[(rig.tick % 2) as usize], &[]);
            rig.record(ctx, false).0
        };
        let pace = Pace { warm: Duration::ZERO, frames: 36, gap: Duration::ZERO };
        let read = filled(&mut rig, ctx, &mut fillers, pace, &moved, &sent(pose));
        eprintln!(
            "{} frames read, from {:.3} to {:.3} ms; fillers of {} rounds, {:.3} ms a dispatch at \
             their sizing, {} in all, from {} to {} an interval, {} intervals at the bound of {}",
            read.times.len(),
            read.times.iter().copied().fold(f64::INFINITY, f64::min),
            read.times.iter().copied().fold(0.0, f64::max),
            fillers.rounds,
            fillers.sized,
            read.held.iter().sum::<u32>(),
            read.held.iter().min().expect("an interval"),
            read.held.iter().max().expect("an interval"),
            read.held.iter().filter(|&&count| count == FILL_MOST).count(),
            FILL_MOST,
        );
        assert_eq!((read.times.len(), read.untimed), (36, 0), "every frame read a time");
        assert!(read.held.iter().all(|&count| count > 0), "fillers ran in every interval");
        fillers.end();
        rig.finish();
    });
    device.destroy_compute_pipeline(pipeline).expect("a destroy");
    executor.shutdown();
    drop(device);
    assert_eq!(Arc::strong_count(&metal), 1, "the test holds the device's last reference");
    drop(metal);
    let texts = sink.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(texts.is_empty(), "the layer or the driver spoke: {texts:?}");
    eprintln!("{TEST}: passed");
}

/// One reading of [`the_frames_gpu_time_at_each_station_and_weight`]: the station, its
/// weight and range, the wait added before each submit, the lights where the renderer is
/// made with the lighting, the rows moved a frame, and whether the loop is [`filled`].
#[cfg(target_os = "macos")]
#[derive(Clone, Copy)]
struct Reading {
    name: &'static str,
    weight: u64,
    range: f32,
    gap: std::time::Duration,
    lit: Option<u32>,
    rows: Rows,
    fill: bool,
}

/// The rows a reading's frames move: every moving row by a full pass, or that many by an
/// incremental pass, none where it is zero.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy)]
enum Rows {
    All,
    Some(usize),
}
