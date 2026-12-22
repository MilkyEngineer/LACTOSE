//! The scene `walkers` (`README.md`, "The walkers"): its sources are the walker's and the
//! terrain's with one region's sets added, and it cooks to the walker's assets, the terrain's
//! tiles and collisions, and one region whose spawnable set names what a walker's row does.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use lactose_anim::{ClipLoader, SkeletonLoader, StateMachineLoader};
use lactose_asset::{PackBuilder, RegionBaseline, Storage, Store};
use lactose_asset_api::{
    AssetCatalog, AssetId, AssetSet, CookedAsset, ErasedLoader, LoadPriority, PinnedTable,
    Readiness,
};
use lactose_bundle::{Baseline, LayoutEntry, RegionLayout};
use lactose_cook::{Published, cook_in_memory};
use lactose_core::ErrorKind;
use lactose_io::{Io, IoConfig};
use lactose_presentation::{RenderClipLoader, RenderSkeletonLoader};
use lactose_renderer::{MaterialLoader, MeshLoader};
use lactose_scene_gen::{Character, SCENES, Walkers, pack, sources};
use lactose_task::Executor;

/// The first thirty digits of each scene's GUID and of its regions': `README.md`.
const TERRAIN: &str = "7465727261696e0000000000000000";
const WALKERS: &str = "77616c6b6572730000000000000000";

fn text(scene: &str, path: &str) -> String {
    let sources = sources(scene).unwrap();
    let source = sources.into_iter().find(|source| source.path == path).expect("the source");
    String::from_utf8(source.bytes).unwrap()
}

/// The walker's two files are `characters`' and the heights file `terrain`'s, byte for byte,
/// and the scene source is `terrain`'s with three changes: the GUIDs, the one mesh, and the
/// region at (0, 0), whose `spawnable` lists the mesh and whose `assets` names the skeleton
/// and the state machine.
#[test]
fn the_sources_are_the_walkers_and_the_terrains() {
    assert!(SCENES.contains(&"walkers"));
    let walkers = sources("walkers").unwrap();
    assert_eq!(walkers, Walkers::sources());
    let paths: Vec<&str> = walkers.iter().map(|source| source.path.as_str()).collect();
    let [bin, gltf] = ["characters/walker.bin", "characters/walker.gltf"];
    assert_eq!(paths, [bin, gltf, "terrain/heights.heightfield", "walkers.scene"]);
    assert_eq!(walkers[..2], sources("characters").unwrap()[..]);
    assert_eq!(walkers[2], sources("terrain").unwrap()[1]);

    let terrain = text("terrain", "terrain.scene");
    assert_eq!(terrain.matches(TERRAIN).count(), 17, "the scene's GUID and sixteen regions'");
    let home = "\"cell\":[0,0],\"seed\":11,\"spawnable\":[";
    assert_eq!(terrain.matches(home).count(), 1);
    let held = format!(
        "{home}0],\"assets\":[\"characters/walker.skeleton\",\"characters/walker.state-machine\"]"
    );
    let expected = terrain
        .replace(TERRAIN, WALKERS)
        .replace("\"meshes\":[]", "\"meshes\":[\"characters/walker.gltf\"]")
        .replace(&format!("{home}]"), &held);
    assert_eq!(text("walkers", "walkers.scene"), expected);
}

/// The cooked assets of `cooked`, by name.
fn by_name(cooked: Vec<(Published, CookedAsset)>) -> BTreeMap<String, CookedAsset> {
    cooked.into_iter().map(|(published, asset)| (published.name, asset)).collect()
}

/// The layout's entry at `cell`, and its baseline.
fn region(assets: &BTreeMap<String, CookedAsset>, cell: [i32; 2]) -> (LayoutEntry, Baseline) {
    let layout = RegionLayout::decode(&assets[RegionLayout::NAME].bytes).unwrap();
    let entry = layout.entries().iter().find(|entry| [entry.x, entry.y] == cell);
    let entry = *entry.expect("a region at the cell");
    let baseline = Baseline::decode(&assets[&RegionBaseline::name(entry.baseline)].bytes);
    (entry, baseline.unwrap())
}

