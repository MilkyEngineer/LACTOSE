//! A scene source's terrain (`README.md`, "The scene source" and "The step from a scene
//! source to its regions"; `crates/terrain/README.md`, "The two parts"): each region's height
//! tile and the terrain's piece of its collision, after the scenery's, and each refusal of the
//! heights file and of the `terrain` key.

use std::collections::BTreeMap;

use lactose_asset::RegionBaseline;
use lactose_asset_api::{Asset as _, AssetId, AssetSet, CookedAsset};
use lactose_bundle::{Baseline, RegionLayout};
use lactose_cook::{collision_export, cook_in_memory};
use lactose_core::{ErrorKind, xxh64};
use lactose_ecs::RegionId;
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{MeshSource, collision_name};
use lactose_renderer::Mesh;
use lactose_terrain::{HeightSource, HeightTile, tile_name};
use serde_json::{Value, json};

use crate::common::Gltf;
use crate::mesh::grid_primitive;

const SCENE: &str = "000102030405060708090a0b0c0d0e0f";
/// The region at (0, 0), which the heights cover and the slab stands in.
const EAST: &str = "4444444444444444444444444444444d";
/// The region at (1, 0), which the heights cover and nothing stands in.
const FAR: &str = "5555555555555555555555555555555e";
/// The region at (-1, 0), which the heights do not cover and the slab stands in.
const WEST: &str = "6666666666666666666666666666666f";
const HEIGHTS: &str = "terrain/heights.heightfield";

fn region(text: &str) -> RegionId {
    RegionId(xxh64(&u128::from_str_radix(text, 16).unwrap().to_be_bytes(), 0))
}

/// Heights over the cells (0, 0) and (1, 0) of side 32: 65 by 33 samples from the origin,
/// within a metre and a quarter of zero, with a `-0.0` at (5, 5), which the cut writes `0.0`.
fn heights() -> HeightSource {
    let samples = (0..33u32)
        .flat_map(|z| (0..65u32).map(move |x| (x, z)))
        .map(
            |(x, z)| {
                if (x, z) == (5, 5) { -0.0 } else { ((x * 7 + z * 13) % 11) as f32 / 8.0 - 0.5 }
            },
        )
        .collect();
    HeightSource::new([0, 0], [64, 32], samples).unwrap()
}

/// A source of one mesh node drawing a square metre in the plane y = 0 cut in two
/// triangles, with no material: `slab.gltf`.
fn slab() -> Vec<(String, Vec<u8>)> {
    let mut gltf = Gltf::default();
    let primitive = grid_primitive(&mut gltf, 1, None);
    gltf.json["meshes"] = json!([{ "primitives": [primitive] }]);
    gltf.json["nodes"] = json!([{ "mesh": 0 }]);
    gltf.files("slab")
}

/// Three regions of 32 m, the slab listed under `collision` and placed in `EAST` and in
/// `WEST`, and the terrain naming [`HEIGHTS`].
fn scene() -> Value {
    json!({
        "scene": SCENE,
        "side": 32,
        "meshes": ["slab.gltf"],
        "collision": [0],
        "terrain": { "heights": HEIGHTS },
        "regions": [
            { "guid": EAST, "cell": [0, 0], "seed": 1, "spawnable": [] },
            { "guid": FAR, "cell": [1, 0], "seed": 2, "spawnable": [] },
            { "guid": WEST, "cell": [-1, 0], "seed": 3, "spawnable": [] },
        ],
        "placements": [
            { "mesh": 0, "translation": [5, 1, 6], "rotation": [0, 0, 0, 1], "scale": 1 },
            { "mesh": 0, "translation": [-20, 0, 10], "rotation": [0, 0, 0, 1], "scale": 1 },
        ],
    })
}

/// The slab, `scene` written as JSON and `heights` under [`HEIGHTS`].
fn files(scene: &[u8], heights: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut files: BTreeMap<String, Vec<u8>> = slab().into_iter().collect();
    files.insert("world.scene".to_owned(), scene.to_vec());
    files.insert(HEIGHTS.to_owned(), heights.to_vec());
    files
}

fn cooked() -> BTreeMap<String, CookedAsset> {
    let files = files(&serde_json::to_vec(&scene()).unwrap(), &heights().encode());
    let cooked = cook_in_memory(&files).unwrap();
    cooked.into_iter().map(|(published, asset)| (published.name, asset)).collect()
}

/// `mesh`'s cooked bytes.
fn encoded(mesh: &MeshSource) -> Vec<u8> {
    let mut bytes = Vec::new();
    mesh.encode(&mut bytes).unwrap();
    bytes
}

/// `pieces` concatenated, each one's indices offset by the vertices before it.
fn concatenated(pieces: &[&MeshSource]) -> MeshSource {
    let mut mesh = MeshSource::default();
    for piece in pieces {
        let offset = u32::try_from(mesh.vertices.len()).unwrap();
        mesh.triangles.extend(piece.triangles.iter().map(|t| t.map(|i| i + offset)));
        mesh.vertices.extend(&piece.vertices);
    }
    mesh
}

