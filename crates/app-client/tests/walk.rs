//! A run of the walk on `lactose-rhi-null` ([`Play::walk_fixed`]): the scene `walkers` of
//! `tools/scene-gen` cooked in memory, its simulation assets in a pack beside, and the client's
//! render side made with the rigs [`rigs::load`] gives. Every walker is posed at the fraction
//! and on the pair its frame shows, its palette reaches the renderer before the frame that
//! draws it is prepared, and those there is no room for are counted and said once.
//!
//! Null runs no shader, so it skins and draws nothing. The two comparisons of a device's frame
//! (`reference::skin`, `reference::walk`) are held here to frames made from the host's own
//! answers, and must refuse each of the ways such a frame can be wrong; what a device gives
//! them is `cargo xtask gpu --client`'s (`README.md`, "What proves it").

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use game_sim::walk;
use lactose_anim::{AnimState, StateKey, StateMachine, StateMachineLoader};
use lactose_app::{
    CookedWorld, Draw, FrameCounts, FrameTime, PresentSide, Region, RegionScene, RenderSide,
    Rendered, Start, Submitted, TICK_PERIOD, build_shown, start_executor,
};
use lactose_app_client::reference::skin;
use lactose_app_client::reference::walk::{Picture, SEEN, Shown, compare, picture};
use lactose_app_client::rigs::{self, CharacterRig, WALKER};
use lactose_app_client::{
    CharacterPose, CharacterStats, ClientPresent, ClientRender, ClientScene, FIXED_FRACTION,
    FIXED_SAMPLE, LastFrame, Play, SkinCounts, StreamedFrame, WALK_EXTENT, WALK_JOIN,
};
use lactose_asset::Store;
use lactose_asset_api::{
    Asset, AssetCatalog, AssetHandle, AssetId, Loader, Readiness, UntypedHandle,
};
use lactose_core::{ErrorKind, Result, StableKey};
use lactose_ecs::{RegionId, WorldKind};
use lactose_input_host::LatestSample;
use lactose_math::render::RenderPosition;
use lactose_present_api::{InstanceSink, PresentFrame};
use lactose_presentation::{HandOver, PoseCounts, Poses, RenderRigs};
use lactose_renderer::{BoneTransform, InstancePlace, LightStats, Mesh, SceneInstance, Vertex};
use lactose_rhi_api::{QueuePath, SwapchainDesc};
use lactose_scene_gen::{Walkers, pack, sources};
use lactose_task::{Executor, JobContext};
use lactose_terrain::HeightTile;

use crate::null::{E1, workers};
use crate::scene_turns::{cooked_packs, directory};
use crate::support::{SCENE_LEAST, bounded, lock, null_device, null_shaders, warnings};

const CROWD: u32 = walk::WALKERS;

/// What `--packs DIR` mounts for the walk, from `dir`: the scene's cook, and its simulation pack.
fn cooked(executor: &Executor, dir: &Path) -> (Arc<Store>, CookedWorld) {
    let beside = [("scene-sim.pack", pack("walkers").unwrap())];
    let sources = sources("walkers").unwrap();
    let (store, cooked, _io) = cooked_packs(executor, sources, &beside, dir);
    (store, cooked)
}

/// A row's palette, as the pose hands it over.
type Palettes = Vec<(WorldKind, StableKey, Vec<BoneTransform>)>;

/// The palettes the test's own pose gives for a frame: at a fraction of zero, at the frame's
/// and at one.
#[derive(Clone, Default)]
struct Posed([Palettes; 3]);

/// The client's render side, with a pose of the test's own over each pair it is given.
struct Twin {
    inner: ClientRender,
    rigs: RenderRigs,
    poses: Poses,
    posed: Arc<Mutex<Posed>>,
}

impl RegionScene for Twin {
    fn admit(&mut self, region: RegionId, assets: &[UntypedHandle]) -> Result<u64> {
        self.inner.admit(region, assets)
    }

    fn release(&mut self, region: RegionId) -> Result<()> {
        self.inner.release(region)
    }

    fn epoch(&self) -> u64 {
        self.inner.epoch()
    }
}

