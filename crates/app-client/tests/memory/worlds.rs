//! The three worlds, each the whole of a measured process: what each loads, in what order,
//! and what is particular to it.

use std::path::Path;

use game_sim::walk::WALKERS as CROWD;
use lactose_app::StreamRefusal;
use lactose_app_client::{BOOM, ClientScene, INSTANCES, Play};
use lactose_asset_api::{AssetCatalog, AssetId, Readiness};
use lactose_core::{ErrorKind, StableKey};
use lactose_ecs::RegionId;
use lactose_physics_api::Transform;
use lactose_present_api::{CameraRig, MeshInstance};
use lactose_renderer::{Pipeline, RegionStatus, SceneDesc};
use lactose_scene_gen::{Field, MESHES, Walkers};

use crate::stepped::{At, Call, Run, Setup};
use crate::support::lock;
use crate::timing::{micros, short};

/// The pack every world mounts, below its directory.
pub const SCENE_PACK: &str = "scene.pack";
/// The ID of every asset of the packs, one a line.
pub const ASSETS: &str = "assets";
/// The walkers' simulation assets, and the later pack `streaming` publishes a mesh again with.
pub const BESIDE_PACK: &str = "beside.pack";

/// The frames drawn between the last move and the reading named for the end.
const LAST_FRAMES: u32 = 60;

/// The frames the crowd walks before the reading with all sixteen regions.
const WALKED_FRAMES: u32 = 240;
const WALKED_FRAMES_SHORT: u32 = 60;

fn assets(dir: &Path) -> Vec<AssetId> {
    let listed = std::fs::read_to_string(dir.join(ASSETS)).expect("the packs' assets");
    listed.lines().map(|id| AssetId::from_bits(id.parse().expect("an ID"))).collect()
}

/// The mesh the migrant alone draws.
pub fn migrant_mesh() -> AssetId {
    AssetId::from_name(&format!("field/mesh-{:02}.mesh", MESHES - 1))
}

/// A field's scene, generous: every static instance of the whole field and every moving one
/// has a slot, and each other pool holds the field's 64 meshes, their materials and what its
/// frames draw several times over, so that nothing is refused and no peak is a capacity's.
/// The terrain is the client's own; no field has any.
fn generous(field: &Field) -> ClientScene<'static> {
    let mut triangles = [0; Pipeline::COUNT];
    // The pipelines without a skin, which are a field's.
    triangles[..Pipeline::SKINNED as usize].fill(1 << 19);
    ClientScene {
        instances: field.moving + INSTANCES,
        capacities: SceneDesc {
            static_instances: field.instances - field.moving,
            mesh_records: 1 << 10,
            clusters: 1 << 14,
            vertices: 1 << 20,
            index_bytes: 1 << 22,
            skin_vertices: 0,
            materials: 1 << 8,
            entries: 1 << 17,
            triangles,
            skinned_vertices: 0,
            palette_bones: 0,
            ..ClientScene::PACKS.capacities
        },
        ..ClientScene::PACKS
    }
}

/// `field-500k`: the player joins four cells from the field's middle and walks a closed square
/// of sixteen region borders, every ring of it inside the field. A short run crosses one.
pub fn field_500k(dir: &Path) {
    let mut run = Run::new(Setup {
        name: "field-500k",
        packs: vec![dir.join(SCENE_PACK)],
        assets: assets(dir),
        play: Play::over_packs,
        pinned: (0, 0),
        join: (-2, -2),
        scene: generous(&Field::field_500k()),
        characters: false,
    });
    run.read("one region");
    run.join();
    run.read("ring full");
    let square = (-1..=2)
        .map(|x| (x, -2))
        .chain((-1..=2).map(|z| (2, z)))
        .chain((-2..=1).rev().map(|x| (x, 2)))
        .chain((-2..=1).rev().map(|z| (-2, z)));
    for at in square.take(if short() { 1 } else { 16 }) {
        run.cross(at);
        run.read(&format!("({}, {})", at.0, at.1));
    }
    run.steps(LAST_FRAMES);
    run.read("end");

    // The counts of a walk of cells under the radii, worked out before the first run.
    let expected = &run.expected;
    let walked = (expected.admissions, expected.again, expected.releases, expected.loaded.len());
    let counted = if short() { (30, 0, 0, 30) } else { (102, 21, 69, 33) };
    assert_eq!(walked, counted, "admissions, of a region held before, releases, loaded");
    if !short() {
        assert_eq!((expected.ever.len(), expected.let_go()), (81, 48), "ever loaded, let go");
    }
    run.camera([0, 0, 0], BOOM);
    run.report();
    run.stop();
}