/// The scene cooks to the walker's assets, equal to `Character::cook()`'s name for name and
/// byte for byte, and to `terrain`'s tiles and collisions, region for region of the cells,
/// under region IDs no region of `terrain` has. The walkers' region alone has a spawnable set:
/// the mesh, the skeleton and the machine. `Walkers::cook()` and `sim_assets()` together hold
/// each asset a region names and each one's dependencies.
#[test]
fn the_scene_cooks_to_the_walker_and_the_terrain() {
    let assets = by_name(Walkers::cook().unwrap());
    let walker = by_name(Character::walker().cook().unwrap());
    let cooked: BTreeMap<String, CookedAsset> = assets
        .iter()
        .filter(|(name, _)| name.starts_with("characters/"))
        .map(|(name, asset)| (name.clone(), asset.clone()))
        .collect();
    let names: Vec<&String> = cooked.keys().collect();
    assert_eq!(names, walker.keys().collect::<Vec<_>>());
    for (name, asset) in &cooked {
        assert!(*asset == walker[name], "{name} is not `Character::cook()`'s");
    }

    let terrain: BTreeMap<String, Vec<u8>> =
        sources("terrain").unwrap().into_iter().map(|s| (s.path, s.bytes)).collect();
    let terrain = by_name(cook_in_memory(&terrain).unwrap());
    let layout = RegionLayout::decode(&terrain[RegionLayout::NAME].bytes).unwrap();
    assert_eq!(layout.entries().len(), 16);
    let mut held: AssetSet = AssetSet::new();
    for theirs in layout.entries() {
        let cell = [theirs.x, theirs.y];
        let (entry, baseline) = region(&assets, cell);
        assert!(layout.entry(entry.region).is_none(), "{cell:?} has an ID of `terrain`'s");
        assert_eq!(entry.seed, theirs.seed);
        for part in ["block", "collision", "heights"] {
            let bytes = |assets: &BTreeMap<String, CookedAsset>, region: u64| {
                assets[&format!("regions/{region:016x}.{part}")].bytes.clone()
            };
            let equal = bytes(&assets, entry.region) == bytes(&terrain, theirs.region);
            assert!(equal, "the {part} of {cell:?}");
        }
        assert!(baseline.archetypes().is_empty(), "no placement, no row");
        let walkers = cell == Walkers::CELL;
        assert_eq!(walkers, entry.region == Walkers::region(), "{cell:?}");
        let named = [
            "characters/walker.mesh",
            "characters/walker.skeleton",
            "characters/walker.state-machine",
        ];
        let named = named.map(AssetId::from_name).into_iter().filter(|_| walkers);
        assert_eq!(baseline.spawnable(), &named.collect::<AssetSet>(), "{cell:?}");
        for id in baseline.assets().iter().chain(baseline.spawnable().iter()) {
            held.insert(id);
        }
    }

    let sim = Walkers::sim_assets().unwrap();
    assert!(sim == Character::walker().sim_assets().unwrap());
    let sim = by_name(sim);
    assert!(sim.keys().all(|name| !assets.contains_key(name)), "an asset the cook holds");
    let all: BTreeMap<AssetId, &CookedAsset> =
        assets.iter().chain(&sim).map(|(name, asset)| (AssetId::from_name(name), asset)).collect();
    for id in held.iter() {
        let asset = all.get(&id).expect("an asset a region names");
        for dependency in asset.header.dependencies() {
            assert!(all.contains_key(dependency), "a dependency of {id:?}");
        }
    }
}

/// The side the scene source writes is the value a test reads.
#[test]
fn the_side_is_the_scene_sources() {
    let side = format!("\"side\":{},", Walkers::SIDE);
    assert!(text("walkers", "walkers.scene").contains(&side));
}

/// An empty directory of this binary's, `name`.
fn fresh(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scene-gen-walkers").join(name);
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("{} not removed: {error}", dir.display()),
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Removes `dir`, a [`fresh`] directory, and the binary's own once it holds no other.
fn cleared(dir: &Path) {
    std::fs::remove_dir_all(dir).unwrap();
    let _ = dir.parent().map(std::fs::remove_dir);
}

fn command(arguments: &[&str], path: &Path) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_scene-gen"));
    command.args(arguments).arg(path).output().expect("the command runs")
}

