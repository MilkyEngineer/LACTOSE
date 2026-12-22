//! The scene `characters` (`README.md`, "The characters"): the walker's tree, its sources as
//! the command writes them, and its cook, from the directory and in memory, to the kinds the
//! README lists, each loaded through its loader.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;

use lactose_anim::{
    BonePose, BoneRole, Clip, ClipLoader, Condition, Phase, Skeleton, SkeletonLoader, State,
    StateKey, StateMachine, StateMachineLoader, Transition,
};
use lactose_asset::{PackBuilder, Storage, Store};
use lactose_asset_api::{
    Asset, AssetCatalog, AssetId, AssetRef, AssetSet, CookedAsset, ErasedLoader, LoadPriority,
    Loader, PinnedTable,
};
use lactose_cook::{Published, cook};
use lactose_io::{Io, IoConfig};
use lactose_math::Scalar;
use lactose_presentation::{RenderClip, RenderClipLoader, RenderSkeleton, RenderSkeletonLoader};
use lactose_renderer::{Material, MaterialLoader, Mesh, MeshLoader};
use lactose_scene_gen::{Character, sources};
use lactose_task::Executor;

/// The walker has 64 joints listed parents first, a tree of depth 8 or more with a joint of
/// five children or more, seven marked joints with the hips above the other six, and three
/// clips a whole number of ticks long.
#[test]
fn the_walkers_tree_is_parents_first() {
    let walker = Character::walker();
    let joints = walker.joints();
    assert_eq!(joints.len(), 64);
    let mut depth = vec![0usize; joints.len()];
    let mut children = vec![0usize; joints.len()];
    for (index, joint) in joints.iter().enumerate() {
        match joint.parent {
            None => {
                assert_eq!(index, 0, "the one top joint is the first");
                depth[index] = 1;
            }
            Some(parent) => {
                let parent = usize::from(parent);
                assert!(parent < index, "{}: its parent is listed first", joint.name);
                depth[index] = depth[parent] + 1;
                children[parent] += 1;
            }
        }
    }
    assert!(depth.iter().max().unwrap() >= &8, "{depth:?}");
    assert!(children.iter().max().unwrap() >= &5, "{children:?}");

    let marked = walker.marked();
    let roles: Vec<&str> = marked.iter().map(|joint| joint.role).collect();
    assert_eq!(
        roles,
        ["hips", "spine", "head", "hand_left", "hand_right", "foot_left", "foot_right"]
    );
    let hips = marked[0].joint;
    for joint in &marked[1..] {
        let mut at = joints[usize::from(joint.joint)].parent;
        while let Some(parent) = at.filter(|&parent| parent != hips) {
            at = joints[usize::from(parent)].parent;
        }
        assert_eq!(at, Some(hips), "{} is below the hips", joint.role);
    }

    let clips: Vec<(&str, bool, u32, u32)> = walker
        .clips()
        .iter()
        .map(|clip| (clip.name, clip.looping, clip.ticks, clip.keys))
        .collect();
    assert_eq!(clips, [("idle", true, 120, 61), ("walk", true, 60, 31), ("wave", false, 90, 46)]);
    for clip in walker.clips() {
        for channel in &clip.channels {
            assert_eq!(channel.rotations.len(), clip.keys as usize);
            if clip.looping {
                assert_eq!(channel.rotations.first(), channel.rotations.last(), "{}", clip.name);
            }
        }
    }
}

/// The command writes each source of `characters`, and nothing else, byte for byte.
#[test]
fn the_command_writes_the_characters() {
    let dir = fresh("command");
    let run = Command::new(env!("CARGO_BIN_EXE_scene-gen")).arg("characters").arg(&dir).output();
    let run = run.expect("the command runs");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let expected = sources("characters").unwrap();
    assert_eq!(expected, Character::walker().sources());
    let paths: Vec<&str> = expected.iter().map(|source| source.path.as_str()).collect();
    assert_eq!(paths, ["characters/walker.bin", "characters/walker.gltf"]);
    for source in &expected {
        let written = std::fs::read(dir.join(&source.path)).unwrap();
        assert!(written == source.bytes, "{}", source.path);
    }
    assert_eq!(std::fs::read_dir(dir.join("characters")).unwrap().count(), 2);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "`characters` alone");
}