impl RenderSide for Twin {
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
        self.inner.present(ctx, frame, time)?;
        let mut posed = Posed::default();
        for (palettes, fraction) in posed.0.iter_mut().zip([0.0, time.fraction, 1.0]) {
            let _ = self.poses.pose(ctx, frame, fraction, &self.rigs);
            self.poses.hand_over(|kind, key, bones| {
                palettes.push((kind, key, bones.to_vec()));
                Ok(())
            })?;
        }
        *lock(&self.posed) = posed;
        Ok(())
    }

    fn draw(&mut self, ctx: &mut JobContext<'_>, draw: Draw) -> Result<FrameCounts> {
        self.inner.draw(ctx, draw)
    }

    fn submit(&mut self) -> Result<Submitted> {
        self.inner.submit()
    }
}

/// A run of the walk, and the frame of it that is compared.
#[derive(Clone, Copy)]
struct Shot<'a> {
    /// The pack directory's name.
    name: &'a str,
    play: fn(CookedWorld, RegionId) -> Result<Play>,
    scene: ClientScene<'a>,
    /// The first tick a held join may be given at.
    from: u32,
    /// How many frames are drawn from the join on.
    frames: u32,
    fraction: f32,
}

impl Shot<'_> {
    /// The binary's: the frame `cargo xtask gpu --client` compares.
    const GATE: Self = Self {
        name: "walk_crowd",
        play: Play::walk_fixed,
        scene: ClientScene::PACKS,
        from: 0,
        frames: 150,
        fraction: FIXED_FRACTION,
    };

    /// The same but for a fraction that is not a half, so that a pose at the fraction of its own
    /// is told apart.
    const CROWD: Self = Self { fraction: 0.25, ..Self::GATE };
}

/// What a run of the walk leaves.
struct Walked {
    /// The tick the frames are counted from.
    joined: u32,
    last: LastFrame,
    /// What the test posed for that frame.
    posed: Posed,
    stats: CharacterStats,
    /// How many walkers are in each state at that frame's newer tick, by index, and how many of
    /// them are blending from another.
    states: [usize; 3],
    blending: usize,
    /// The mesh of the walkers.
    mesh: AssetHandle<Mesh>,
}