/// `scene-gen --pack walkers` writes one pack, over an older one and with nothing beside it,
/// that is `sim_assets()`, asset for asset and byte for byte. A store that mounts it beside the
/// pack the scene cooks to resolves the walkers' region's set and pins it, each asset of the
/// pack at the version built, which hashes its bytes; without it the set is `NotFound`.
#[test]
fn the_command_packs_what_no_source_holds() {
    let dir = fresh("pack");
    let written = dir.join("below").join("walkers-sim.pack");
    for _ in 0..2 {
        let run = command(&["--pack", "walkers"], &written);
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        assert!(run.stdout.is_empty() && run.stderr.is_empty());
    }
    let beside: Vec<_> = std::fs::read_dir(written.parent().unwrap()).unwrap().collect();
    assert_eq!(beside.len(), 1, "{beside:?}");
    let packed = |assets: &[(Published, CookedAsset)]| {
        let mut builder = PackBuilder::new();
        for (published, asset) in assets {
            builder.add(published.id, asset, Storage::Raw).unwrap();
        }
        builder.finish().unwrap()
    };
    let sim = Walkers::sim_assets().unwrap();
    assert_eq!(sim.len(), 4);
    let bytes = std::fs::read(&written).unwrap();
    assert!(bytes == packed(&sim), "the pack is not `sim_assets()`");
    assert!(bytes == pack("walkers").unwrap() && bytes == pack("characters").unwrap());

    let cooked = Walkers::cook().unwrap();
    let scene = dir.join("walkers.pack");
    std::fs::write(&scene, packed(&cooked)).unwrap();
    let set = region(&by_name(cooked), Walkers::CELL).1.spawnable().clone();

    let executor = Executor::builder().frame_workers(1).background_workers(1).build().unwrap();
    let platform = executor.platform().as_ref();
    let io = Io::start(platform, IoConfig::for_platform(platform)).unwrap();
    let store = |packs: &[&Path]| {
        let loaders = [
            ErasedLoader::new(MeshLoader),
            ErasedLoader::new(MaterialLoader),
            ErasedLoader::new(SkeletonLoader),
            ErasedLoader::new(ClipLoader),
            ErasedLoader::new(StateMachineLoader),
            ErasedLoader::new(RenderSkeletonLoader),
            ErasedLoader::new(RenderClipLoader),
        ];
        let store = Store::new(executor.clone(), io.clone(), loaders).unwrap();
        for pack in packs {
            executor.block_on(store.mount(pack)).expect("the pack mounts");
        }
        for id in set.iter() {
            store.request_newest(id, LoadPriority(0));
        }
        executor.block_on(store.settled());
        store
    };
    {
        let store = store(&[&scene, &written]);
        let table = store.resolve(&set).ready().expect("every asset the region names");
        PinnedTable::pin(&store, &table).ready().expect("the region's set pins");
        for (published, _) in &sim {
            let held = store.newest(published.id).ready();
            let held = held.unwrap_or_else(|| panic!("{} is not reached", published.name));
            assert_eq!(held.version(), published.version, "{}", published.name);
        }
    }
    {
        let store = store(&[&scene]);
        let Readiness::Failed(error) = store.resolve(&set) else { panic!("no pack holds it") };
        assert_eq!(error.kind, ErrorKind::NotFound, "{error:?}");
    }
    io.shutdown();
    executor.shutdown();
    cleared(&dir);
}

/// A scene whose assets are all cooked, and a name that is no scene's, exit 1 with a message
/// and write nothing; a missing argument exits 2 with the usage.
#[test]
fn a_scene_with_nothing_to_pack_is_refused() {
    let dir = fresh("refused");
    for scene in ["reduced", "terrain", "nowhere"] {
        let file = dir.join("none.pack");
        let run = command(&["--pack", scene], &file);
        assert_eq!(run.status.code(), Some(1), "{scene}");
        let message = String::from_utf8(run.stderr).unwrap();
        assert!(message.starts_with("scene-gen: ") && message.contains(scene), "{message}");
        assert!(!file.exists(), "{scene}");
    }
    let run = command(&["--pack"], &dir);
    assert_eq!(run.status.code(), Some(2));
    assert!(String::from_utf8(run.stderr).unwrap().contains("--pack SCENE PACK"));
    let run = command(&["--pack", "walkers", "one"], &dir);
    assert_eq!(run.status.code(), Some(2));
    cleared(&dir);
}
