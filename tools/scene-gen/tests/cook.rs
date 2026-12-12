//! A scene's sources cook, from the directory the command wrote and in memory, to the same
//! names, IDs and versions (`README.md`, "The builder"); and each cooked mesh is the shape
//! its parameters ask for.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

use lactose_asset_api::AssetId;
use lactose_cook::{cook, cook_in_memory};
use lactose_core::ErrorKind;
use lactose_io::{Io, IoConfig};
use lactose_renderer::{Mesh, Pipeline};
use lactose_scene_gen::{Field, Level, MESHES, sources};
use lactose_task::Executor;

/// `field-500k`'s sources, its mesh sources and its scene source, cook alike from the
/// directory the command wrote and in memory; and the builder's cook is the meshes and
/// materials of that cook.
#[test]
fn the_sources_cook_alike_from_the_directory_and_in_memory() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scene-gen").join("cook");
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("{} not removed: {error}", dir.display()),
    }
    let sources = dir.join("sources");
    let run =
        Command::new(env!("CARGO_BIN_EXE_scene-gen")).arg("field-500k").arg(&sources).output();
    let run = run.expect("the command runs");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));

    let executor = Executor::builder().frame_workers(1).background_workers(1).build().unwrap();
    let platform = executor.platform().as_ref();
    let io = Io::start(platform, IoConfig::for_platform(platform)).unwrap();
    let published = executor.block_on(cook(&io, &sources, &dir.join("field.pack"), None));
    io.shutdown();
    executor.shutdown();
    let published = published.expect("the directory cooks");

    let held: BTreeMap<String, Vec<u8>> =
        Field::field_500k().sources().unwrap().into_iter().map(|s| (s.path, s.bytes)).collect();
    let in_memory = cook_in_memory(&held).expect("the sources cook in memory");
    let in_memory: Vec<_> = in_memory.into_iter().map(|(published, _)| published).collect();
    assert_eq!(in_memory, published);
    for asset in &published {
        assert_eq!(asset.id, AssetId::from_name(&asset.name), "{}", asset.name);
    }
    // A block and a baseline for each of the 144 regions, the baselines all distinct, and
    // the layout.
    let regions = published.iter().filter(|asset| asset.name.starts_with("regions/"));
    let baselines = published.iter().filter(|asset| asset.name.starts_with("region_baseline/"));
    assert_eq!([regions.count(), baselines.count()], [144, 144]);
    assert!(published.iter().any(|asset| asset.name == "region_layout"));

    let cooked = Field::field_500k().cook().expect("the mesh sources cook in memory");
    let meshes: Vec<_> = cooked.assets().iter().map(|(published, _)| published.clone()).collect();
    assert_eq!(meshes.len(), 2 * MESHES as usize, "a mesh and a material each");
    let field = published.iter().filter(|asset| asset.name.starts_with("field/"));
    assert!(field.eq(&meshes));
}

/// Each mesh has the field's levels, each level the triangles and the switch asked for, in
/// one part of the pipeline its index names.
#[test]
fn each_cooked_mesh_has_the_levels_asked_for() {
    let field = Field::field_5k();
    let cooked = field.cook().unwrap();
    let meshes: Vec<(String, Mesh)> = cooked
        .assets()
        .iter()
        .zip(cooked.handles())
        .filter(|(asset, _)| asset.0.name.ends_with(".mesh"))
        .map(|((asset, _), handle)| {
            let mesh = handle.clone().downcast::<Mesh>().expect("a mesh");
            (asset.name.clone(), (*mesh).clone())
        })
        .collect();
    assert_eq!(meshes.len(), MESHES as usize);
    for (index, (name, mesh)) in meshes.iter().enumerate() {
        assert_eq!(*name, format!("field/mesh-{index:02}.mesh"));
        assert_eq!(mesh.levels.len(), field.levels.len(), "{name}");
        let pipeline = Pipeline::new((index % 4) as u32).expect("a static mesh's pipeline");
        let mut clusters = mesh.clusters.iter();
        for (level, asked) in mesh.levels.iter().zip(&field.levels) {
            assert_eq!(level.switch.to_bits(), asked.switch.to_bits(), "{name}");
            assert_eq!(level.parts, 1, "{name}");
        }
        for (part, asked) in mesh.parts.iter().zip(&field.levels) {
            assert_eq!(part.pipeline, pipeline, "{name}");
            let triangles: u32 =
                clusters.by_ref().take(part.clusters as usize).map(|c| c.triangles).sum();
            assert_eq!(triangles, asked.triangles, "{name}");
        }
        assert!(mesh.radius > 0.6 && mesh.radius < 1.4 + 1e-3, "{name}: {}", mesh.radius);
    }
}

/// A level past 65,535 vertices: its indices are 32-bit, and it cooks.
#[test]
fn a_level_past_sixteen_bit_indices_cooks() {
    let level = Level { triangles: 131_072, switch: 0.0 };
    let field = Field { levels: vec![level], ..Field::field_5k() };
    let cooked = field.cook().expect("a level of 32-bit indices cooks");
    let (asset, handle) = cooked
        .assets()
        .iter()
        .zip(cooked.handles())
        .find(|(asset, _)| asset.0.name.ends_with(".mesh"))
        .expect("a mesh");
    let mesh = handle.clone().downcast::<Mesh>().expect("a mesh");
    let triangles: u32 = mesh.clusters.iter().map(|cluster| cluster.triangles).sum();
    assert_eq!(triangles, level.triangles, "{}", asset.0.name);
}

/// The field's sources beside a file `field`, which is the directory of each of them, and a
/// file `field-x`, which sorts between `field` and `field/`: what no directory holds.
#[test]
fn the_sources_beside_a_file_named_as_their_directory_are_refused() {
    let held: BTreeMap<String, Vec<u8>> =
        sources("field-5k").unwrap().into_iter().map(|s| (s.path, s.bytes)).collect();
    for extra in [&["field"][..], &["field", "field-x"]] {
        let mut files = held.clone();
        files.extend(extra.iter().map(|path| ((*path).to_owned(), b"x".to_vec())));
        let error = cook_in_memory(&files).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{extra:?}: {error}");
    }
}