/// Runs `shot` with the rigs of [`WALKER`]: its regions loaded and on the scene, then its frames,
/// each drawn.
fn walked(shot: Shot<'_>) -> Walked {
    let Shot { name, play, scene, from, frames: count, fraction } = shot;
    let executor = start_executor(workers()).expect("an executor");
    let dir = directory(name);
    let (store, cooked) = cooked(&executor, &dir);
    let rigs = rigs::load(&executor, &store, &[WALKER]).expect("the walker's rig");
    let region = RegionId(Walkers::region());
    let regions: Vec<_> = cooked.layout.entries().iter().map(|e| RegionId(e.region)).collect();
    assert_eq!(regions.len(), 16);
    let Play { game, world, cooked, mut frames } = play(cooked, region).expect("a walk");
    let (device, _control, said) = null_device(SCENE_LEAST);
    let swapchain = device.create_swapchain(&SwapchainDesc { extent: E1 }).unwrap();
    let shaders = null_shaders();
    let input = Arc::new(LatestSample::new());
    let scene = ClientScene { rigs: Some(&rigs), ..scene };
    let inner =
        ClientRender::with_scene(&device, &shaders, &scene, Arc::clone(&input), Some(E1)).unwrap();
    let posed = Arc::new(Mutex::new(Posed::default()));
    let twin = Twin { inner, rigs: rigs.clone(), poses: Poses::new(), posed: Arc::clone(&posed) };
    let present = ClientPresent::new(Arc::clone(&device), swapchain, &shaders).unwrap();
    let platform = Arc::clone(executor.platform());
    let (lane, thread) =
        lactose_platform::present_thread(&*platform, Box::new(present) as Box<dyn PresentSide>)
            .unwrap();
    let shown = build_shown(&executor, game, world, Start::Fresh, cooked, Box::new(twin), lane);
    let mut shown = shown.expect("the shown world");

    let (start, mut steps, mut left, mut joined) = (Instant::now(), 0, count, 0);
    while left > 0 {
        input.publish(FIXED_SAMPLE);
        let time = FrameTime { now: start + TICK_PERIOD * steps, fraction };
        let tick = shown.server().tick();
        let (server, stream) = (shown.server(), shown.server().stream());
        let loaded = regions.iter().all(|&region| server.baseline(region).is_some());
        let there = loaded && stream.admitted >= stream.entered;
        let counted = tick.0 >= from && there && frames.settled(tick);
        if counted && left == count {
            joined = tick.0;
        }
        let tick = frames.next(tick);
        let stepped = bounded(&executor, shown.step(&executor, tick, time, Some(E1)), "a step");
        let (next, output, rendered) = stepped.expect("the step");
        assert!(output.failures.is_empty(), "step {steps}: {:?}", output.failures);
        shown = next;
        steps += 1;
        if counted {
            assert!(matches!(rendered, Rendered::Drew { .. }), "step {steps}");
            left -= 1;
        } else if !there {
            assert!(steps < 20_000, "not on the scene: {:?}", shown.server().stream());
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let world = shown.server().simulation().world();
    let posed = lock(&posed).clone();
    let (mut states, mut blending) = ([0; 3], 0);
    for (_, key, _) in &posed.0[1] {
        let state = world.get::<AnimState>(*key).expect("a walker's state");
        states[usize::from(state.state().expect("a state"))] += 1;
        blending += usize::from(state.blend().is_some());
    }

    let stopped = bounded(&executor, shown.stop(), "the stop").expect("stopped");
    drop(bounded(&executor, thread.stop(), "the present thread's stop"));
    let twin: &dyn std::any::Any = &*stopped.render;
    let twin: &Twin = twin.downcast_ref().expect("the render side");
    let last = twin.inner.last_frame().expect("read").expect("a last frame");
    let stats = twin.inner.character_stats().expect("a render side with rigs");
    let mesh = store.newest(AssetId::from_name(WALKER.mesh));
    let Readiness::Ready(mesh) = mesh else { panic!("the walker's mesh") };
    let mesh = mesh.downcast().unwrap();
    drop((stopped, store));
    executor.shutdown();
    assert_eq!(*lock(&said.texts), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&dir);
    Walked { joined, last, posed, stats, states, blending, mesh }
}

/// [`Shot::CROWD`]'s run, one for the tests of a process.
fn crowd() -> &'static Walked {
    static WALKED: OnceLock<Walked> = OnceLock::new();
    WALKED.get_or_init(|| walked(Shot::CROWD))
}

fn streamed(last: &LastFrame) -> &StreamedFrame {
    last.streamed.as_ref().expect("a frame over a scene")
}

// ---- The rigs ----

/// The rig table's clips are the machine's states', state for state: the clip at index `i` is
/// the one named for the state whose key the cooked machine has at `i` (D186).
#[test]
fn each_clip_of_the_rig_table_is_its_state_s() {
    // What `cargo xtask gpu --client` gives `--region`, and how many walkers it asks for.
    assert_eq!((Walkers::region(), CROWD), (17_464_060_706_807_557_751, 256));
    let assets = Walkers::sim_assets().unwrap();
    let machine = assets.iter().find(|(published, _)| published.name == WALKER.machine);
    let (_, asset) = machine.expect("the table's machine");
    let dependencies: Vec<_> = asset.header.dependencies().to_vec();
    let machine: StateMachine = StateMachineLoader.load(&asset.bytes, &dependencies).unwrap();
    assert_eq!(WALKER.clips.len(), machine.states.len());
    for (index, (clip, state)) in WALKER.clips.iter().zip(&machine.states).enumerate() {
        let name = clip.strip_prefix("characters/walker.");
        let name = name.and_then(|name| name.strip_suffix(".render-clip")).expect("a clip");
        assert_eq!(StateKey::from_name(name), state.key, "state {index}: {clip}");
    }
}

/// A rig with a clip no pack publishes is an error that names the clip; one whose clips are of
/// another render skeleton than its own is an error that names the pair, and is logged.
#[test]
fn a_rig_that_does_not_load_or_does_not_fit_is_an_error_with_its_names() {
    let executor = start_executor(workers()).expect("an executor");
    let other = "characters/other.render-skeleton";
    let skeleton = lactose_cook::cook_in_memory(
        &sources("walkers").unwrap().into_iter().map(|s| (s.path, s.bytes)).collect(),
    );
    let skeleton = skeleton.unwrap().into_iter().find(|(p, _)| p.name == WALKER.skeleton);
    let mut beside = lactose_asset::PackBuilder::new();
    let storage = lactose_asset::Storage::Raw;
    beside.add(AssetId::from_name(other), &skeleton.unwrap().1, storage).unwrap();
    let beside = [("other.pack", beside.finish().unwrap())];
    let dir = directory("walk_rigs");
    let (store, _cooked, _io) = cooked_packs(&executor, sources("walkers").unwrap(), &beside, &dir);
    let load = |rig: CharacterRig| warnings(|| rigs::load(&executor, &store, &[rig]).map(|_| ()));

    assert!(load(WALKER).0.is_ok(), "the render assets are the cook's, not the simulation's");
    let missing = "characters/walker.run.render-clip";
    let (refused, _) =
        load(CharacterRig { clips: &["characters/walker.run.render-clip"], ..WALKER });
    let refused = refused.expect_err("no pack publishes it");
    assert_eq!(refused.kind(), ErrorKind::NotFound);
    assert!(refused.to_string().contains(missing), "{refused}");

    let (refused, logged) = load(CharacterRig { skeleton: other, ..WALKER });
    let refused = refused.expect_err("clips of another skeleton");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    for name in [WALKER.machine, WALKER.mesh] {
        assert!(refused.to_string().contains(name), "{refused}");
        assert!(logged.contains(name), "{logged}");
    }
    executor.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- The poses and their hand-over ----

/// The last frame of the walk: each of the 256 walkers is posed, none for want of a rig, and
/// its palette is the test's own pose of the frame's pair at the frame's fraction, bit for bit,
/// which is neither end's; the renderer takes each once, in the frame that is about to be
/// prepared, so that it skins all 256, drops none and leaves no walker without a pose; and the
/// sixteen lights are lit.
#[test]
fn every_walker_is_posed_at_the_frame_s_fraction_and_skinned_in_its_frame() {
    let Walked { joined, last, posed, stats, states, blending, .. } = crowd();
    let poses = PoseCounts { posed: CROWD, unrigged: 0, unclipped: 0 };
    let handed = HandOver { handed: CROWD, exhausted: 0 };
    assert_eq!(*stats, CharacterStats { posed: poses, handed, exhausted: 0 });
    assert!(*joined > 0 && joined.is_multiple_of(WALK_JOIN), "joined at {joined}");
    println!("joined at {joined}: idle, walking and waving {states:?}, {blending} blending");
    assert!(states.iter().all(|&walkers| walkers > 0) && *blending > 0, "{states:?}, {blending}");

    let frame = streamed(last);
    let crowd = frame.crowd.as_ref().expect("a frame with characters");
    let whole = SkinCounts { palettes: u64::from(CROWD), dropped: 0, unskinned: 0 };
    assert_eq!(crowd.counts, whole);
    let [older, now, newer] = &posed.0;
    assert!(now != older && now != newer, "the fraction moves no palette");
    assert_eq!(crowd.poses.len(), now.len());
    for (got, (kind, key, bones)) in crowd.poses.iter().zip(now) {
        assert_eq!((*kind, got.key), (WorldKind::Server, *key));
        assert_eq!(got.mesh, AssetId::from_name(WALKER.mesh));
        assert_eq!(got.bones, *bones, "{key:?}");
    }
    let lights = LightStats { given: 16, lit: 16, unlit: 0, dropped: 0 };
    assert_eq!((frame.lights, frame.placed.len()), (Some(lights), 16));
}

/// The camera turns about the walk's rig, twelve metres over the middle of the square, at its
/// boom's 48 metres. Without a focus the pivot is the origin.
#[test]
fn the_camera_follows_the_walk_s_rig() {
    let view = streamed(&crowd().last).view;
    let middle = walk::SIDE as f32 / 2.0;
    let from = [middle, 12.0, middle];
    let along: [f32; 3] = core::array::from_fn(|axis| {
        view.camera.cell[axis] as f32 * RenderPosition::CELL_SIZE + view.eye[axis] - from[axis]
    });
    let length = along.iter().map(|c| c * c).sum::<f32>().sqrt();
    assert!((length - 48.0).abs() < 0.01, "the eye is {along:?} from the target, {length} m");
}

/// With room in the frame's palettes for a hundred walkers, the hundred lowest keys are handed
/// over and skinned; the rest are counted at every frame, have no pose and are not drawn; and
/// the run says so once.
#[test]
fn a_crowd_past_its_palettes_is_counted_and_said_once() {
    const ROOM: u32 = 100;
    let bones = crowd().mesh.bones;
    let mut scene = ClientScene::PACKS;
    scene.capacities.palette_bones = ROOM * bones;
    // Paced, the join is in the first tick's input and the region answers it as it loads.
    let shot = Shot { name: "walk_room", play: Play::walk, scene, ..Shot::CROWD };
    let (walked, logged) = warnings(|| walked(shot));
    let Walked { last, stats, .. } = walked;
    let handed = HandOver { handed: ROOM, exhausted: CROWD - ROOM };
    assert_eq!((stats.posed.posed, stats.handed), (CROWD, handed));
    let each = u64::from(CROWD - ROOM);
    assert!(stats.exhausted >= 8 * each && stats.exhausted.is_multiple_of(each), "{stats:?}");
    assert_eq!(logged.matches("palettes are full").count(), 1, "{logged}");
    let crowd = streamed(&last).crowd.as_ref().expect("a frame with characters");
    let counts = SkinCounts { palettes: u64::from(ROOM), dropped: 0, unskinned: CROWD - ROOM };
    assert_eq!((crowd.poses.len(), crowd.counts), (ROOM as usize, counts));
}

/// A render side made without rigs poses nothing and hands nothing over: `--packs`' own game.
#[test]
fn a_scene_without_rigs_has_no_characters() {
    let (device, ..) = null_device(SCENE_LEAST);
    let input = Arc::new(LatestSample::new());
    let render =
        ClientRender::with_scene(&device, &null_shaders(), &ClientScene::PACKS, input, Some(E1));
    assert_eq!(render.unwrap().character_stats(), None);
}

// ---- What a device's frame is held to ----

/// The last frame as a device that skins as the host does would leave it: the records extract
/// gives, tagged with a range of the output each, and that output.
fn skinned(walked: &Walked) -> LastFrame {
    let Walked { last, mesh, .. } = walked;
    let mut last = last.clone();
    last.records.clone_from(&last.expected);
    last.extent = WALK_EXTENT;
    let frame = last.streamed.as_mut().expect("a frame over a scene");
    let crowd = frame.crowd.as_mut().expect("a frame with characters");
    crowd.vertices.clear();
    for pose in &crowd.poses {
        let place = &mut last.records[pose.slot.expect("a slot") as usize].place;
        (place.skin, place.mesh, place.scale) = (crowd.vertices.len() as u32, 3, 1.0);
        let vertices = mesh.vertices.iter().zip(&mesh.skin);
        crowd.vertices.extend(vertices.map(|(vertex, skin)| skin.apply(vertex, &pose.bones)));
    }
    last
}

/// Holds `last`'s output to the host's, after `alter`.
fn held(last: &LastFrame, alter: impl FnOnce(&mut LastFrame)) -> Result<skin::Skinned> {
    let mut last = last.clone();
    alter(&mut last);
    let crowd = streamed(&last).crowd.as_ref().expect("a frame with characters");
    skin::held(crowd, &last.records, |_| Ok(crowd_mesh()))
}

fn crowd_mesh() -> AssetHandle<Mesh> {
    crowd().mesh.clone()
}

/// The first comparison passes the host's own output, every vertex of the 256 walkers, and
/// refuses a walker's range read at another's offset, a pose of the frame before, a position
/// and a normal just past the bound, a texture coordinate's last bit, two walkers in one range,
/// one with no range, one with no instance, and a frame that dropped a palette or left a walker
/// without one.
#[test]
fn the_skinned_output_is_held_to_the_host_s_vertex_by_vertex() {
    let last = skinned(crowd());
    let whole = held(&last, |_| {}).expect("the host's own output");
    let each = crowd().mesh.vertices.len();
    println!("{whole:?}");
    assert_eq!((whole.characters, whole.vertices), (CROWD as usize, CROWD as usize * each));
    assert_eq!((whole.vertices, whole.position, whole.normal), (1_245_184, 0.0, 0.0));

    fn vertex(last: &mut LastFrame, n: usize) -> &mut Vertex {
        &mut last.streamed.as_mut().unwrap().crowd.as_mut().unwrap().vertices[n]
    }
    fn record(last: &mut LastFrame, n: usize) -> &mut SceneInstance {
        let slot = streamed(last).crowd.as_ref().unwrap().poses[n].slot.unwrap();
        &mut last.records[slot as usize]
    }
    fn counts(last: &mut LastFrame) -> &mut SkinCounts {
        &mut last.streamed.as_mut().unwrap().crowd.as_mut().unwrap().counts
    }
    let refused = |what: &str, why: &str, alter: &dyn Fn(&mut LastFrame)| {
        let error = held(&last, alter).expect_err(what).to_string();
        println!("{what}: {error}");
        assert!(error.contains(why), "{what}: {error}");
    };
    let end = CROWD as usize * each - 1;
    // A pair in two poses: two walkers of one state may share a palette.
    let poses = &streamed(&last).crowd.as_ref().unwrap().poses;
    let differ = poses.windows(2).position(|pair| pair[0].bones != pair[1].bones);
    let differ = differ.expect("two walkers in two poses");
    refused("another's offset", &format!("character {differ}, vertex"), &|last| {
        record(last, differ).place.skin = record(last, differ + 1).place.skin;
    });
    refused("a position past the bound", "the position is", &|last| {
        vertex(last, end).position[1] += 1e-4;
    });
    refused("a position that is no number", "the position is", &|last| {
        vertex(last, end).position[2] = f32::NAN;
    });
    refused("a normal past the bound", "a normal's component", &|last| {
        vertex(last, end).normal[0] += 1e-4;
    });
    refused("a texture coordinate's last bit", "the texture coordinate", &|last| {
        let uv = &mut vertex(last, end).uv[1];
        *uv = f32::from_bits(uv.to_bits() ^ 1);
    });
    refused("no range", "names no range", &|last| {
        record(last, 7).place.skin = InstancePlace::NO_SKIN;
    });
    refused("no instance", "no live instance", &|last| record(last, 7).place.flags = 0);
    refused("a palette dropped", "palettes handed over", &|last| counts(last).dropped = 1);
    refused("one not skinned", "palettes handed over", &|last| counts(last).palettes -= 1);
    refused("a walker without a pose", "palettes handed over", &|last| {
        counts(last).unskinned = 1;
    });
    // Two walkers of one palette in one range: each vertex is right for both.
    refused("a range twice", "overlap", &|last| {
        let skin = record(last, 7).place.skin;
        record(last, 8).place.skin = skin;
        let crowd = last.streamed.as_mut().unwrap().crowd.as_mut().unwrap();
        crowd.poses[8].bones = crowd.poses[7].bones.clone();
    });
}

/// The image a device that agrees with `shown` leaves, and where `shown` compares nothing,
/// `other`'s.
fn image(shown: &[Shown], other: &[Shown]) -> Vec<[u8; 4]> {
    let bytes = |shown: &Shown| match *shown {
        Shown::Clear => Some([0, 0, 0, 255]),
        Shown::Terrain(bytes) | Shown::Character(_, bytes) => Some(bytes),
        Shown::Margin | Shown::OneDepth => None,
    };
    let both = shown.iter().zip(other);
    both.map(|(shown, other)| bytes(shown).or(bytes(other)).unwrap_or_default()).collect()
}

/// What the picture of `last` holds each pixel to.
fn shown(last: &LastFrame) -> Vec<Shown> {
    let lights = &streamed(last).placed;
    picture(last, &last.records).unwrap().shown(lights).unwrap()
}

/// The walker with the most pixels compared, and how many it has.
fn most_seen(shown: &[Shown]) -> (usize, u32) {
    let mut pixels = vec![0; CROWD as usize];
    for shown in shown {
        if let Shown::Character(n, _) = shown {
            pixels[*n as usize] += 1;
        }
    }
    let most = (0..pixels.len()).max_by_key(|&n| pixels[n]).expect("a walker");
    (most, pixels[most])
}

/// The second comparison passes the image of its own reference, which holds the terrain, the
/// clear colour and [`SEEN`] of the walkers, and refuses the image of a frame without its
/// terrain, of one with a walker left out, of one whose walkers stand at rest, and of one whose
/// palettes are each the next walker's.
#[test]
fn the_picture_tells_a_wrong_crowd_and_a_missing_terrain() {
    let mut last = skinned(crowd());
    let right = shown(&last);
    let walk = compare(&image(&right, &right), &right, WALK_EXTENT).expect("its own image");
    println!("{walk:?}");
    assert!(walk.terrain > 0 && walk.clear > 0 && walk.characters > 0);
    assert!(walk.seen >= SEEN, "{} walkers seen", walk.seen);

    let refused = |what: &str, wrong: &[Shown]| {
        let error = compare(&image(wrong, &right), &right, WALK_EXTENT).expect_err(what);
        println!("{what}: {error}");
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{what}");
    };
    let poses = streamed(&last).crowd.as_ref().unwrap().poses.clone();
    fn crowd_of(last: &mut LastFrame) -> &mut Vec<CharacterPose> {
        &mut last.streamed.as_mut().unwrap().crowd.as_mut().unwrap().poses
    }
    // One with a pixel or two compared can leave only margin where it was.
    crowd_of(&mut last).remove(most_seen(&right).0);
    refused("a walker left out", &shown(&last));

    crowd_of(&mut last).clone_from(&poses);
    for pose in crowd_of(&mut last) {
        pose.bones.fill(BoneTransform::IDENTITY);
    }
    refused("the walkers at rest", &shown(&last));

    for (n, pose) in crowd_of(&mut last).iter_mut().enumerate() {
        pose.bones.clone_from(&poses[(n + 1) % poses.len()].bones);
    }
    refused("each palette the next walker's", &shown(&last));

    crowd_of(&mut last).clone_from(&poses);
    for region in &mut last.streamed.as_mut().unwrap().regions {
        region.assets.retain(|asset| asset.kind() != HeightTile::KIND);
    }
    refused("no terrain", &shown(&last));
}

/// A line that scales a character, and one that is not live, are refused, not drawn wrong.
#[test]
fn the_picture_refuses_a_line_it_does_not_draw() {
    let last = skinned(crowd());
    let slot = streamed(&last).crowd.as_ref().unwrap().poses[0].slot.unwrap();
    let mesh = crowd_mesh();
    let refused = |alter: fn(&mut SceneInstance)| {
        let mut line = last.records[slot as usize];
        alter(&mut line);
        let mut picture = Picture::new(streamed(&last).view, E1);
        let drawn = picture.character(&mesh, &[], &mesh.vertices, &line, last.fraction);
        drawn.expect_err("refused").to_string()
    };
    for error in [refused(|line| line.place.scale = 2.0), refused(|line| line.place.flags = 0)] {
        assert!(error.contains("is not live, or scales it"), "{error}");
    }
}

/// Each instant the last frame of a run may be of: the join at each tick of a schedule that
/// [`WALK_JOIN`] divides. At every one the picture holds enough of each kind, [`SEEN`] walkers
/// among it, and refuses the frame without the walker it holds most of. By hand, when the walk's
/// layout, its extent or its camera changes; the figures are in `README.md`, "The walk's
/// picture".
#[test]
#[ignore = "forty runs of the walk, minutes: by hand, with `cargo test`"]
fn the_picture_holds_enough_at_every_instant_a_run_may_end_on() {
    for shot in [Shot::GATE, Shot::CROWD] {
        for from in (1..=20).map(|n| n * WALK_JOIN) {
            let walked = walked(Shot { name: "walk_sweep", from, ..shot });
            assert_eq!(walked.joined, from);
            let mut last = skinned(&walked);
            let right = shown(&last);
            let whole = image(&right, &right);
            let walk = compare(&whole, &right, WALK_EXTENT).expect("its own image");
            let (most, pixels) = most_seen(&right);
            last.streamed.as_mut().unwrap().crowd.as_mut().unwrap().poses.remove(most);
            let without = shown(&last);
            let refused = compare(&image(&without, &right), &right, WALK_EXTENT).is_err();
            let Walked { states, blending, .. } = walked;
            println!(
                "at {} joined at {from}: idle, walking, waving {states:?}, {blending} blending; \
                 the most of one {pixels}, refused without it {refused}; {walk:?}",
                shot.fraction
            );
            assert!(walk.seen >= SEEN && walk.terrain > 0 && walk.clear > 0 && refused);
        }
    }
}