/// `walkers`: the crowd on its terrain, drawn from the walk's rig.
pub fn walkers(dir: &Path) {
    let mut run = Run::new(Setup {
        name: "walkers",
        packs: vec![dir.join(SCENE_PACK), dir.join(BESIDE_PACK)],
        assets: assets(dir),
        play: Play::walk,
        pinned: (0, 0),
        join: (0, 0),
        scene: ClientScene::PACKS,
        characters: true,
    });
    let region = run.expected.region((0, 0));
    assert_eq!(region, RegionId(Walkers::region()), "the walkers' own region");
    run.read("one region");
    assert_eq!(run.drawn().0, 1, "the region's own tile");
    run.join();
    run.settle();
    run.steps(if short() { WALKED_FRAMES_SHORT } else { WALKED_FRAMES });
    run.read("all sixteen");
    let (tiles, characters) = run.drawn();
    let regions = run.expected.loaded.len() as u64;
    assert_eq!((tiles, regions), (16, 16), "the terrain under every region");
    let characters = characters.expect("a scene with characters");
    let drawn = (characters.posed.posed, characters.handed.handed, characters.exhausted);
    assert_eq!(drawn, (CROWD, CROWD, 0), "the whole crowd is posed and skinned");
    run.steps(LAST_FRAMES);
    run.read("end");

    let world = run.shown().server().simulation().world();
    let mut rigs = world
        .entities_in(region)
        .filter_map(|key| Some((*world.get::<Transform>(key)?, *world.get::<CameraRig>(key)?)));
    let (transform, rig) = rigs.next().expect("the walk's rig");
    let pivot = rig.pivot_of(&transform);
    drop(rigs);
    run.camera([pivot.x.to_f64(), pivot.y.to_f64(), pivot.z.to_f64()], rig.boom.to_f64());
    run.event("walkers", characters.handed.handed);
    run.report();
    run.stop();
}

/// The migrant's regions in `streaming`: where it is cooked, and where it goes.
const HOME: At = (-3, -4);
const DESTINATION: At = (-2, -4);

/// `streaming`: one border crossed, then the migrant into a region whose set does not name its
/// mesh, which widens, and is released and admitted again. After the last reading, and in none
/// of its figures, that mesh is published again, with the destination's table a poll late.
pub fn streaming(dir: &Path) {
    let mut run = Run::new(Setup {
        name: "streaming",
        packs: vec![dir.join(SCENE_PACK)],
        assets: assets(dir),
        play: Play::over_packs,
        pinned: (0, 0),
        join: (-2, -2),
        scene: generous(&Field::streaming()),
        characters: false,
    });
    run.read("one region");
    run.join();
    run.read("ring full");
    run.cross((-1, -2));
    run.read("crossed");
    migrate(&mut run);
    run.read("readmitted");
    readmission(&run);
    run.camera([0, 0, 0], BOOM);
    run.report();
    later_table(&mut run, dir);
    run.stop();
}

/// Moves the migrant's row between two steps, and watches its destination from there.
fn migrate(run: &mut Run) {
    let (home, destination) = (run.expected.region(HOME), run.expected.region(DESTINATION));
    let world = run.shown_mut().server_mut().simulation_mut().world_mut();
    let named = |key: StableKey| world.get::<MeshInstance>(key).map(|drawn| drawn.mesh.id());
    let migrants: Vec<_> =
        world.entities_in(home).filter(|&key| named(key) == Some(migrant_mesh())).collect();
    let [migrant] = migrants[..] else { panic!("one row of the migrant's mesh: {migrants:?}") };
    world.move_to_region(migrant, destination).unwrap();
    run.expected.readmitted += 1;
    let mut seen = lock(&run.seen);
    seen.watched = vec![destination];
    seen.history.clear();
}

/// Whether every static instance of the region is drawn in the frame `status` was read after.
fn whole(status: &Option<RegionStatus>) -> bool {
    status.is_some_and(|status| status.pending == 0)
}