/// Each covered region cooks to its tile, `HeightSource::tile` of the heights, under its
/// name, of no dependency and in its asset set; and to its collision, the slab's placed export
/// and then the tile's export where the slab stands, the tile's export alone where nothing
/// does. The region the heights do not cover has no tile, and its collision is the slab's
/// alone. Each is checked by its bytes, and their versions are golden.
#[test]
fn the_regions_cook_to_their_tiles_and_their_collisions() {
    let assets = cooked();
    let heights = heights();
    let slab = collision_export(&Mesh::decode(&assets["slab.mesh"].bytes).unwrap());
    let moved = |export: &MeshSource, x: f64, y: f64, z: f64| {
        let by = Vec3::new(Scalar::from_f64(x), Scalar::from_f64(y), Scalar::from_f64(z));
        MeshSource {
            vertices: export.vertices.iter().map(|&vertex| vertex + by).collect(),
            ..export.clone()
        }
    };
    let layout = RegionLayout::decode(&assets[RegionLayout::NAME].bytes).unwrap();
    let mut versions = Vec::new();
    for (guid, cell, scenery) in [
        (EAST, [0, 0], Some(moved(&slab, 5.0, 1.0, 6.0))),
        (FAR, [1, 0], None),
        (WEST, [-1, 0], Some(moved(&slab, -20.0, 0.0, 10.0))),
    ] {
        let id = region(guid);
        let tile = heights.tile(cell, 32).unwrap();
        let mut set = vec![AssetId::from_name(&format!("regions/{:016x}.block", id.0))];
        match &tile {
            Some(tile) => {
                let cooked = &assets[&tile_name(id)];
                assert_eq!(cooked.header.kind(), HeightTile::KIND);
                assert_eq!(cooked.header.format_version(), HeightTile::FORMAT_VERSION);
                assert!(cooked.header.dependencies().is_empty());
                assert_eq!(cooked.bytes, tile.encode(), "the tile of {cell:?}");
                set.push(AssetId::from_name(&tile_name(id)));
                versions.push(format!("{} {:#018x}", tile_name(id), cooked.version().to_bits()));
            }
            None => assert!(!assets.contains_key(&tile_name(id)), "{cell:?} has no tile"),
        }
        let terrain = tile.as_ref().map(HeightTile::collision);
        let pieces: Vec<&MeshSource> = scenery.iter().chain(&terrain).collect();
        let cooked = &assets[&collision_name(id)];
        assert_eq!(cooked.bytes, encoded(&concatenated(&pieces)), "the collision of {cell:?}");
        set.push(AssetId::from_name(&collision_name(id)));
        versions.push(format!("{} {:#018x}", collision_name(id), cooked.version().to_bits()));

        let entry = layout.entry(id.0).unwrap();
        let baseline =
            Baseline::decode(&assets[&RegionBaseline::name(entry.baseline)].bytes).unwrap();
        assert_eq!(baseline.assets(), &set.into_iter().collect::<AssetSet>(), "{cell:?}");
    }
    // The tile of (0, 0) holds the `-0.0` as `0.0`.
    let east = HeightTile::decode(&assets[&tile_name(region(EAST))].bytes).unwrap();
    assert_eq!(east.samples()[5 * 33 + 5].to_bits(), 0);

    let golden: &[&str] = &[
        "regions/b436769bc2dbf8fd.heights 0x3d1443622c813244",
        "regions/b436769bc2dbf8fd.collision 0xd2f920c11f23c55a",
        "regions/a87f7e97ff655ec2.heights 0x182b6877bf04d107",
        "regions/a87f7e97ff655ec2.collision 0x2dcb098091dc07a1",
        "regions/1ecaa714eaaaaa6d.collision 0x2da3e8f7ebeca3d3",
    ];
    assert_eq!(versions, golden);
}

/// A refusal's case: what it is, the sources, the kind and the start of the message.
type Case = (&'static str, BTreeMap<String, Vec<u8>>, ErrorKind, &'static str);

/// The scene with `edit` made to its JSON.
fn edited(edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut scene = scene();
    edit(&mut scene);
    serde_json::to_vec(&scene).unwrap()
}

