//! A run over cooked packs on `lactose-rhi-null`: the world, the game, the scene and the frames
//! of `--packs DIR --region ID` ([`Play::over_packs`], [`ClientScene::PACKS`]), over scenes of
//! `tools/scene-gen` cooked in memory, mounted in a store with the client's loaders. The regions
//! about the player reach the renderer with their blocks and the terrain with their tiles, and
//! leave both; the G-buffer's passes draw them; a frame's end reaches the terrain as it reaches
//! the renderer; and the lights of a world reach the device in their keys' order.
//!
//! Null runs no shader and draws nothing, but it copies buffers, so the static lines an arrival
//! brings are on the device, and the fixed-frame mode's reference is rasterised from them here
//! as it is on a device. What it is compared with is a device's alone (`README.md`, "What proves
//! it").

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use game_sim::Orbit;
use lactose_app::{
    CookedWorld, Draw, Game, Region, RegionScene, RenderSide, TargetIndex, WorldConfig,
    start_executor,
};
use lactose_app_client::reference::cull::Culled;
use lactose_app_client::reference::{Expected, scene};
use lactose_app_client::{
    ClientRender, ClientScene, FIXED_EXTENT, FIXED_FRACTION, LastFrame, PACKS_GAME, Play,
    RegionLines, StreamedFrame,
};
use lactose_core::{ErrorKind, PlayerId, Result, StableKey};
use lactose_ecs::{RegionId, World};
use lactose_input_host::LatestSample;
use lactose_math::{Quat, Scalar, Vec3};
use lactose_physics_api::Transform;
use lactose_present_api::{Light, RenderTransform};
use lactose_renderer::{LightHeader, LightRecord, LightStats, PlacedLight};
use lactose_rhi_api::{Device, Extent};
use lactose_scene_gen::{Source, sources};
use lactose_sim::{SessionApplier, SessionEvent};
use lactose_task::Executor;
use lactose_terrain::{HeightSource, Terrain, TerrainPool, TileStatus};

use crate::null::{E1, Run, Setup, workers};
use crate::scene_turns::{cooked_scene, directory};
use crate::support::{
    SCENE_LEAST, Watch, WatchedDevice, Work, bounded, lock, null_device, null_shaders,
};

// ---- The content ----

/// Two regions with both a block and a tile, which no scene of `tools/scene-gen` has: `reduced`
/// with a second region beside its own, at (1, 0), an instance of the first mesh in it, and
/// ground a few metres under them both.
pub fn ground() -> Vec<Source> {
    let mut files = sources("reduced").unwrap();
    let source = files.iter_mut().find(|file| file.path == "reduced.scene").unwrap();
    let mut text = String::from_utf8(core::mem::take(&mut source.bytes)).unwrap();
    for (old, new) in [
        (
            r#""spawnable":[]}]"#,
            r#""spawnable":[]},{"guid":"72656475636564000000000000000003","cell":[1,0],"seed":2,"spawnable":[]}]"#,
        ),
        (
            r#""placements":["#,
            r#""terrain":{"heights":"ground.heightfield"},"placements":[{"mesh":0,"translation":[130,0,2],"rotation":[0,0,0,1],"scale":1},"#,
        ),
    ] {
        assert_eq!(text.matches(old).count(), 1, "{old}");
        text = text.replace(old, new);
    }
    source.bytes = text.into_bytes();
    let extent = [256, 128];
    let samples = (0..=extent[1]).flat_map(|_| 0..=extent[0]);
    let samples = samples.map(|x: u32| -6.0 + (x % 8) as f32 * 0.125).collect();
    let heights = HeightSource::new([0, 0], extent, samples).unwrap();
    files.push(Source { path: "ground.heightfield".to_owned(), bytes: heights.encode() });
    files
}

/// The region of `cooked` at `cell`.
pub fn region_at(cooked: &CookedWorld, cell: [i32; 2]) -> RegionId {
    let mut entries = cooked.layout.entries().iter();
    let entry = entries.find(|entry| [entry.x, entry.y] == cell).expect("a region at the cell");
    RegionId(entry.region)
}