/// Prints what the widened region's readmission cost, as the driver counts it and as the
/// scene was asked.
fn readmission(run: &Run) {
    let destination = run.expected.region(DESTINATION);
    let stream = run.stream();
    let seen = lock(&run.seen);
    let of_it: Vec<_> = seen
        .calls
        .iter()
        .filter(|call| match call {
            Call::Admit { region, .. } | Call::Release { region, .. } => *region == destination,
        })
        .collect();
    let [
        Call::Admit { bytes: first, .. },
        Call::Release { frame: released, .. },
        Call::Admit { frame, bytes, .. },
    ] = of_it[..]
    else {
        panic!("admitted, released and admitted again: {of_it:?}");
    };
    assert_eq!(released, frame, "released and admitted again before one frame");
    assert_eq!((stream.readmitted, stream.readmitted_bytes), (1, *bytes));
    assert_eq!(stream.widened, 1);
    run.event("readmission.readmitted", stream.readmitted);
    run.event("readmission.readmitted_bytes", stream.readmitted_bytes);
    run.event("readmission.first_admission_bytes", first);
    run.event("readmission.admitted_bytes", stream.admitted_bytes);
    // The frames are counted from the move.
    let moved = seen.frames - seen.history.len() as u64;
    let turn = (frame - moved) as usize;
    let (before, after) = seen.history.split_at(turn);
    assert!(before.iter().all(|frame| whole(&frame[0])), "drawn until its set has widened");
    let undrawn = after.iter().take_while(|frame| !whole(&frame[0])).count();
    assert!(after[undrawn..].iter().all(|frame| whole(&frame[0])));
    run.event("readmission.frames_from_the_move_to_the_turn", turn);
    run.event("readmission.frames_undrawn", undrawn);
    run.event("readmission.frames_from_the_move_to_none_pending", turn + undrawn + 1);
    run.event("turn_longest_us", micros(stream.turn_longest));
}

/// Publishes the migrant's mesh at another version. The two regions that name it take their
/// later tables a poll apart, so the first is held back at its older table until both move in
/// one turn; its instances are drawn in every frame until that turn.
fn later_table(run: &mut Run, dir: &Path) {
    let (home, destination) = (run.expected.region(HOME), run.expected.region(DESTINATION));
    let mesh = migrant_mesh();
    let Readiness::Ready(old) = run.store.newest(mesh) else { panic!("two regions hold it") };
    let old = old.version();
    let world = run.shown().server().simulation().world();
    let table = |region| world.region_assets(region).expect("loaded with its assets").table();
    let set = run.shown().server().baseline(destination).expect("loaded").assets();
    let own = set.iter().find(|&id| table(home).get(id).is_none());
    let own = own.expect("an asset the destination's table alone of the two holds");
    run.late.hold_back(own, mesh, old);
    let before = {
        let mut seen = lock(&run.seen);
        seen.watched = vec![home, destination];
        seen.history.clear();
        (seen.calls.len(), seen.frames)
    };
    run.expected.readmitted += 2;
    run.mount(dir.join(BESIDE_PACK));
    run.settle();
    assert_eq!(run.late.held_back(), 1, "one table came late");
    let held_back = StreamRefusal::Scene { region: home, kind: ErrorKind::VersionMismatch };
    assert_eq!(run.refusals, [held_back], "the first is held back, and said once");
    let seen = lock(&run.seen);
    let calls = &seen.calls[before.0..];
    let [
        Call::Release { frame: turn, .. },
        Call::Release { .. },
        Call::Admit { .. },
        Call::Admit { .. },
    ] = calls
    else {
        panic!("both released, then both admitted: {calls:?}");
    };
    let one_turn = |call: &Call| match call {
        Call::Admit { frame, .. } | Call::Release { frame, .. } => frame == turn,
    };
    assert!(calls.iter().all(one_turn), "in one turn: {calls:?}");
    let turn = (turn - before.1) as usize;
    let (held, after) = seen.history.split_at(turn);
    let drawn = held.iter().filter(|frame| frame.iter().all(whole)).count();
    assert_eq!(drawn, held.len(), "drawn in every frame it is held back");
    let undrawn = after.iter().take_while(|frame| !frame.iter().all(whole)).count();
    run.event("held_back.frames_until_the_turn", held.len());
    run.event("held_back.frames_drawn_until_the_turn", drawn);
    run.event("held_back.frames_undrawn_after_the_turn", undrawn);
}
