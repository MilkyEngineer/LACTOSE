//! The scene `wall` (`README.md`, "The wall"): the command writes its sources, and each of
//! its two regions cooks to one collision under its name, golden, within the density rule.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

use lactose_asset::RegionBaseline;
use lactose_asset_api::{Asset as _, AssetId, CookedAsset};
use lactose_bundle::{Baseline, RegionLayout};
use lactose_cook::cook_in_memory;
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{CollisionMesh, DENSITY_EDGE, DENSITY_LIMIT, MeshSource, density_count};
use lactose_renderer::Mesh;
use lactose_scene_gen::{SCENES, sources};

/// The scene's sources cooked in memory: each asset by its name.
fn cooked() -> BTreeMap<String, CookedAsset> {
    let held = sources("wall").unwrap().into_iter().map(|s| (s.path, s.bytes)).collect();
    let cooked = cook_in_memory(&held).expect("the scene's sources cook");
    cooked.into_iter().map(|(published, asset)| (published.name, asset)).collect()
}

/// Each region, the floor's and the wall's at (0, 0) and the floor's at (1, 0), cooks to one
/// collision under `regions/<ID>.collision`, in its asset set and golden: the floor's two
/// triangles, and at (0, 0) the wall's twelve after them, each within the density rule. Both
/// meshes are drawn too.
#[test]
fn each_region_of_the_wall_cooks_to_one_collision() {
    assert!(SCENES.contains(&"wall"));
    let assets = cooked();
    let layout = RegionLayout::decode(&assets[RegionLayout::NAME].bytes).unwrap();
    let cells: Vec<[i32; 2]> = layout.entries().iter().map(|entry| [entry.x, entry.y]).collect();
    assert_eq!(cells, [[0, 0], [1, 0]]);
    for name in ["wall/floor.mesh", "wall/wall.mesh"] {
        assert_eq!(assets[name].header.kind(), Mesh::KIND, "{name} is drawn");
    }
    let collisions = assets.values().filter(|asset| asset.header.kind() == CollisionMesh::KIND);
    assert_eq!(collisions.count(), 2, "one a region");

    let mut goldens = Vec::new();
    for entry in layout.entries() {
        let name = format!("regions/{:016x}.collision", entry.region);
        let cooked = &assets[&name];
        let baseline =
            Baseline::decode(&assets[&RegionBaseline::name(entry.baseline)].bytes).unwrap();
        assert!(
            baseline.assets().contains(AssetId::from_name(&name)),
            "{name} in its region's asset set"
        );
        let mesh = MeshSource::decode(&cooked.bytes).unwrap();
        let walled = [entry.x, entry.y] == [0, 0];
        assert_eq!(mesh.triangles.len(), if walled { 14 } else { 2 }, "{name}");
        let count = density_count(&mesh, DENSITY_EDGE, DENSITY_LIMIT);
        assert!(count.boxes <= DENSITY_LIMIT, "{name}: {count:?}");
        // The floor is the first piece: its corners are the region's cell's.
        let low =
            mesh.vertices.iter().fold(Vec3::splat(Scalar::from_f64(1e9)), |low, v| low.min(*v));
        let x = Scalar::from_f64(32.0 * f64::from(entry.x));
        assert_eq!(low, Vec3::new(x, Scalar::ZERO, Scalar::ZERO), "{name}");
        goldens.push(format!("{name} {:#018x}", cooked.version().to_bits()));
    }
    assert_eq!(
        goldens,
        [
            "regions/cfca96a52c1747b9.collision 0x7976e90203a51fe6",
            "regions/ede79c8d42afd469.collision 0x396a359078d64851",
        ]
    );
}

/// The command writes each source of `wall`, and nothing else, byte for byte.
#[test]
fn the_command_writes_each_source_of_the_wall() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scene-gen").join("wall");
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("{} not removed: {error}", dir.display()),
    }
    let run = Command::new(env!("CARGO_BIN_EXE_scene-gen")).arg("wall").arg(&dir).output();
    let run = run.expect("the command runs");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let expected = sources("wall").unwrap();
    let paths: Vec<&str> = expected.iter().map(|source| source.path.as_str()).collect();
    assert_eq!(
        paths,
        ["wall.scene", "wall/floor.bin", "wall/floor.gltf", "wall/wall.bin", "wall/wall.gltf"]
    );
    let printed: Vec<String> =
        String::from_utf8(run.stdout).unwrap().lines().map(str::to_owned).collect();
    assert_eq!(printed, paths);
    for source in &expected {
        let written = std::fs::read(dir.join(&source.path)).unwrap();
        assert!(written == source.bytes, "{}", source.path);
    }
    assert_eq!(std::fs::read_dir(dir.join("wall")).unwrap().count(), 4, "the mesh sources");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "the scene source and `wall`");
}