/// A run over the packs of `sources`, joined at `cell`, with its work noted: over
/// [`ClientScene::PACKS`] where `setup` gives no scene.
fn over(name: &str, sources: Vec<Source>, cell: [i32; 2], setup: Setup) -> (Run, RegionId) {
    let executor = start_executor(workers()).expect("an executor");
    let (cooked, _io) = cooked_scene(&executor, sources, &directory(name));
    let region = region_at(&cooked, cell);
    let play = Play::over_packs(cooked, region).expect("the layout names the region");
    let scene = setup.scene.or(Some(ClientScene::PACKS));
    let setup = Setup { scene, note: true, ..setup };
    (Run::over(SCENE_LEAST, executor, play, setup), region)
}

/// Steps `run` until the scene has admitted `regions` regions, within a bound only a broken rule
/// reaches.
fn until_admitted(run: &mut Run, extent: Extent, regions: u64) {
    for _ in 0..5_000 {
        if run.shown().server().stream().admitted >= regions {
            return;
        }
        run.settled(Some(extent));
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("{regions} regions admitted: {:?}", run.shown().server().stream());
}

fn nothing_said(run: &Run) {
    assert_eq!(run.said.count.load(Ordering::Relaxed), 0, "{:?}", lock(&run.said.texts));
    assert_eq!(*lock(&run.watch.refusals), Vec::<String>::new());
}

// ---- The regions ----

/// Each region of `render` and of its terrain: the bytes the renderer has to carry, and the
/// tile's status.
pub fn held(render: &ClientRender) -> Vec<(RegionId, u64, Option<TileStatus>)> {
    let terrain = render.renderer().feature::<Terrain>().expect("the terrain is registered");
    let regions = render.renderer().regions();
    regions.map(|(region, status)| (region, status.pending, terrain.region(region))).collect()
}

/// The staging slots of the terrain a later write must still wait for.
fn staging(render: &ClientRender) -> u64 {
    let terrain = render.renderer().feature::<Terrain>().expect("the terrain is registered");
    terrain.memory().pools[TerrainPool::Staging.index()].used
}

/// The tiles' ranges the noted submits copied into the terrain's buffer, two a tile, its samples
/// and its entry, without the empty table's one.
fn tiles_copied(watch: &Watch) -> usize {
    let work = lock(&watch.work);
    let copies = work.iter().flatten().filter_map(|work| match work {
        Work::Copy(to, ranges) if to == "terrain tiles" => Some(*ranges),
        _ => None,
    });
    (copies.sum::<usize>() - 1) / 2
}

/// Over `terrain`, joined at (0, 0), all sixteen regions within the streaming radius of the
/// player are admitted, each held by the renderer and by the terrain with nothing to come of
/// either: four staging slots carry sixteen tiles because each frame's point reaches the terrain
/// and frees them, and they are free at the end. The last frame's G-buffer pass draws the
/// terrain, and its lighting pass follows it, over no light.
#[test]
fn the_regions_about_the_player_are_drawn_with_their_tiles() {
    let sources = sources("terrain").unwrap();
    let (mut run, _) = over("packs_terrain", sources, [0, 0], Setup::default());
    until_admitted(&mut run, E1, 16);
    for _ in 0..16 {
        assert_eq!(run.settled(Some(E1)), "drawn");
    }
    let stream = run.shown().server().stream();
    assert_eq!((stream.admitted, stream.refused_scene), (16, 0), "{stream:?}");
    nothing_said(&run);
    let watch = Arc::clone(&run.watch);
    run.stop_with(|render| {
        let held = held(render);
        assert_eq!(held.len(), 16);
        for (region, pending, tile) in held {
            assert_eq!(pending, 0, "{region:?}");
            let tile = tile.unwrap_or_else(|| panic!("{region:?} has a tile"));
            assert_eq!(tile.pending, 0, "{region:?}'s tile");
        }
        assert_eq!(staging(render), 0, "every staging slot is free");
        let given = render.light_stats().expect("a frame with a scene is handed its lights");
        assert_eq!(given, LightStats { given: 0, lit: 0, unlit: 0, dropped: 0 });
    });
    assert_eq!(tiles_copied(&watch), 16);
    let work = lock(&watch.work).last().cloned().expect("a submit");
    println!("the last frame: {work:?}");
    let at = |what: &Work| work.iter().position(|work| work == what);
    let pass = |label: &str| Work::Pass(label.to_owned());
    let draw = |label: &str| Work::Draw(label.to_owned());
    let geometry = at(&pass("cheddar::geometry")).expect("the G-buffer's pass");
    let terrain = at(&draw("terrain")).expect("the terrain's draw");
    let lighting = at(&draw("cheddar::lighting")).expect("the lighting's draw");
    assert!(geometry < terrain && terrain < lighting, "{work:?}");
    let between = &work[geometry + 1..terrain];
    assert!(!between.iter().any(|work| matches!(work, Work::Pass(_))), "in the one pass: {work:?}");
}

/// Over two regions with a block and a tile each, frames whose submit is refused while the tiles
/// arrive: each is torn, for the renderer and for the terrain, so what its copy was to carry is
/// owed again, and the terrain counts no tile as carried that no submit copied.
#[test]
fn a_torn_frame_s_tiles_are_carried_again() {
    let (mut run, _) = over("packs_torn", ground(), [0, 0], Setup::default());
    assert_eq!(run.settled(Some(E1)), "drawn", "the frame that carries the empty table");
    run.watch.refuse_frames.store(true, Ordering::Release);
    until_admitted(&mut run, E1, 2);
    for _ in 0..3 {
        assert_eq!(run.settled(Some(E1)), "torn");
    }
    run.watch.refuse_frames.store(false, Ordering::Release);
    for _ in 0..4 {
        assert_eq!(run.settled(Some(E1)), "drawn");
    }
    nothing_said(&run);
    let watch = Arc::clone(&run.watch);
    run.stop_with(|render| {
        assert_eq!(held(render).len(), 2);
        assert!(held(render).iter().all(|(_, pending, tile)| {
            *pending == 0 && tile.is_some_and(|tile| tile.pending == 0)
        }));
        assert_eq!(staging(render), 0, "every staging slot is free");
    });
    assert_eq!(tiles_copied(&watch), 2, "each tile by a submit the device took");
}

/// Over `terrain`, its sixteen tiles admitted behind torn frames, four of them staged, and the
/// GPU held behind every submit from the second frame on. The frame that carries the second
/// four is the last that copies: the frame after it is drawn, in the renderer's other region,
/// and carries none, since each staging slot waits for the point of the frame that read it; and
/// the third waits, since the region it would take is the first's. Let go, the rest arrive.
#[test]
fn a_staging_slot_and_a_region_wait_for_the_frame_that_reads_them() {
    let sources = sources("terrain").unwrap();
    let (mut run, _) = over("packs_held", sources, [0, 0], Setup::default());
    assert_eq!(run.settled(Some(E1)), "drawn", "the frame that carries the empty table");
    run.watch.refuse_frames.store(true, Ordering::Release);
    until_admitted(&mut run, E1, 16);
    run.watch.refuse_frames.store(false, Ordering::Release);
    assert_eq!((run.settled(Some(E1)), tiles_copied(&run.watch)), ("drawn", 4));
    run.watch.hold_frames.store(true, Ordering::Release);
    let held: Vec<_> = (0..3).map(|_| (run.settled(Some(E1)), tiles_copied(&run.watch))).collect();
    assert_eq!(held, [("drawn", 8), ("drawn", 8), ("waited", 8)]);
    run.watch.hold_frames.store(false, Ordering::Release);
    for _ in 0..16 {
        run.settled(Some(E1));
    }
    assert_eq!(tiles_copied(&run.watch), 16);
    nothing_said(&run);
    let _ = run.stop();
}

// ---- The render side alone ----

/// The client's render side with no world behind it: the regions of [`ground`] offered to it as
/// the streaming driver's scene offers them, and its frames, each a job of its own.
struct Alone {
    executor: Executor,
    render: Option<ClientRender>,
    watch: Arc<Watch>,
}

impl Alone {
    fn new(scene: &ClientScene<'_>, readback: Option<Extent>) -> Self {
        let executor = start_executor(workers()).expect("an executor");
        let (inner, _control, _said) = null_device(SCENE_LEAST);
        let watch = Arc::new(Watch::default());
        watch.note.store(true, Ordering::Release);
        let device: Arc<dyn Device> = Arc::new(WatchedDevice { inner, watch: Arc::clone(&watch) });
        let input = Arc::new(LatestSample::new());
        let render = ClientRender::with_scene(&device, &null_shaders(), scene, input, readback);
        Self { executor, render: Some(render.expect("a render side")), watch }
    }

    fn render(&mut self) -> &mut ClientRender {
        self.render.as_mut().expect("held between frames")
    }

    fn admit(&mut self, region: &RegionLines) -> Result<u64> {
        self.render().admit(region.region, &region.assets)
    }

    /// The tiles the terrain holds and the regions the renderer does.
    fn counts(&mut self) -> (u64, usize) {
        let render = self.render();
        let terrain = render.renderer().feature::<Terrain>().expect("the terrain is registered");
        let tiles = terrain.memory().pools[TerrainPool::Tiles.index()].used;
        (tiles, render.renderer().regions().count())
    }

    /// The bytes to come of `region`: the renderer's and its tile's.
    fn pending(&mut self, region: &RegionLines) -> (u64, u64) {
        let held = held(self.render());
        let of = held.iter().find(|(id, ..)| *id == region.region).expect("the region is held");
        (of.1, of.2.expect("it has a tile").pending)
    }

    /// One frame at [`E1`], and whether its submit was taken.
    fn frame(&mut self) -> bool {
        let mut render = self.render.take().expect("held between frames");
        let job = self.executor.run_job(move |ctx| {
            assert!(matches!(render.open(ctx), Ok(Region::Ready)), "null waits for nothing");
            let target = TargetIndex::new(0).expect("a target");
            let draw = Draw { target, extent: E1, ready: None };
            render.draw(ctx, draw).expect("recorded");
            let taken = render.submit().is_ok();
            (render, taken)
        });
        let (render, taken) = bounded(&self.executor, job, "a frame").expect("the frame's job");
        self.render = Some(render);
        taken
    }
}

/// The two regions of [`ground`] with their asset sets, the one of 64 instances first.
fn regions(name: &str) -> [RegionLines; 2] {
    let mut regions = streamed(&last_frame(name, ground(), 2)).regions.clone();
    regions.sort_by_key(|region| core::cmp::Reverse(region.records.len()));
    regions.try_into().expect("two regions")
}

/// What an admission answers, the bytes the driver counts, is what the renderer and the terrain
/// have to carry of the region together, neither of them nothing.
#[test]
fn an_admission_answers_the_bytes_of_the_block_and_of_the_tile() {
    let regions = regions("packs_bytes");
    let mut alone = Alone::new(&ClientScene::PACKS, None);
    for region in &regions {
        let answered = alone.admit(region).expect("admitted");
        let (block, tile) = alone.pending(region);
        assert!(block > 0 && tile > 0, "{block} and {tile}");
        assert_eq!(answered, block + tile);
    }
}

/// A region let go leaves the terrain with the renderer: its tile's place is free at once, the
/// other region keeps its own, and the region is taken again.
#[test]
fn a_released_region_s_tile_leaves_the_terrain() {
    let [a, b] = regions("packs_released");
    let mut alone = Alone::new(&ClientScene::PACKS, None);
    for region in [&a, &b] {
        alone.admit(region).expect("admitted");
    }
    assert_eq!(alone.counts(), (2, 2));
    alone.render().release(a.region).expect("held");
    assert_eq!(alone.counts(), (1, 1));
    assert!(alone.pending(&b).1 > 0, "the other region's tile stays");
    alone.admit(&a).expect("admitted again");
    assert_eq!(alone.counts(), (2, 2));
}

/// With static slots for one of the two regions, the terrain takes the second's tile before the
/// renderer refuses its block. The tile is given back, so the region is held by neither, the
/// first stays, and the second is taken once the first is gone.
#[test]
fn a_region_the_renderer_refuses_leaves_no_tile() {
    let [a, b] = regions("packs_refused");
    let mut scene = ClientScene::PACKS;
    scene.capacities.static_instances = 64;
    let mut alone = Alone::new(&scene, None);
    alone.admit(&a).expect("admitted");
    let refused = alone.admit(&b).expect_err("no static slot is left");
    assert_eq!(refused.kind(), ErrorKind::ResourceExhausted, "{refused}");
    assert_eq!(alone.counts(), (1, 1), "the tile is given back");
    alone.render().release(a.region).expect("held");
    assert_eq!(alone.counts(), (0, 0));
    alone.admit(&b).expect("a slot is free");
    assert_eq!(alone.counts(), (1, 1));
}

/// With one staging slot: two torn frames name the first region's tile in it, so the slot waits
/// for a point, and that region is released. The next frame finds both of the renderer's regions
/// torn and gets one by an empty submit, whose point frees the slot as a frame's would, so that
/// frame carries the second region's tile. Were the empty submit's point the renderer's alone,
/// the slot would be free only once that frame was submitted.
#[test]
fn the_empty_submit_after_torn_frames_reaches_the_terrain() {
    let [a, b] = regions("packs_empty");
    let mut scene = ClientScene::PACKS;
    scene.terrain.staging = 1;
    let mut alone = Alone::new(&scene, None);
    assert!(alone.frame(), "the frame that carries the empty table");
    for region in [&a, &b] {
        alone.admit(region).expect("admitted");
    }
    alone.watch.refuse_frames.store(true, Ordering::Release);
    assert_eq!([alone.frame(), alone.frame()], [false, false]);
    alone.watch.refuse_frames.store(false, Ordering::Release);
    alone.render().release(a.region).expect("held");
    assert!(alone.frame());
    let empty: Vec<_> = lock(&alone.watch.work).iter().map(Vec::is_empty).collect();
    assert_eq!(empty, [false, true, false], "one empty submit, before the last frame's");
    assert_eq!(alone.pending(&b), (0, 0), "the last frame carried the second tile");
    assert_eq!(tiles_copied(&alone.watch), 1);
}

// ---- The fixed-frame mode ----

/// The last frame of a run over `sources` at the fixed-frame mode's extent, once `regions`
/// regions are on the scene.
fn last_frame(name: &str, sources: Vec<Source>, regions: u64) -> LastFrame {
    let setup = Setup { readback: Some(FIXED_EXTENT), ..Setup::default() };
    let (mut run, _) = over(name, sources, [0, 0], setup);
    until_admitted(&mut run, FIXED_EXTENT, regions);
    for _ in 0..4 {
        assert_eq!(run.settled(Some(FIXED_EXTENT)), "drawn");
    }
    nothing_said(&run);
    run.stop_reading().expect("read").expect("a last frame")
}

fn streamed(last: &LastFrame) -> &StreamedFrame {
    last.streamed.as_ref().expect("a frame over a scene")
}

/// The first frame of a scene carries the terrain's empty table and no tile, so it drew a part
/// of each region: it is not read, and the refusal says how much is to come of the renderer's
/// and of the tile. The second carries the rest, and is.
#[test]
fn a_last_frame_is_refused_while_a_region_has_bytes_to_come() {
    let regions = regions("packs_to_come");
    let mut alone = Alone::new(&ClientScene::PACKS, Some(E1));
    for region in &regions {
        alone.admit(region).expect("admitted");
    }
    assert!(alone.frame());
    let first = alone.render().renderer().regions().next().expect("a region").0;
    let (block, tile) = alone.pending(regions.iter().find(|r| r.region == first).unwrap());
    let refused = alone.render().last_frame().expect_err("a region drawn in part");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    let why = format!("region {} has {} bytes to come", first.0, block + tile);
    assert!(refused.to_string().contains(&why), "{refused}");
    assert!(alone.frame());
    let last = alone.render().last_frame().expect("read").expect("a last frame");
    assert_eq!(streamed(&last).regions.len(), 2);
}

/// Over `reduced`, the last frame reads back the 64 lines its region's arrival wrote and no live
/// dynamic one, and they hold to the block; the reference rasterised from them surely draws each
/// of the 64 somewhere and leaves pixels surely clear, in the four emissive materials' colours
/// alone. A line zeroed, as an arrival that wrote nothing leaves it, two lines swapped, a line
/// short, a region gone and a mesh's index moved are each told apart.
#[test]
fn the_reduced_scene_s_lines_are_its_block_s_and_its_reference_draws_every_instance() {
    let last = last_frame("packs_reduced", sources("reduced").unwrap(), 1);
    let frame = streamed(&last);
    assert_eq!(last.extent, FIXED_EXTENT);
    assert_eq!(last.expected.len(), 0, "no row of the run has a mesh");
    let [region] = &frame.regions[..] else { panic!("one region: {}", frame.regions.len()) };
    // What `cargo xtask gpu --client` gives `--region`, and how many instances it asks for.
    assert_eq!((region.region.0, region.records.len()), (12_845_299_639_868_734_099, 64));
    assert_eq!(scene::held_to_blocks(frame).unwrap(), 64);

    let reference = scene::reference(frame, FIXED_FRACTION, last.extent).unwrap();
    assert_eq!(reference.surely.len(), 64);
    assert!(!reference.surely.contains(&0), "{:?}", reference.surely);
    let colours = [[255, 0, 0, 255], [0, 255, 255, 255], [255, 255, 0, 255], [0, 0, 255, 255]];
    let (mut drawn, mut clear) = ([0; 4], 0);
    for expected in &reference.expected {
        match expected {
            Expected::Drawn(colour) => {
                let kind = colours.iter().position(|known| known == colour);
                drawn[kind.unwrap_or_else(|| panic!("{colour:?} is no material's"))] += 1;
            }
            Expected::Clear => clear += 1,
            Expected::Either { .. } => {}
        }
    }
    println!("surely drawn {drawn:?}, surely clear {clear}");
    assert!(drawn.iter().all(|&pixels| pixels > 0) && clear > 0);

    let altered = |alter: fn(&mut StreamedFrame)| {
        let mut frame = frame.clone();
        alter(&mut frame);
        frame
    };
    let refused = |what: &str, alter: fn(&mut StreamedFrame)| {
        let error = scene::held_to_blocks(&altered(alter)).expect_err(what);
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{what}");
        println!("{what}: {error}");
    };
    refused("the first line unwritten", |frame| {
        let line = &mut frame.regions[0].records[0];
        line.place.flags = 0;
        line.place.scale = 0.0;
    });
    refused("two lines swapped", |frame| frame.regions[0].records.swap(0, 1));
    refused("a line short", |frame| {
        let _ = frame.regions[0].records.pop();
    });
    refused("one mesh at another's index", |frame| {
        let index = frame.regions[0].records[1].place.mesh;
        frame.regions[0].records[0].place.mesh = index;
    });
    let gone = altered(|frame| frame.regions.clear());
    assert_eq!(scene::held_to_blocks(&gone).unwrap(), 0, "no region, no instance");

    // Null culls nothing, so its counts are given here: every quad is in the view, one cluster
    // of two triangles each.
    let counted = |alter: &dyn Fn(&mut StreamedFrame)| {
        let mut frame = frame.clone();
        (frame.cull.instances, frame.cull.entries, frame.cull.reserved[0]) = (64, 64, 128);
        alter(&mut frame);
        scene::held_to_cull(&frame, FIXED_FRACTION)
    };
    let whole = Culled { instances: 64, sure: 64, within: 0, clusters: 64, triangles: 128 };
    assert_eq!(counted(&|_| {}).expect("the host's counts"), whole);
    let refused = |why: &str, alter: &dyn Fn(&mut StreamedFrame)| {
        let error = counted(alter).expect_err(why);
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(error.to_string().contains(why), "{error}");
    };
    for count in [0, 63, 65] {
        let why = format!("drew {count} instances of 64");
        refused(&why, &|frame| frame.cull.instances = count);
    }
    refused("wrote 63 clusters", &|frame| frame.cull.entries = 63);
    refused("wrote 126 triangles of pipeline 0", &|frame| frame.cull.reserved[0] = 126);
    refused("for want of room in 1 of", &|frame| frame.overflow_frames = 1);
}

/// The fixed-frame mode's copies are one pass after the frame's own work: a readback adds them to
/// a frame's recording and changes nothing else of it, and a frame with none, or at another extent
/// than the readback's, has no copy of theirs, the cull's counters among them.
#[test]
fn a_readback_adds_its_copies_to_a_frame_and_nothing_else() {
    let regions = regions("packs_readback");
    let recorded = |readback| {
        let mut alone = Alone::new(&ClientScene::PACKS, readback);
        for region in &regions {
            alone.admit(region).expect("admitted");
        }
        for _ in 0..3 {
            assert!(alone.frame());
        }
        let work = lock(&alone.watch.work).clone();
        assert_eq!(work.len(), 3);
        work
    };
    let without = recorded(None);
    assert_eq!(recorded(Some(FIXED_EXTENT)), without, "a readback at another extent");
    let mut with = recorded(Some(E1));
    for (frame, without) in with.iter_mut().zip(&without) {
        let added: Vec<_> = frame.split_off(without.len());
        assert_eq!(frame, without);
        let labels = added.iter().map(|work| match work {
            Work::Copy(to, _) => to.as_str(),
            other => panic!("not a copy: {other:?}"),
        });
        assert_eq!(labels.collect::<Vec<_>>(), ["places", "turns", "counters"]);
    }
}

/// What the reference does not draw it refuses, and draws no picture without it: a region with a
/// tile, a light.
#[test]
fn the_reference_refuses_what_it_does_not_draw() {
    let last = last_frame("packs_ground", ground(), 2);
    let mut frame = streamed(&last).clone();
    assert_eq!(scene::held_to_blocks(&frame).unwrap(), 65, "both regions' lines are held");
    let refused = |frame: &StreamedFrame| {
        let error = scene::reference(frame, FIXED_FRACTION, last.extent).expect_err("refused");
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        error.to_string()
    };
    assert!(refused(&frame).contains("has a tile"), "{}", refused(&frame));
    frame.lights = Some(LightStats { given: 1, lit: 1, unlit: 0, dropped: 0 });
    assert!(refused(&frame).contains("shades no light"), "{}", refused(&frame));
}

/// The rasteriser's two orders: of two squares over each other the nearer is the one a pixel is
/// inside, whichever comes first, and where they lie at one depth it says it cannot tell.
#[test]
fn the_rasteriser_keeps_the_nearer_triangle_and_refuses_a_tie() {
    let square = |w: f64| scene::Triangle {
        window: [[-20.0, -20.0], [40.0, -20.0], [-20.0, 40.0]],
        w: [w; 3],
    };
    for (near, triangles) in [(0, [square(2.0), square(3.0)]), (1, [square(3.0), square(2.0)])] {
        let covers = scene::rasterise(&triangles, E1).unwrap();
        let hit = covers[0].inside.expect("the first pixel is inside both");
        assert_eq!(hit.triangle, near);
        assert!((hit.w - 2.0).abs() < 1e-12 && covers[0].near.is_empty());
        assert!((hit.weights.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        let last = covers.last().expect("a pixel");
        assert!(last.inside.is_none() && last.near.is_empty(), "past the long edge");
    }
    let error = scene::rasterise(&[square(2.0), square(2.0)], E1).expect_err("one depth");
    assert!(error.to_string().contains("at one depth"), "{error}");
}

// ---- The lights ----

/// The lights of [`lit`], in their keys' order.
const LIT: u32 = 18;

/// The lights a frame holds here, fewer than [`LIT`].
const HELD: u32 = 16;

/// The one of them that moves, on [`ORBIT`].
const MOVING: u32 = 5;

/// A circle of eight ticks, so that a tick's step is metres.
const ORBIT: Orbit = Orbit { centre: Vec3::ZERO, radius: Scalar::from_i32(8), period: 8, phase: 0 };

/// Where `game_sim`'s mover places a row on [`ORBIT`] at `tick` (`game_sim::register_systems`).
fn on_the_orbit(tick: u32) -> Transform {
    let step = Scalar::from_u32(tick % ORBIT.period);
    let angle = Scalar::TAU * step / Scalar::from_u32(ORBIT.period);
    let (sin, cos) = angle.sin_cos();
    let translation = ORBIT.centre + ORBIT.radius * Vec3::new(cos, Scalar::ZERO, sin);
    Transform::new(translation, Quat::from_rotation_y(angle))
}

/// The light at `index`: each its own colour, range and place, and the fourth of no intensity,
/// which lights nothing.
fn light(index: u32) -> (Transform, Light) {
    let of = Scalar::from_u32;
    let intensity = if index == 3 { Scalar::ZERO } else { of(1 + index) };
    let light = Light::point(Vec3::new(of(1), of(index), of(2)), intensity, of(5 + index));
    (Transform::at(Vec3::new(of(100 * index), of(index), of(3))), light)
}

/// A join spawns [`LIT`] lights and one with no transform, the last key's first, so that the
/// order the world stores them in is not their keys'.
struct Lit;

impl SessionApplier for Lit {
    fn apply(&mut self, world: &mut World, _: PlayerId, event: SessionEvent) -> Result<()> {
        let SessionEvent::Join { region } = event else { return Ok(()) };
        let mut keys = Vec::new();
        for _ in 0..=LIT {
            keys.push(StableKey::Net(world.allocate_net_id()?));
        }
        let bare = keys.remove(0);
        for (index, key) in (0..LIT).zip(keys).rev() {
            world.spawn(key, region, light(index))?;
            if index == MOVING {
                world.insert(key, ORBIT)?;
            }
        }
        world.spawn(bare, region, (light(0).1,))
    }
}

fn lit() -> Box<dyn SessionApplier> {
    Box::new(Lit)
}

static LIT_GAME: Game =
    Game { name: "lit", crates: PACKS_GAME.crates, order: None, sessions: Some(lit) };

/// A world's lights reach each frame: every row with a transform is given, in its key's order,
/// the first [`HELD`] that light are the frame's records on the device, bit for bit, the one past
/// the capacity is dropped, and the frame's ambient is none and its exposure one. The one that
/// moves is where the frame's fraction puts it between the two ticks the frame shows, which is
/// where neither of them does.
#[test]
fn a_world_s_lights_are_handed_to_the_frame_in_their_keys_order() {
    let executor = start_executor(workers()).expect("an executor");
    let sketch = Play::sketch().expect("the sketch");
    let play = Play { game: &LIT_GAME, world: WorldConfig::shown(), ..sketch };
    let scene = ClientScene { lights: HELD, ..ClientScene::PACKS };
    let setup = Setup { scene: Some(scene), ..Setup::default() };
    let mut run = Run::over(SCENE_LEAST, executor, play, setup);
    for _ in 0..4 {
        assert_eq!(run.settled(Some(E1)), "drawn");
    }
    nothing_said(&run);
    let watch = Arc::clone(&run.watch);
    let tick = run.shown().server().tick().0;
    let stats = run.stop_with(ClientRender::light_stats).expect("a frame was lit");
    assert_eq!(stats, LightStats { given: LIT, lit: HELD, unlit: 1, dropped: 1 });

    let (before, after) = (on_the_orbit(tick - 1), on_the_orbit(tick));
    // A run's frames are at a half ([`Run::try_step`]).
    let half = Scalar::HALF;
    let between = Transform::new(
        before.translation.lerp(after.translation, half),
        before.rotation.slerp(after.rotation, half),
    );
    let expected = |moving: Transform| {
        let records = (0..LIT).filter_map(|index| {
            let (still, light) = light(index);
            let transform = if index == MOVING { moving } else { still };
            let transform = RenderTransform::from_sim(&transform);
            LightRecord::of(&PlacedLight { transform, light })
        });
        let header = LightHeader { count: HELD, ambient: [0.0; 3], exposure: 1.0 };
        let mut expected = header.to_bytes().to_vec();
        expected.extend(records.take(HELD as usize).flat_map(|record| record.to_bytes()));
        expected
    };
    let writes = lock(&watch.lights);
    let written = writes.last().expect("the lights are written");
    assert!(*written != expected(before), "the light is taken at the older tick");
    assert!(*written != expected(after), "the light is taken at the newer tick");
    assert!(*written == expected(between), "the records held, in their keys' order");
}
