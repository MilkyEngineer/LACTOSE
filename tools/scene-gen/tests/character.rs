//! The scene `characters` (`README.md`, "The characters"): the walker's tree, its sources as
//! the command writes them, and its cook, from the directory and in memory, to the kinds the
//! README lists, each loaded through its loader.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

use lactose_anim::{BoneRole, Skeleton, SkeletonLoader};
use lactose_asset_api::{Asset, AssetId, Loader};
use lactose_cook::cook;
use lactose_io::{Io, IoConfig};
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