/// Each refusal of a scene's terrain names the scene source's path, then the rule, with its
/// kind: a covered cell with no region; a side and a rectangle off the rule; a name off the
/// ending; a path not listed, or listed in another case; bytes that are no heights file; and
/// the `terrain` key's own refusals, as the format refuses a key elsewhere.
#[test]
fn each_refusal_names_its_rule() {
    let source = |origin: [i32; 2], extent: [u32; 2]| {
        let count = (extent[0] as usize + 1) * (extent[1] as usize + 1);
        HeightSource::new(origin, extent, vec![0.25; count]).unwrap().encode()
    };
    let heights = heights().encode();
    let renamed = |path: &str| edited(|scene| scene["terrain"]["heights"] = json!(path));
    let mut cases: Vec<Case> = vec![
        (
            "a covered cell with no region",
            files(&serde_json::to_vec(&scene()).unwrap(), &source([0, 0], [64, 64])),
            ErrorKind::InvalidData,
            "world.scene: the terrain: its heights cover the cell (0, 1), and no region of the \
             scene is at it",
        ),
        (
            "a side off the rule",
            files(&edited(|scene| scene["side"] = json!(48)), &heights),
            ErrorKind::InvalidData,
            "world.scene: the terrain: the region side 48 is not a multiple of \
             `clipmap::COARSEST`, 32",
        ),
        (
            "a side not whole",
            files(&edited(|scene| scene["side"] = json!(32.5)), &heights),
            ErrorKind::InvalidData,
            "world.scene: the terrain: the region side 32.5 is not a whole number of metres",
        ),
        (
            "an origin off the rule",
            files(&serde_json::to_vec(&scene()).unwrap(), &source([16, 0], [32, 32])),
            ErrorKind::InvalidData,
            "world.scene: the terrain: the heights' origin on x, 16, is not a multiple of the \
             region side 32",
        ),
        (
            "an extent off the rule",
            files(&serde_json::to_vec(&scene()).unwrap(), &source([0, 0], [32, 48])),
            ErrorKind::InvalidData,
            "world.scene: the terrain: the heights' extent along z, 48, is not a multiple of \
             the region side 32",
        ),
        (
            "bytes that are no heights file",
            files(&serde_json::to_vec(&scene()).unwrap(), b"heights"),
            ErrorKind::InvalidData,
            "world.scene: the terrain: a heights file of 7 bytes ends inside its head of 28",
        ),
    ];
    let mut off = files(&renamed("terrain/heights.bin"), &heights);
    off.insert("terrain/heights.bin".to_owned(), heights.clone());
    cases.push((
        "a name off the ending",
        off,
        ErrorKind::InvalidData,
        "world.scene: the terrain: its heights file `terrain/heights.bin` does not end in \
         `.heightfield`",
    ));
    cases.push((
        "a path not listed",
        files(&renamed("terrain/hills.heightfield"), &heights),
        ErrorKind::NotFound,
        "world.scene: the terrain: `terrain/hills.heightfield` is not a file below the sources",
    ));
    cases.push((
        "a path listed in another case",
        files(&renamed("terrain/Heights.heightfield"), &heights),
        ErrorKind::NotFound,
        "world.scene: the terrain: `terrain/Heights.heightfield` is not a file below the sources",
    ));
    let scene = serde_json::to_string(&scene()).unwrap();
    let key = format!("\"terrain\":{{\"heights\":\"{HEIGHTS}\"}}");
    assert!(scene.contains(&key), "{scene}");
    for (case, value, rule) in [
        ("a `null`", "null".to_owned(), "invalid type: null, expected a JSON object"),
        ("a string", format!("\"{HEIGHTS}\""), "invalid type: string"),
        ("an array", format!("[\"{HEIGHTS}\"]"), "invalid type: sequence"),
        ("no key", "{}".to_owned(), "missing field `heights`"),
        ("a `null` path", "{\"heights\":null}".to_owned(), "invalid type: null, expected a string"),
        ("a number", "{\"heights\":7}".to_owned(), "invalid type: integer `7`"),
        (
            "a second key",
            format!("{{\"heights\":\"{HEIGHTS}\",\"seed\":7}}"),
            "unknown field `seed`, expected `heights`",
        ),
        (
            "a key twice",
            format!("{{\"heights\":\"{HEIGHTS}\",\"heights\":\"{HEIGHTS}\"}}"),
            "duplicate field `heights`",
        ),
    ] {
        let text = scene.replace(&key, &format!("\"terrain\":{value}"));
        let files = files(text.as_bytes(), &heights);
        let error = cook_in_memory(&files).err().unwrap_or_else(|| panic!("{case}: cooked"));
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{case}: {error}");
        let message = error.message();
        assert!(message.starts_with("world.scene: not the JSON of a scene source: "), "{message}");
        assert!(message.contains(rule), "{case}: `{message}` names `{rule}`");
    }
    for (case, files, kind, rule) in cases {
        let error = cook_in_memory(&files).err().unwrap_or_else(|| panic!("{case}: cooked"));
        assert_eq!(error.kind(), kind, "{case}: {error}");
        assert!(error.message().starts_with(rule), "{case}: `{}` is not `{rule}`", error.message());
    }
}

/// A scene without the key reads no heights file, though one lies beside it, and cooks no
/// tile and no terrain: its regions' collisions are the slab's alone.
#[test]
fn a_scene_without_the_key_has_no_terrain() {
    let without = edited(|scene| _ = scene.as_object_mut().unwrap().remove("terrain"));
    let cooked = cook_in_memory(&files(&without, b"not read")).unwrap();
    let kinds: Vec<_> = cooked.iter().map(|(_, asset)| asset.header.kind()).collect();
    assert!(!kinds.contains(&HeightTile::KIND), "{kinds:?}");
    let collisions = cooked.iter().filter(|(published, _)| published.name.ends_with(".collision"));
    assert_eq!(collisions.count(), 2, "EAST's and WEST's, the slab's alone");
}
