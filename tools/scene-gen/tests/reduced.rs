//! The scene `reduced` (`README.md`, "The reduced scene"): the command writes its sources, and
//! they cook to one region's block of the 64 placements stated, of four quads that face +z,
//! each with its emissive material.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

use lactose_asset::RegionBaseline;
use lactose_asset_api::{AssetId, AssetRef, CookedAsset};
use lactose_bundle::{Baseline, RegionLayout};
use lactose_cook::cook_in_memory;
use lactose_renderer::{Material, Mesh, Pipeline, StaticBlock};
use lactose_scene_gen::{SCENES, sources};

/// Each kind's mesh, emissive colour and half edge, by the number a placement's kind is.
const KINDS: [(&str, [f32; 3], f32); 4] = [
    ("reduced/red", [1.0, 0.0, 0.0], 0.35),
    ("reduced/cyan", [0.0, 1.0, 1.0], 0.28),
    ("reduced/yellow", [1.0, 1.0, 0.0], 0.35),
    ("reduced/blue", [0.0, 0.0, 1.0], 0.28),
];

/// The scene's sources cooked in memory: each asset by its name.
fn cooked() -> BTreeMap<String, CookedAsset> {
    let held = sources("reduced").unwrap().into_iter().map(|s| (s.path, s.bytes)).collect();
    let cooked = cook_in_memory(&held).expect("the scene's sources cook");
    cooked.into_iter().map(|(published, asset)| (published.name, asset)).collect()
}

/// One region, at (0, 0), whose block holds the 64 placements in order, each kind
/// `(column + 2 * row) % 4` of the row and the column at its index, 1.2 m a column from x = 0
/// and 0.8 m a row from the top, in the plane z = 0 but for the nearer one. Each mesh is two
/// triangles counter-clockwise about +z, one-sided and opaque, of a material black but for
/// its emissive colour and with no texture.
#[test]
fn the_reduced_scene_cooks_to_one_block_of_64_emissive_quads() {
    assert!(SCENES.contains(&"reduced"));
    let assets = cooked();
    let layout = RegionLayout::decode(&assets[RegionLayout::NAME].bytes).unwrap();
    let [entry] = layout.entries() else { panic!("one region: {:?}", layout.entries()) };
    assert_eq!((entry.x, entry.y), (0, 0));

    let name = format!("regions/{:016x}.block", entry.region);
    let baseline = Baseline::decode(&assets[&RegionBaseline::name(entry.baseline)].bytes).unwrap();
    assert!(baseline.assets().contains(AssetId::from_name(&name)), "{name} in the asset set");
    assert_eq!(baseline.assets().len(), 1, "a block and no more");
    let block = StaticBlock::decode(&assets[&name].bytes).unwrap();
    assert_eq!((block.meshes.len(), block.instances.len()), (4, 64));
    let mesh = |stem: &str| AssetRef::<Mesh>::new(AssetId::from_name(&format!("{stem}.mesh")));
    for (index, instance) in block.instances.iter().enumerate() {
        let (row, column) = (index / 8, index % 8);
        let kind = (column + 2 * row) % 4;
        assert_eq!(block.meshes[instance.mesh as usize], mesh(KINDS[kind].0), "{index}");
        assert_eq!((instance.scale, instance.transform.rotation), (1.0, [0.0, 0.0, 0.0, 1.0]));
        let position = instance.transform.position;
        assert_eq!(position.cell, [0; 3], "{index}");
        let (x, z) = if index == 27 { (0.8, 1.0) } else { (0.0, 0.0) };
        let expected = [column as f32 * 1.2 + x, (3.5 - row as f32) * 0.8, z];
        for (axis, (at, expected)) in position.offset.iter().zip(expected).enumerate() {
            assert!((at - expected).abs() < 1e-5, "{index}, axis {axis}: {at} for {expected}");
        }
    }

    for (stem, emissive, half) in KINDS {
        let mesh = Mesh::decode(&assets[&format!("{stem}.mesh")].bytes).unwrap();
        assert_eq!((mesh.levels.len(), mesh.parts.len(), mesh.clusters.len()), (1, 1, 1));
        assert_eq!(mesh.parts[0].pipeline, Pipeline::new(0).unwrap(), "{stem}: opaque, one-sided");
        assert_eq!((mesh.vertices.len(), mesh.indices.len(), mesh.skin.len()), (4, 6, 0));
        for vertex in &mesh.vertices {
            assert_eq!(vertex.normal, [0.0, 0.0, 1.0], "{stem}");
            assert_eq!(vertex.position.map(f32::abs), [half, half, 0.0], "{stem}");
        }
        for corners in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = [0, 1, 2].map(|k| mesh.vertices[usize::from(corners[k])].position);
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            assert!(area > 0.0, "{stem}: counter-clockwise about +z");
        }
        let [material] = mesh.materials[..] else { panic!("{stem}: one material") };
        assert_eq!(material.id(), AssetId::from_name(&format!("{stem}.0.material")));
        let material = Material::decode(&assets[&format!("{stem}.0.material")].bytes).unwrap();
        assert_eq!((material.base_colour, material.emissive), ([0.0, 0.0, 0.0, 1.0], emissive));
        assert!(material.textures.iter().all(Option::is_none), "{stem}");
    }
}

/// The command writes each source of `reduced`, and nothing else, byte for byte.
#[test]
fn the_command_writes_each_source_of_the_reduced_scene() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scene-gen").join("reduced");
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("{} not removed: {error}", dir.display()),
    }
    let run = Command::new(env!("CARGO_BIN_EXE_scene-gen")).arg("reduced").arg(&dir).output();
    let run = run.expect("the command runs");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let expected = sources("reduced").unwrap();
    let paths: Vec<&str> = expected.iter().map(|source| source.path.as_str()).collect();
    assert_eq!(paths.len(), 9, "the scene source, and each mesh's document and buffer");
    let printed: Vec<String> =
        String::from_utf8(run.stdout).unwrap().lines().map(str::to_owned).collect();
    assert_eq!(printed, paths);
    for source in &expected {
        let written = std::fs::read(dir.join(&source.path)).unwrap();
        assert!(written == source.bytes, "{}", source.path);
    }
    assert_eq!(std::fs::read_dir(dir.join("reduced")).unwrap().count(), 8, "the mesh sources");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "the scene source and `reduced`");
}