/// The walker cooks alike from the directory the command wrote and in memory, to its mesh,
/// its material, its render skeleton, a render clip for each clip and its sim skeleton; each
/// loads through its loader, the mesh's bones are the render skeleton's joints, each clip
/// moves them and depends on the skeleton, and the sim skeleton holds the seven marked joints.
#[test]
fn the_walker_cooks_to_its_kinds() {
    let dir = fresh("cook");
    let sources = dir.join("sources");
    let run =
        Command::new(env!("CARGO_BIN_EXE_scene-gen")).arg("characters").arg(&sources).output();
    let run = run.expect("the command runs");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let executor = Executor::builder().frame_workers(1).background_workers(1).build().unwrap();
    let platform = executor.platform().as_ref();
    let io = Io::start(platform, IoConfig::for_platform(platform)).unwrap();
    let published = executor.block_on(cook(&io, &sources, &dir.join("characters.pack"), None));
    io.shutdown();
    executor.shutdown();
    let published = published.expect("the directory cooks");

    let walker = Character::walker();
    let cooked = walker.cook().expect("the walker cooks in memory");
    let in_memory: Vec<_> = cooked.iter().map(|(published, _)| published.clone()).collect();
    assert_eq!(in_memory, published);
    let names: Vec<&str> = published.iter().map(|asset| asset.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "characters/walker.0.material",
            "characters/walker.idle.render-clip",
            "characters/walker.mesh",
            "characters/walker.render-skeleton",
            "characters/walker.skeleton",
            "characters/walker.walk.render-clip",
            "characters/walker.wave.render-clip",
        ]
    );

    let assets: BTreeMap<&str, _> =
        cooked.iter().map(|(published, cooked)| (published.name.as_str(), cooked)).collect();
    let skeleton_id = AssetId::from_name("characters/walker.render-skeleton");
    for (published, asset) in &cooked {
        assert_eq!(published.id, AssetId::from_name(&published.name), "{}", published.name);
        let kind = asset.header.kind();
        let dependencies = asset.header.dependencies();
        if kind == RenderClip::KIND {
            let clip = RenderClipLoader.load(&asset.bytes, dependencies).unwrap();
            assert_eq!(dependencies, [skeleton_id], "{}", published.name);
            assert_eq!(clip.skeleton.id(), skeleton_id);
            assert_eq!(clip.joints, 64);
        } else if kind == Material::KIND {
            MaterialLoader.load(&asset.bytes, dependencies).unwrap();
        } else {
            assert!(
                [Mesh::KIND, RenderSkeleton::KIND, Skeleton::KIND].contains(&kind),
                "{}",
                published.name
            );
        }
    }
    let load = |name: &str| {
        let asset = assets[name];
        (&asset.bytes[..], asset.header.dependencies())
    };
    let (bytes, dependencies) = load("characters/walker.mesh");
    let mesh = MeshLoader.load(bytes, dependencies).unwrap();
    let (bytes, dependencies) = load("characters/walker.render-skeleton");
    let skeleton = RenderSkeletonLoader.load(bytes, dependencies).unwrap();
    assert_eq!(mesh.bones, 64);
    assert_eq!(skeleton.joints.len(), 64);
    let parents: Vec<Option<u16>> = skeleton.joints.iter().map(|joint| joint.parent).collect();
    let values: Vec<Option<u16>> = walker.joints().iter().map(|joint| joint.parent).collect();
    assert_eq!(parents, values);
    for (clip, values) in ["idle", "walk", "wave"].iter().zip(walker.clips()) {
        let (bytes, dependencies) = load(&format!("characters/walker.{clip}.render-clip"));
        let clip = RenderClipLoader.load(bytes, dependencies).unwrap();
        let frames = if values.looping { values.keys - 1 } else { values.keys };
        assert_eq!((clip.frames, clip.looping), (frames, values.looping));
    }
    let (bytes, dependencies) = load("characters/walker.skeleton");
    let sim = SkeletonLoader.load(bytes, dependencies).unwrap();
    let roles: Vec<BoneRole> = sim.bones.iter().map(|bone| bone.role).collect();
    assert_eq!(
        roles,
        [
            BoneRole::Hips,
            BoneRole::Spine,
            BoneRole::Head,
            BoneRole::HandLeft,
            BoneRole::HandRight,
            BoneRole::FootLeft,
            BoneRole::FootRight,
        ]
    );
    assert!(sim.bones.iter().all(|bone| bone.body.is_none()));
    assert!(sim.sockets.is_empty());
    println!(
        "the walker: {} vertices, {} triangles, radius {} m",
        mesh.vertices.len(),
        mesh.indices.len() / 3,
        mesh.radius
    );
}

/// The sim skeleton's row: name, ID, version and bone count, as `Character::cook()` publishes
/// it.
const SIM_SKELETON: (&str, u64, u64, usize) =
    ("characters/walker.skeleton", SKELETON_ID, 0x6a8a_cee6_4b9f_65c6, 7);
const SKELETON_ID: u64 = 0x4696_3391_7ee6_a56c;

/// The machine's row: name, ID and version.
const MACHINE: (&str, u64, u64) =
    ("characters/walker.state-machine", 0x1d11_f1aa_a80c_0f9e, 0xd935_f343_df6e_a8ad);

/// A state's row, by index: its key's name; its clip's name, ID and version, the clip's
/// skeleton's ID, `bones`, `frames`, `duration_ticks` and `looping`; and the name of the
/// render clip of its index.
type StateRow = (&'static str, &'static str, u64, u64, u64, u8, u32, u32, bool, &'static str);

const STATES: [StateRow; 3] = [
    (
        "idle",
        "characters/walker.idle.clip",
        0xa184_c77d_c709_f2d6,
        0xf815_bdd4_0637_a07c,
        SKELETON_ID,
        7,
        60,
        120,
        true,
        "characters/walker.idle.render-clip",
    ),
    (
        "walk",
        "characters/walker.walk.clip",
        0x3c22_5d3d_8d64_3953,
        0xd56c_5458_26f5_4aeb,
        SKELETON_ID,
        7,
        30,
        60,
        true,
        "characters/walker.walk.render-clip",
    ),
    (
        "wave",
        "characters/walker.wave.clip",
        0x656c_5cb7_9557_a495,
        0x4cf4_89c9_1601_d988,
        SKELETON_ID,
        7,
        46,
        90,
        false,
        "characters/walker.wave.render-clip",
    ),
];

/// The walker's machine, its clips and its sim skeleton against the table above: each
/// state's clip is the skeleton's, by ID and bone count, and of its render clip's frames and
/// looping; each asset loads through its loader with its header's dependencies; and one
/// store over one pack of the walker's assets, cooked and built, resolves the machine to its
/// three clips and their skeleton. The versions are golden on each host the tests run on.
#[test]
fn the_walkers_sim_assets_pin_as_one_table() {
    let walker = Character::walker();
    let cooked = walker.cook().expect("the walker cooks");
    let built = walker.sim_assets().expect("the walker's sim assets build");
    let names: Vec<&str> = built.iter().map(|(published, _)| published.name.as_str()).collect();
    assert_eq!(
        names,
        [STATES[0].1, MACHINE.0, STATES[1].1, STATES[2].1],
        "in byte order of the names"
    );
    let all: BTreeMap<&str, &(Published, CookedAsset)> =
        cooked.iter().chain(&built).map(|asset| (asset.0.name.as_str(), asset)).collect();
    let row = |name: &str| {
        let (published, asset) = all.get(name).copied().unwrap_or_else(|| panic!("{name}"));
        assert_eq!(published.id, AssetId::from_name(name), "{name}");
        assert_eq!(published.version, asset.version(), "{name}");
        (published.id.to_bits(), published.version.to_bits(), asset)
    };
    let printed = |name: &str| {
        let (id, version, _) = row(name);
        println!("{name}: ID {id:#018x}, version {version:#018x}");
    };
    for name in [SIM_SKELETON.0, MACHINE.0, STATES[0].1, STATES[1].1, STATES[2].1] {
        printed(name);
    }

    let (id, version, asset) = row(SIM_SKELETON.0);
    assert_eq!((id, version), (SIM_SKELETON.1, SIM_SKELETON.2), "{}", SIM_SKELETON.0);
    let skeleton = SkeletonLoader.load(&asset.bytes, asset.header.dependencies()).unwrap();
    assert_eq!(skeleton.bones.len(), SIM_SKELETON.3);

    let (id, version, asset) = row(MACHINE.0);
    assert_eq!((id, version), (MACHINE.1, MACHINE.2), "{}", MACHINE.0);
    let machine = StateMachineLoader.load(&asset.bytes, asset.header.dependencies()).unwrap();
    assert_eq!(machine.states.len(), STATES.len());
    for (index, (state, expected)) in machine.states.iter().zip(STATES).enumerate() {
        let (
            key,
            clip_name,
            clip_id,
            clip_version,
            skeleton_id,
            bones,
            frames,
            ticks,
            looping,
            render,
        ) = expected;
        assert_eq!(state.key, StateKey::from_name(key), "state {index}");
        assert_eq!(state.clip.id().to_bits(), clip_id, "state {index}");
        let (id, version, asset) = row(clip_name);
        assert_eq!((id, version), (clip_id, clip_version), "{clip_name}");
        let clip = ClipLoader.load(&asset.bytes, asset.header.dependencies()).unwrap();
        let fields = (clip.skeleton.id().to_bits(), clip.bones, clip.frames, clip.duration_ticks);
        assert_eq!(fields, (skeleton_id, bones, frames, ticks), "{clip_name}");
        assert_eq!(clip.looping, looping, "{clip_name}");
        // The clip is the skeleton's, by ID and by bone count.
        assert_eq!(clip.skeleton.id(), AssetId::from_name(SIM_SKELETON.0), "{clip_name}");
        assert_eq!(usize::from(clip.bones), skeleton.bones.len(), "{clip_name}");
        // A state's render clip loops where its sim clip does, of its frames.
        let (_, _, render) = row(render);
        let render = RenderClipLoader.load(&render.bytes, render.header.dependencies()).unwrap();
        assert_eq!((render.frames, render.looping), (clip.frames, clip.looping), "{clip_name}");
    }

    // One closure: the machine resolves to its clips and their skeleton, and to nothing else.
    let dir = fresh("table");
    std::fs::create_dir_all(&dir).unwrap();
    let mut pack = PackBuilder::new();
    for (published, asset) in all.values() {
        pack.add(published.id, asset, Storage::Raw).unwrap();
    }
    let path = dir.join("walker.pack");
    std::fs::write(&path, pack.finish().unwrap()).unwrap();
    let executor = Executor::builder().frame_workers(1).background_workers(1).build().unwrap();
    let platform = executor.platform().as_ref();
    let io = Io::start(platform, IoConfig::for_platform(platform)).unwrap();
    let loaders = [
        ErasedLoader::new(StateMachineLoader),
        ErasedLoader::new(ClipLoader),
        ErasedLoader::new(SkeletonLoader),
    ];
    let pinned = {
        let store = Store::new(executor.clone(), io.clone(), loaders).unwrap();
        executor.block_on(store.mount(&path)).expect("the pack mounts");
        let machine_id = AssetId::from_name(MACHINE.0);
        store.request_newest(machine_id, LoadPriority(0));
        executor.block_on(store.settled());
        let set: AssetSet = [machine_id].into_iter().collect();
        let table = store.resolve(&set).ready().expect("the machine resolves");
        PinnedTable::pin(&store, &table).ready().expect("the machine pins")
    };
    let mut pinned: Vec<u64> =
        pinned.handles().iter().map(|handle| handle.id().to_bits()).collect();
    pinned.sort_unstable();
    let mut expected = vec![MACHINE.1, SKELETON_ID, STATES[0].2, STATES[1].2, STATES[2].2];
    expected.sort_unstable();
    assert_eq!(pinned, expected);
    io.shutdown();
    executor.shutdown();
}

/// The cooked material's base colour is three texel centres, bit for bit: the linear values
/// whose sRGB encodings are the bytes 225, 188 and 165, which `GBufferTexel::pack` and any
/// device store as those bytes. The rest of the material is what the source writes.
#[test]
fn the_walkers_colour_is_at_texel_centres() {
    let centre = |k: u8| {
        let c = f64::from(k) / 255.0;
        let base = Scalar::from_f64((c + 0.055) / 1.055);
        base.powf(Scalar::from_f64(2.4)).to_f32()
    };
    let cooked = Character::walker().cook().unwrap();
    let materials: Vec<&CookedAsset> = cooked
        .iter()
        .filter(|(_, asset)| asset.header.kind() == Material::KIND)
        .map(|(_, asset)| asset)
        .collect();
    let [material] = materials[..] else { panic!("{} materials", materials.len()) };
    let material = Material::decode(&material.bytes).unwrap();
    let bits = material.base_colour.map(f32::to_bits);
    assert_eq!(bits, [0x3f40_c0d2, 0x3f00_bd2b, 0x3ec0_a56e, 1.0f32.to_bits()]);
    assert_eq!(bits[..3], [225, 188, 165].map(|k| centre(k).to_bits()));
    assert_eq!((material.metallic, material.roughness), (0.0, 0.75));
}

/// The sim skeleton's bone parents, and each bone's chain of joints composed into its
/// samples, parent first (`README.md`, "The sim assets"): from below the parent bone's joint
/// down to the bone's own.
const CHAINS: [(Option<u8>, &[u16]); 7] = [
    (None, &[0]),
    (Some(0), &[1]),
    (Some(1), &[2, 3, 4, 5]),
    (Some(1), &[2, 3, 9, 10, 11, 12]),
    (Some(1), &[2, 3, 28, 29, 30, 31]),
    (Some(0), &[47, 48, 49]),
    (Some(0), &[51, 52, 53]),
];

/// The bones of each clip that no channel of it turns, by index: `hips`, `foot_left` and
/// `foot_right` in `idle`; `spine` in `walk`; `hips`, `spine`, `foot_left` and `foot_right`
/// in `wave`.
const AT_REST: [(&str, &[usize]); 3] =
    [("idle", &[0, 5, 6]), ("walk", &[1]), ("wave", &[0, 1, 5, 6])];

/// The chains above are the walker's: each ends at a marked joint, the bone's parent is the
/// sim skeleton's, and the chain climbs from the bone's joint to the joint below its parent
/// bone's, through no marked joint. And a bone no channel of a clip turns has, in each frame
/// of the clip, the sim skeleton's rest bit for bit.
#[test]
fn a_bone_no_channel_turns_is_at_its_rest_bit_for_bit() {
    let walker = Character::walker();
    let joints = walker.joints();
    let marked: Vec<u16> = walker.marked().iter().map(|marked| marked.joint).collect();
    let cooked = walker.cook().unwrap();
    let skeleton = cooked.iter().find(|(published, _)| published.name == SIM_SKELETON.0).unwrap();
    let skeleton = SkeletonLoader.load(&skeleton.1.bytes, &[]).unwrap();
    for (bone, (parent, chain)) in CHAINS.iter().enumerate() {
        assert_eq!(skeleton.bones[bone].parent, *parent, "bone {bone}");
        assert_eq!(chain.last(), Some(&marked[bone]), "bone {bone}");
        let top = joints[usize::from(chain[0])].parent;
        assert_eq!(top, parent.map(|parent| marked[usize::from(parent)]), "bone {bone}");
        for pair in chain.windows(2) {
            assert_eq!(joints[usize::from(pair[1])].parent, Some(pair[0]), "bone {bone}");
            assert!(!marked.contains(&pair[0]), "bone {bone}: {} is marked", pair[0]);
        }
    }

    let built = walker.sim_assets().unwrap();
    for ((name, bones), values) in AT_REST.iter().zip(walker.clips()) {
        assert_eq!(*name, values.name);
        let clip = clip(&built, &format!("characters/walker.{name}.clip"));
        for &bone in *bones {
            let chain = CHAINS[bone].1;
            assert!(
                values.channels.iter().all(|channel| !chain.contains(&channel.joint)),
                "{name}: bone {bone} is turned"
            );
            let rest = bits(skeleton.bones[bone].rest);
            for frame in 0..clip.frames as usize {
                let sample = clip.samples[frame * 7 + bone];
                assert_eq!(bits(sample), rest, "{name}: bone {bone}, frame {frame}");
            }
        }
    }
}

/// Each sample of each sim clip against a reference composed here, from the walker's values,
/// with this test's own quaternion product, its own turn of a vector (the sandwich
/// `q v q*`) and its own half turn, from the rule "The sim assets" states: within
/// `REFERENCE_BOUND` on each component. The same reference from the keys the source writes,
/// each narrowed to an `f32`, falls outside it.
///
/// The bound: a chain composes at most six poses, of unit rotations and translations below
/// 2 m. A product's component is four products and three sums, and a turned vector's is a
/// few more, each one rounding of relative size 2^-53 of magnitudes below 4; so the two
/// compositions differ by under 6 x 32 x 4 x 2^-53 < 2^-42 before the normalisation, which
/// adds two roundings more. `REFERENCE_BOUND` is 2^-40, four times that; an `f32` key is off
/// its value by up to 2^-25 of each component.
#[test]
fn each_sim_sample_matches_a_reference_composed_here() {
    let walker = Character::walker();
    let built = walker.sim_assets().unwrap();
    let mut worst = 0.0f64;
    let mut worst_narrowed = 0.0f64;
    for values in walker.clips() {
        let clip = clip(&built, &format!("characters/walker.{}.clip", values.name));
        let reference = |narrowed: bool| {
            let mut samples = Vec::new();
            for frame in 0..clip.frames as usize {
                for (bone, (_, chain)) in CHAINS.iter().enumerate() {
                    let mut pose = ([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
                    for &joint in *chain {
                        let rest = &walker.joints()[usize::from(joint)];
                        let channel = values.channels.iter().find(|channel| channel.joint == joint);
                        let rotation = channel.map_or(rest.rotation, |c| c.rotations[frame]);
                        let rotation = rotation.map(|c| {
                            if narrowed && channel.is_some() {
                                f64::from(c.to_f32())
                            } else {
                                c.to_f64()
                            }
                        });
                        let translation = rest.translation.map(Scalar::to_f64);
                        pose = (add(turn(pose.1, translation), pose.0), product(pose.1, rotation));
                    }
                    if bone == 0 {
                        // Half a turn about `+Y`: `(0, 1, 0, 0)` before the pose.
                        let [x, y, z] = pose.0;
                        pose = ([-x, y, -z], product([0.0, 1.0, 0.0, 0.0], pose.1));
                    }
                    let length = pose.1.iter().map(|c| c * c).sum::<f64>().sqrt();
                    samples.push((pose.0, pose.1.map(|c| c / length)));
                }
            }
            samples
        };
        let distance = |samples: &[([f64; 3], [f64; 4])]| {
            let mut far = 0.0f64;
            for (sample, (translation, rotation)) in clip.samples.iter().zip(samples) {
                let t = sample.translation;
                let r = sample.rotation;
                let got = [t.x, t.y, t.z, r.x, r.y, r.z, r.w].map(Scalar::to_f64);
                let want = [&translation[..], &rotation[..]].concat();
                for (got, want) in got.iter().zip(want) {
                    let gap = (got - want).abs();
                    far = if gap > far { gap } else { far };
                }
            }
            far
        };
        let here = distance(&reference(false));
        let narrowed = distance(&reference(true));
        assert!(here <= REFERENCE_BOUND, "{}: {here:e} past {REFERENCE_BOUND:e}", values.name);
        assert!(
            narrowed > REFERENCE_BOUND,
            "{}: from the f32 keys, {narrowed:e} is within the bound",
            values.name
        );
        worst = if here > worst { here } else { worst };
        worst_narrowed = if narrowed > worst_narrowed { narrowed } else { worst_narrowed };
    }
    println!(
        "the walker's sim samples: worst {worst:e} from the reference, bound {REFERENCE_BOUND:e}; \
         from the f32 keys {worst_narrowed:e}"
    );
}

/// `each_sim_sample_matches_a_reference_composed_here`'s bound, 2^-40.
const REFERENCE_BOUND: f64 = 1.0 / 1_099_511_627_776.0;

/// The walker's names, sources' and built, are distinct, as are their IDs, and none is the
/// empty ID: `cook`'s claim of a name never sees the built ones.
#[test]
fn the_walkers_names_and_ids_are_distinct() {
    let walker = Character::walker();
    let cooked = walker.cook().unwrap();
    let built = walker.sim_assets().unwrap();
    let assets: Vec<&Published> =
        cooked.iter().chain(&built).map(|(published, _)| published).collect();
    assert_eq!(assets.len(), 11);
    let names: BTreeSet<&str> = assets.iter().map(|asset| asset.name.as_str()).collect();
    let ids: BTreeSet<AssetId> = assets.iter().map(|asset| asset.id).collect();
    assert_eq!((names.len(), ids.len()), (assets.len(), assets.len()));
    assert!(!ids.contains(&AssetId::NONE));
}

/// The machine is the contract `README.md`, "The sim assets", states, field by field.
#[test]
fn the_walkers_machine_is_its_contract() {
    let built = Character::walker().sim_assets().unwrap();
    let (_, asset) = built.iter().find(|(published, _)| published.name == MACHINE.0).unwrap();
    let machine = StateMachineLoader.load(&asset.bytes, asset.header.dependencies()).unwrap();
    let state = |name: &str| State {
        key: StateKey::from_name(name),
        clip: AssetRef::new(AssetId::from_name(&format!("characters/walker.{name}.clip"))),
        speed: Scalar::ONE,
        speed_param: None,
    };
    let transition = |from: u16, to: u16, condition: Condition| Transition {
        from: Some(from),
        to,
        conditions: vec![condition],
        blend_ticks: 8,
        keep_phase: false,
        entry_phase: Phase::ZERO,
    };
    let expected = StateMachine {
        states: vec![state("idle"), state("walk"), state("wave")],
        transitions: vec![
            transition(0, 1, Condition::Flag { bit: 0, set: true }),
            transition(1, 0, Condition::Flag { bit: 0, set: false }),
            transition(0, 2, Condition::Trigger(0)),
            transition(2, 0, Condition::Finished),
        ],
        initial: 0,
    };
    assert_eq!(machine, expected);
}

/// The sim clip `name` of `built`, loaded.
fn clip(built: &[(Published, CookedAsset)], name: &str) -> Clip {
    let (_, asset) = built.iter().find(|(published, _)| published.name == name).unwrap();
    ClipLoader.load(&asset.bytes, asset.header.dependencies()).unwrap()
}

/// A pose's components' bits, so `-0.0` and `0.0` differ.
fn bits(pose: BonePose) -> [u64; 7] {
    let BonePose { translation: t, rotation: r } = pose;
    [t.x, t.y, t.z, r.x, r.y, r.z, r.w].map(|c| c.to_f64().to_bits())
}

/// The Hamilton product `a * b`, its rows written from the definition
/// `(a.w b.v + b.w a.v + a.v x b.v, a.w b.w - a.v . b.v)`.
fn product(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let (av, aw) = ([a[0], a[1], a[2]], a[3]);
    let (bv, bw) = ([b[0], b[1], b[2]], b[3]);
    let c = [
        av[1] * bv[2] - av[2] * bv[1],
        av[2] * bv[0] - av[0] * bv[2],
        av[0] * bv[1] - av[1] * bv[0],
    ];
    let dot = av[0] * bv[0] + av[1] * bv[1] + av[2] * bv[2];
    [
        aw * bv[0] + bw * av[0] + c[0],
        aw * bv[1] + bw * av[1] + c[1],
        aw * bv[2] + bw * av[2] + c[2],
        aw * bw - dot,
    ]
}

/// `v` turned by the unit rotation `q`: the vector part of `q (v, 0) q*`.
fn turn(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let conjugate = [-q[0], -q[1], -q[2], q[3]];
    let [x, y, z, _] = product(product(q, [v[0], v[1], v[2], 0.0]), conjugate);
    [x, y, z]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// An empty directory below the target's, for a test's own files.
fn fresh(name: &str) -> PathBuf {
    let dir =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scene-gen").join("characters").join(name);
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("{} not removed: {error}", dir.display()),
    }
    dir
}
