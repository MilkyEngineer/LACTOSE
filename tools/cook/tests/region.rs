//! A scene source cooked to its regions (`README.md`, "The scene source", "The step from a
//! scene source to its regions" and "The collision kind"): each region's block, collision,
//! baseline and asset sets, the layout, their golden versions, and each refusal.

use std::collections::BTreeMap;

use lactose_asset::{RegionBaseline, Store};
use lactose_asset_api::{
    Asset as _, AssetCatalog as _, AssetId, AssetRef, AssetResidency as _, AssetSet, Budgets,
    CookedAsset, ErasedLoader, IoBudget, LoadPriority, Loader as _, MemoryBudget, Readiness,
};
use lactose_bundle::{AuthoredGuid, Baseline, LayoutEntry, RegionLayout, cooked_net_id};
use lactose_cook::{collision_export, cook, cook_in_memory};
use lactose_core::{ErrorKind, xxh64};
use lactose_ecs::RegionId;
use lactose_math::{Quat, Scalar, Vec3};
use lactose_physics_api::{
    CollisionMesh, CollisionMeshLoader, DENSITY_EDGE, DENSITY_LIMIT, MeshSource, MeshSurface,
    REGION_COLLISION_BYTES, Transform, collision_asset, collision_name, density_count,
};
use lactose_present_api::{MeshInstance, RenderTransform};
use lactose_reflect::Reflect;
use lactose_renderer::{Mesh, StaticBlock, StaticInstance};
use serde_json::{Value, json};

use crate::common::{Env, Gltf, knight, knight_bin};
use crate::mesh::{grid_primitive, quad};

const SCENE: &str = "000102030405060708090a0b0c0d0e0f";
const HOME: &str = "1111111111111111111111111111111a";
const WEST: &str = "2222222222222222222222222222222b";
const KNIGHT: &str = "3333333333333333333333333333333c";

/// A quarter turn about +y as a person writes it, to four decimals: its squared length lies
/// within the block's thousandth of one and not within `Transform`'s millionth.
#[expect(clippy::approx_constant, reason = "the rounding is the point")]
const WRITTEN: f64 = 0.7071;

/// Two regions of 64 m: `HOME` at (0, 0) holds two static quads and the moving knight, and
/// `WEST` at (-1, 0) one static quad turned a quarter about +y, with the knight spawnable in
/// both.
fn scene() -> Value {
    let turned = [0.0, core::f64::consts::FRAC_1_SQRT_2, 0.0, core::f64::consts::FRAC_1_SQRT_2];
    json!({
        "scene": SCENE,
        "side": 64,
        "meshes": ["quad.gltf", "characters/knight.gltf"],
        "regions": [
            { "guid": HOME, "cell": [0, 0], "seed": 7, "spawnable": [1] },
            { "guid": WEST, "cell": [-1, 0], "seed": 9, "spawnable": [1] },
        ],
        "placements": [
            { "mesh": 0, "translation": [1, 0, 2], "rotation": [0, 0, 0, 1], "scale": 2 },
            { "guid": KNIGHT, "mesh": 1, "translation": [3, 0.5, 4], "rotation": [0, 0, 0, 1],
              "scale": 1 },
            { "mesh": 0, "translation": [-0.5, 0, 63.9], "rotation": turned, "scale": 1 },
            { "mesh": 0, "translation": [10, 0, -0.0], "rotation": [0, 0, 0, 1], "scale": 0.5 },
        ],
    })
}

fn files(scene: &Value) -> BTreeMap<String, Vec<u8>> {
    let mut files: BTreeMap<String, Vec<u8>> = quad().into_iter().collect();
    files.insert("characters/knight.gltf".to_owned(), knight());
    files.insert("characters/knight.bin".to_owned(), knight_bin());
    files.insert("world.scene".to_owned(), serde_json::to_vec(scene).unwrap());
    files
}

fn guid(text: &str) -> AuthoredGuid {
    AuthoredGuid(u128::from_str_radix(text, 16).unwrap().to_be_bytes())
}

fn region(text: &str) -> u64 {
    xxh64(&guid(text).0, 0)
}

fn transform(translation: [f64; 3], rotation: [f64; 4]) -> Transform {
    let [x, y, z] = translation.map(Scalar::from_f64);
    Transform::new(Vec3::new(x, y, z), Quat::from_array(rotation.map(Scalar::from_f64)))
}

fn instance(transform: &Transform, scale: f32) -> StaticInstance {
    StaticInstance { transform: RenderTransform::from_sim(transform), mesh: 0, scale }
}

fn cooked() -> BTreeMap<String, CookedAsset> {
    let cooked = cook_in_memory(&files(&scene())).unwrap();
    cooked.into_iter().map(|(published, asset)| (published.name, asset)).collect()
}

/// Each region's block, baseline and layout entry are what the rules make of its
/// placements, worked out here from the scene above.
#[test]
fn a_scene_source_cooks_to_each_regions_block_and_baseline_and_the_layout() {
    let assets = cooked();
    let quad = AssetId::from_name("quad.mesh");
    let knight = AssetId::from_name("characters/knight.mesh");
    let [home, west] = [HOME, WEST].map(region);
    let block = |region: u64| format!("regions/{region:016x}.block");

    let home_block = StaticBlock {
        meshes: vec![AssetRef::new(quad)],
        instances: vec![
            instance(&transform([1.0, 0.0, 2.0], [0.0, 0.0, 0.0, 1.0]), 2.0),
            instance(&transform([10.0, 0.0, -0.0], [0.0, 0.0, 0.0, 1.0]), 0.5),
        ],
    };
    let turned = [0.0, core::f64::consts::FRAC_1_SQRT_2, 0.0, core::f64::consts::FRAC_1_SQRT_2];
    let west_block = StaticBlock {
        meshes: vec![AssetRef::new(quad)],
        instances: vec![instance(&transform([-0.5, 0.0, 63.9], turned), 1.0)],
    };
    for (region, expected) in [(home, &home_block), (west, &west_block)] {
        let cooked = &assets[&block(region)];
        assert_eq!(cooked.header.dependencies(), &[quad]);
        assert_eq!(cooked.bytes, expected.encode(), "the block of {region:#018x}");
    }

    let layout = RegionLayout::decode(&assets[RegionLayout::NAME].bytes).unwrap();
    let baseline = |region: u64| {
        let entry = layout.entry(region).unwrap();
        Baseline::decode(&assets[&RegionBaseline::name(entry.baseline)].bytes).unwrap()
    };
    let set = |ids: &[AssetId]| ids.iter().copied().collect::<AssetSet>();

    let home_baseline = baseline(home);
    assert_eq!(home_baseline.assets(), &set(&[AssetId::from_name(&block(home)), knight]));
    assert!(home_baseline.spawnable().is_empty(), "the knight is in the asset set alone");
    let [archetype] = home_baseline.archetypes() else { panic!("one archetype") };
    assert_eq!(archetype.ids(), &[cooked_net_id(guid(SCENE), guid(KNIGHT), &[])]);
    let moved = transform([3.0, 0.5, 4.0], [0.0, 0.0, 0.0, 1.0]);
    let instance = MeshInstance::new(AssetRef::new(knight));
    let columns: Vec<_> =
        archetype.columns().map(|column| (column.component, column.bytes.to_vec())).collect();
    let mut expected = vec![
        (Transform::KEY, bytemuck::bytes_of(&moved).to_vec()),
        (MeshInstance::KEY, bytemuck::bytes_of(&instance).to_vec()),
    ];
    expected.sort_unstable_by_key(|(key, _)| *key);
    assert_eq!(columns, expected);

    let west_baseline = baseline(west);
    assert_eq!(west_baseline.assets(), &set(&[AssetId::from_name(&block(west))]));
    assert_eq!(west_baseline.spawnable(), &set(&[knight]));
    assert!(west_baseline.archetypes().is_empty());

    let entry = |region, x, y, seed, baseline: &Baseline| LayoutEntry {
        region,
        x,
        y,
        seed,
        baseline: baseline.content_hash(),
    };
    let mut entries = [entry(home, 0, 0, 7, &home_baseline), entry(west, -1, 0, 9, &west_baseline)];
    entries.sort_unstable_by_key(|entry| entry.region);
    assert_eq!(layout.entries(), &entries[..]);
}

/// Every asset of the region step, by its version, which hashes its header and its bytes: a
/// host whose cook writes another byte fails here.
#[test]
fn the_region_assets_are_golden() {
    let assets = cooked();
    let versions: Vec<String> = assets
        .iter()
        .filter(|(name, _)| !name.starts_with("quad") && !name.starts_with("characters/"))
        .filter(|(name, _)| !name.ends_with(".texture"))
        .map(|(name, asset)| format!("{name} {:#018x}", asset.version().to_bits()))
        .collect();
    let golden: &[&str] = &[
        "region_baseline/0ae2a3af5d8335e3 0x9ceb7a5b5bb197a8",
        "region_baseline/b9195824afe5031c 0xa25dfe121eb79268",
        "region_layout 0x30204300c8ce4afc",
        "regions/16588a15f96bd52b.block 0x1c6131b29f7fa4f3",
        "regions/92c5ed76cedb794d.block 0x1dccbbae7a077105",
    ];
    assert_eq!(versions, golden);
}

/// `value` as JSON with every object's keys, at every depth, in descending order, and spaces
/// and line breaks between its tokens.
fn reversed(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let keys: BTreeMap<&str, &Value> =
                map.iter().map(|(key, value)| (key.as_str(), value)).collect();
            let parts: Vec<String> = keys
                .iter()
                .rev()
                .map(|(key, value)| format!("{key:?} : {}", reversed(value)))
                .collect();
            format!("{{ {} }}", parts.join(" ,\n"))
        }
        Value::Array(items) => {
            format!("[ {} ]", items.iter().map(reversed).collect::<Vec<_>>().join(" , "))
        }
        other => other.to_string(),
    }
}

/// Two cooks of the scene give equal bytes, and so does the scene written with the keys of
/// each of its objects, the regions' and the placements' among them, in reverse order and
/// spaces between its tokens.
#[test]
fn a_scene_source_cooks_to_the_same_bytes_twice_in_any_key_order() {
    let first = cooked();
    assert!(first == cooked(), "two cooks differ");
    let scene = scene();
    let text = reversed(&scene) + "\n";
    // A region's keys are reversed too: its last key leads it.
    assert!(text.find("\"spawnable\"").unwrap() < text.find("\"guid\"").unwrap(), "{text}");
    let mut files = files(&scene);
    files.insert("world.scene".to_owned(), text.into_bytes());
    let second = cook_in_memory(&files).unwrap();
    let second: BTreeMap<String, CookedAsset> =
        second.into_iter().map(|(published, asset)| (published.name, asset)).collect();
    assert!(first == second);
}

#[test]
fn each_refusal_of_a_scene_source() {
    type Edit = fn(&mut Value);
    let cases: [(&str, Edit, ErrorKind, &str); 16] = [
        (
            "a placement in a cell no region is at",
            |s| s["placements"][3]["translation"][0] = json!(64),
            ErrorKind::InvalidData,
            "in a cell no region of the scene is at",
        ),
        (
            "a static placement of a mesh with bones",
            |s| s["placements"][0]["mesh"] = json!(1),
            ErrorKind::InvalidData,
            "which has bones",
        ),
        (
            "a mesh no source cooks to",
            |s| s["meshes"][0] = json!("missing.gltf"),
            ErrorKind::NotFound,
            "no source of that path cooks to a mesh",
        ),
        (
            "a mesh that is no glTF source",
            |s| s["meshes"][0] = json!("quad.bin"),
            ErrorKind::InvalidData,
            "does not end in `.gltf`",
        ),
        (
            "two regions at a cell",
            |s| s["regions"][1]["cell"] = json!([0, 0]),
            ErrorKind::InvalidData,
            "a cell another region is at",
        ),
        (
            "two regions of one GUID",
            |s| s["regions"][1]["guid"] = json!(HOME),
            ErrorKind::InvalidData,
            "is another region's",
        ),
        (
            "a spawnable mesh past the list",
            |s| s["regions"][0]["spawnable"] = json!([2]),
            ErrorKind::InvalidData,
            "its spawnable set",
        ),
        (
            "a spawnable mesh listed twice",
            |s| s["regions"][0]["spawnable"] = json!([1, 0, 1]),
            ErrorKind::InvalidData,
            "mesh 1, listed twice",
        ),
        (
            "a moving placement scaled",
            |s| s["placements"][1]["scale"] = json!(2),
            ErrorKind::InvalidData,
            "a moving one's is one",
        ),
        (
            "a moving placement whose rotation is past `Transform`'s tolerance",
            |s| s["placements"][1]["rotation"] = json!([0, 0, 0, 1.0004]),
            ErrorKind::InvalidData,
            "placement 1: a moving placement whose `Transform::rotation` is not a unit quaternion",
        ),
        (
            "a moving placement turned by a quaternion of four decimals",
            |s| s["placements"][1]["rotation"] = json!([0.0, WRITTEN, 0.0, WRITTEN]),
            ErrorKind::InvalidData,
            "placement 1: a moving placement whose `Transform::rotation` is not a unit quaternion",
        ),
        (
            "a GUID of null",
            |s| s["placements"][0]["guid"] = Value::Null,
            ErrorKind::InvalidData,
            "not the JSON of a scene source",
        ),
        (
            "a scale past the block's",
            |s| s["placements"][0]["scale"] = json!(4096),
            ErrorKind::InvalidData,
            "scale",
        ),
        (
            "two moving placements of one GUID",
            |s| {
                let mut twin = s["placements"][1].clone();
                twin["translation"] = json!([-3, 0, 4]);
                s["placements"].as_array_mut().unwrap().push(twin);
            },
            ErrorKind::InvalidData,
            "is another placement's",
        ),
        (
            "a region as an array",
            |s| s["regions"][0] = json!([HOME, [0, 0], 7, [1]]),
            ErrorKind::InvalidData,
            "not the JSON of a scene source",
        ),
        (
            "no placements",
            |s| _ = s.as_object_mut().unwrap().remove("placements"),
            ErrorKind::InvalidData,
            "not the JSON of a scene source",
        ),
    ];
    for (case, edit, kind, words) in cases {
        let mut scene = scene();
        edit(&mut scene);
        let error = cook_in_memory(&files(&scene)).expect_err(case);
        assert_eq!(error.kind(), kind, "{case}: {error}");
        assert!(error.message().starts_with("world.scene: "), "{case}: {error}");
        assert!(error.message().contains(words), "{case}: `{words}` not in {error}");
    }

    // The block's slack, a thousandth, holds a static placement: the rotations refused of
    // the moving knight above cook on a static quad.
    let mut turned = scene();
    turned["placements"][0]["rotation"] = json!([0, 0, 0, 1.0004]);
    turned["placements"][2]["rotation"] = json!([0.0, WRITTEN, 0.0, WRITTEN]);
    cook_in_memory(&files(&turned)).unwrap();

    let mut two = files(&scene());
    two.insert("more/other.scene".to_owned(), b"{}".to_vec());
    let error = cook_in_memory(&two).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    assert!(error.message().contains("a second scene source"), "{error}");
}

/// A source of one mesh node drawing `copies` copies of one triangle, a metre on each of
/// its two short sides, in the plane y = 0 at the source's origin: `stack-<copies>.gltf`.
fn stack(copies: usize) -> Vec<(String, Vec<u8>)> {
    let mut gltf = Gltf::default();
    let position = gltf.floats("VEC3", &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    let normal = gltf.floats("VEC3", &[0.0, 1.0, 0.0].repeat(3));
    let uv = gltf.floats("VEC2", &[0.0, 0.0, 1.0, 0.0, 0.0, 1.0]);
    let indices = gltf.integers("SCALAR", 5123, &[0, 2, 1].repeat(copies));
    let attributes = json!({ "POSITION": position, "NORMAL": normal, "TEXCOORD_0": uv });
    let primitive = json!({ "attributes": attributes, "indices": indices });
    gltf.json["meshes"] = json!([{ "primitives": [primitive] }]);
    gltf.json["nodes"] = json!([{ "mesh": 0 }]);
    gltf.files(&format!("stack-{copies}"))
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

/// [`scene`] with a third mesh, `slab.gltf`, which `collision` lists, placed twice in
/// `HOME`: moved to (5, 1, 6), scaled by two and turned a quarter about +y; then moved to
/// (20, 0, 30) alone. `WEST` holds no placement of it. The quads and the knight are not
/// listed.
fn collision_scene() -> Value {
    let half = core::f64::consts::FRAC_1_SQRT_2;
    let mut scene = scene();
    scene["meshes"].as_array_mut().unwrap().push(json!("slab.gltf"));
    scene["collision"] = json!([2]);
    let placements = scene["placements"].as_array_mut().unwrap();
    placements.push(json!({
        "mesh": 2, "translation": [5, 1, 6], "rotation": [0, half, 0, half], "scale": 2,
    }));
    placements.push(json!({
        "mesh": 2, "translation": [20, 0, 30], "rotation": [0, 0, 0, 1], "scale": 1,
    }));
    scene
}

/// [`files`] of `scene`, with `slab.gltf` and `stack-1.gltf`, `stack-32.gltf` and
/// `stack-33.gltf` beside them.
fn collision_files(scene: &Value) -> BTreeMap<String, Vec<u8>> {
    let mut files = files(scene);
    files.extend(slab());
    for copies in [1, 32, 33] {
        files.extend(stack(copies));
    }
    files
}

fn cooked_from(files: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, CookedAsset> {
    let cooked = cook_in_memory(files).unwrap();
    cooked.into_iter().map(|(published, asset)| (published.name, asset)).collect()
}

/// The collision export of the mesh `name` among `assets`.
fn export_of(assets: &BTreeMap<String, CookedAsset>, name: &str) -> MeshSource {
    collision_export(&Mesh::decode(&assets[name].bytes).unwrap())
}

/// The cooked collision of the region of `guid`, decoded, if it has one.
fn collision_of(assets: &BTreeMap<String, CookedAsset>, guid: &str) -> Option<MeshSource> {
    let name = collision_name(RegionId(region(guid)));
    assets.get(&name).map(|asset| MeshSource::decode(&asset.bytes).unwrap())
}

/// A region's collision is the kind's asset under `collision_name`, its ID
/// `collision_asset`, in the region's asset set, golden, and loads through the kind's
/// loader over Rapier's builder. It holds the region's static placements of the listed
/// mesh in the scene source's order, each the mesh's export placed, the second's indices
/// offset by the first's vertices: the first turned a quarter, scaled and moved, the second
/// moved alone. A region with no placement of a listed mesh has none, and a cook without
/// the key changes none of the five goldens (`the_region_assets_are_golden`).
#[test]
fn the_collision_kind_writes_a_region_mesh_under_its_name() {
    let assets = cooked_from(&collision_files(&collision_scene()));
    let home = RegionId(region(HOME));
    let name = collision_name(home);
    assert_eq!(name, format!("regions/{:016x}.collision", home.0));
    let cooked = &assets[&name];
    assert_eq!(cooked.header.kind(), CollisionMesh::KIND);
    assert_eq!(cooked.header.format_version(), CollisionMesh::FORMAT_VERSION);
    assert!(cooked.header.dependencies().is_empty());
    assert_eq!(AssetId::from_name(&name), collision_asset(home).id());
    assert!(collision_of(&assets, WEST).is_none(), "WEST holds no listed placement");
    let kinds = assets.values().filter(|asset| asset.header.kind() == CollisionMesh::KIND);
    assert_eq!(kinds.count(), 1);

    let layout = RegionLayout::decode(&assets[RegionLayout::NAME].bytes).unwrap();
    let entry = layout.entry(home.0).unwrap();
    let baseline = Baseline::decode(&assets[&RegionBaseline::name(entry.baseline)].bytes).unwrap();
    assert!(baseline.assets().contains(collision_asset(home).id()), "in the region's asset set");

    let export = export_of(&assets, "slab.mesh");
    let mesh = collision_of(&assets, HOME).unwrap();
    let n = export.vertices.len();
    assert_eq!(mesh.vertices.len(), 2 * n);
    let offset = u32::try_from(n).unwrap();
    let second = export.triangles.iter().map(|t| t.map(|i| i + offset));
    let triangles: Vec<[u32; 3]> = export.triangles.iter().copied().chain(second).collect();
    assert_eq!(mesh.triangles, triangles, "two parts in order, the second offset");
    assert_eq!(mesh.surface, MeshSurface::default());
    let moved = Vec3::new(Scalar::from_f64(20.0), Scalar::ZERO, Scalar::from_f64(30.0));
    for (index, vertex) in export.vertices.iter().enumerate() {
        // A quarter turn about +y takes (x, y, z) to (z, y, -x).
        let [x, y, z] = vertex.to_array().map(Scalar::to_f64);
        let turned = [2.0 * z + 5.0, 2.0 * y + 1.0, -2.0 * x + 6.0];
        let placed = mesh.vertices[index].to_array().map(Scalar::to_f64);
        let near = placed.iter().zip(turned).all(|(a, b)| (a - b).abs() <= 1e-12);
        assert!(near, "vertex {index}: {placed:?}, where the placement puts {turned:?}");
        assert_eq!(mesh.vertices[n + index], *vertex + moved, "vertex {index}, moved alone");
    }

    let loader = CollisionMeshLoader::new(lactose_physics_rapier::mesh_builder());
    let loaded = loader.load(&cooked.bytes, &[]).unwrap();
    assert_eq!(loaded.cooked_len(), cooked.bytes.len() as u64);
    assert_eq!(loaded.surface(), MeshSurface::default());

    let golden = format!("{name} {:#018x}", cooked.version().to_bits());
    assert_eq!(golden, "regions/92c5ed76cedb794d.collision 0x7516e6d91548e29e");
}

/// Cooks `files` to a pack on disk and returns the refusal, checking that no pack was
/// written.
fn refused_on_disk(name: &str, files: &BTreeMap<String, Vec<u8>>) -> lactose_core::Error {
    let env = Env::new(name);
    let sources = env.dir.join("sources");
    let owned: Vec<(&str, &[u8])> =
        files.iter().map(|(path, bytes)| (path.as_str(), bytes.as_slice())).collect();
    env.write_tree(&sources, &owned);
    let pack = env.dir.join("out").join("refused.pack");
    let error = env.wait(cook(&env.io, &sources, &pack, None)).expect_err("the cook is refused");
    let read = env.wait(env.io.read_file(&pack)).expect_err("no pack is written");
    assert_eq!(read.kind(), ErrorKind::NotFound);
    error
}

/// A region's collision that the density rule refuses: 33 equal triangles, once as one
/// source of 33 placed once and once as 33 placements of one triangle stacked, so that the
/// pieces are counted together. The refusal names the scene source, the region by its ID and
/// cell, and the first cube the count finds over the limit, its corner and the boxes it
/// meets, all 33 here; nothing is written. 32 cook.
#[test]
fn a_region_collision_over_the_density_rule_is_refused() {
    let home = region(HOME);
    let placement =
        json!({ "mesh": 2, "translation": [5, 0, 5], "rotation": [0, 0, 0, 1], "scale": 1 });
    let source = |copies: usize, placements: usize| {
        let mut scene = scene();
        scene["meshes"].as_array_mut().unwrap().push(json!(format!("stack-{copies}.gltf")));
        scene["collision"] = json!([2]);
        let list = scene["placements"].as_array_mut().unwrap();
        list.extend(core::iter::repeat_n(placement.clone(), placements));
        collision_files(&scene)
    };
    for (case, copies, placements) in [("one source", 33, 1), ("33 placements", 1, 33)] {
        let error = refused_on_disk(&format!("density-{copies}"), &source(copies, placements));
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{case}: {error}");
        // The triangle's corners, (0, 0, 0), (1, 0, 0) and (0, 0, 1), are at (0, 0, 0),
        // (-1, 0, 0) and (0, 0, -1) in the engine's frame, and moved by (5, 0, 5) their box's
        // high corner is (5, 0, 5), the first cube's corner.
        let says = format!(
            "world.scene: region {home:#018x} at (0, 0): its collision: the cube of edge 1.25 m \
             whose low corner is (5, 0, 5) meets 33 triangles' bounding boxes, where the \
             density rule admits 32"
        );
        assert_eq!(error.message(), says, "{case}");
    }
    for (copies, placements) in [(32, 1), (1, 32)] {
        let assets = cooked_from(&source(copies, placements));
        let mesh = collision_of(&assets, HOME).expect("32 cook");
        assert_eq!(mesh.triangles.len(), 32);
        assert_eq!(density_count(&mesh, DENSITY_EDGE, DENSITY_LIMIT).boxes, DENSITY_LIMIT);
    }
}

/// A source of one mesh node drawing a sheet of 16 cells a side, each cut in two triangles,
/// a metre across in the plane y = 0, with no material: `sheet.gltf`. Placed at a scale of
/// eight, its cells are 0.5 m, and it is at the density rule's limit.
fn sheet() -> Vec<(String, Vec<u8>)> {
    let mut gltf = Gltf::default();
    let primitive = grid_primitive(&mut gltf, 16, None);
    gltf.json["meshes"] = json!([{ "primitives": [primitive] }]);
    gltf.json["nodes"] = json!([{ "mesh": 0 }]);
    gltf.files("sheet")
}

/// The units a mesh of `vertices` vertices and `triangles` triangles is cooked in, twelve
/// bytes each past the form's fixed part: a vertex is two of them and a triangle one.
fn units(mesh: &MeshSource) -> usize {
    2 * mesh.vertices.len() + mesh.triangles.len()
}

/// A region's collision of exactly `REGION_COLLISION_BYTES` cooks, and the next length a mesh
/// can have, twelve bytes more, is refused naming the scene source, the region and both
/// figures, with nothing written. `HOME`'s collision is sheets one above another, three
/// metres apart so that the density rule counts each alone, and as many slabs and single
/// triangles as make up the length.
#[test]
fn a_region_collision_over_its_budget_is_refused() {
    let mut beside = scene();
    let listed = beside["meshes"].as_array_mut().unwrap();
    listed.extend([json!("sheet.gltf"), json!("slab.gltf"), json!("stack-1.gltf")]);
    beside["collision"] = json!([2, 3, 4]);
    let files = |scene: &Value| {
        let mut files = collision_files(scene);
        files.extend(sheet());
        files
    };
    let assets = cooked_from(&files(&beside));
    let [sheet, slab, triangle] =
        ["sheet.mesh", "slab.mesh", "stack-1.mesh"].map(|name| units(&export_of(&assets, name)));

    let source = |length: usize| {
        let empty = 24 + 2 * Scalar::BYTES;
        assert_eq!((length - empty) % 12, 0, "a length a mesh can have");
        let mut left = (length - empty) / 12;
        // Enough is left after the sheets for slabs and triangles to reach any count.
        let sheets = left / sheet - 1;
        left -= sheets * sheet;
        let triangles = (0..slab).find(|n| (left - n * triangle).is_multiple_of(slab)).unwrap();
        let slabs = (left - triangles * triangle) / slab;
        let mut scene = beside.clone();
        let placements = scene["placements"].as_array_mut().unwrap();
        let of = [(2, sheets, 8), (3, slabs, 1), (4, triangles, 1)];
        let meshes =
            of.iter().flat_map(|&(mesh, count, scale)| core::iter::repeat_n((mesh, scale), count));
        placements.extend(meshes.enumerate().map(|(index, (mesh, scale))| {
            json!({
                "mesh": mesh, "translation": [20, 3 * index, 20], "rotation": [0, 0, 0, 1],
                "scale": scale,
            })
        }));
        files(&scene)
    };

    let budget = usize::try_from(REGION_COLLISION_BYTES).unwrap();
    let assets = cooked_from(&source(budget));
    let cooked = &assets[&collision_name(RegionId(region(HOME)))];
    assert_eq!(cooked.bytes.len(), budget);
    let error = refused_on_disk("collision-over", &source(budget + 12));
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    let says = format!(
        "world.scene: region {:#018x} at (0, 0): its collision: {} cooked bytes, where a \
         region's budget is {REGION_COLLISION_BYTES}",
        region(HOME),
        budget + 12
    );
    assert_eq!(error.message(), says);
}

/// The length the cook holds a collision to is the one a bind and a store count: for a pack
/// the cook wrote, `CollisionMesh::cooked_len`, which a bind compares with
/// `PhysicsConfig::region_collision_bytes`, and the store's charge, which it compares with
/// both its budgets, are the cooked bytes' length. A store given exactly that length loads
/// the mesh, and one given a byte less of either budget refuses it.
#[test]
fn the_cooks_size_is_the_binds_and_the_stores() {
    let files = collision_files(&collision_scene());
    let length = cooked_from(&files)[&collision_name(RegionId(region(HOME)))].bytes.len() as u64;
    let env = Env::new("one-size");
    let sources = env.dir.join("sources");
    env.write_owned(&sources, &files.into_iter().collect::<Vec<_>>());
    let pack = env.dir.join("one-size.pack");
    env.wait(cook(&env.io, &sources, &pack, None)).unwrap();

    let id = collision_asset(RegionId(region(HOME))).id();
    let loaded = |resident_bytes: u64, in_flight_bytes: u64| {
        let loader = CollisionMeshLoader::new(lactose_physics_rapier::mesh_builder());
        let loaders = vec![ErasedLoader::new(loader)];
        let store = Store::new(env.executor.clone(), env.io.clone(), loaders).unwrap();
        store.set_budgets(Budgets {
            memory: MemoryBudget { resident_bytes },
            io: IoBudget { in_flight_bytes },
        });
        env.wait(store.mount(&pack)).unwrap();
        store.request_newest(id, LoadPriority(0));
        env.wait(store.settled());
        match store.newest(id) {
            Readiness::Ready(handle) => {
                let mesh = handle.downcast::<CollisionMesh>().unwrap();
                assert_eq!(store.stats().resident_bytes, length);
                Ok(mesh.cooked_len())
            }
            Readiness::Failed(failure) => Err(failure.kind),
            Readiness::Pending => panic!("the store is settled"),
        }
    };
    assert_eq!(loaded(length, length), Ok(length));
    assert_eq!(loaded(length - 1, length), Err(ErrorKind::ResourceExhausted));
    assert_eq!(loaded(length, length - 1), Err(ErrorKind::ResourceExhausted));
}

/// A level sheet at the limit cooks wherever it is moved or turned about the vertical: one
/// listed source of 0.5 m cells, 16 a side, placed three times apart in `HOME`, each by a
/// translation its placed vertices round: unturned, turned a quarter about +y and turned a
/// quarter about -y. The turns round the sheet's rows too, each off its place by an ulp or so.
/// The region cooks, and its collision counts the limit. A sheet placed tilted is not held
/// here: turned 45 degrees about x it counts 40, and the cook refuses it. The translations were
/// chosen by a probe so that the count's earlier window, 1.5 m and open on its far side, also
/// fails here: under it the three placements count 32, 34 and 36 at their greatest, and the
/// cook refuses the region at the first cube over the limit it finds, which meets 34. The
/// count's own tests and the solver's test in `lactose-physics-rapier` catch the window first.
#[test]
fn a_level_sheet_at_the_limit_cooks_wherever_it_is_moved_or_turned() {
    let half = core::f64::consts::FRAC_1_SQRT_2;
    let mut scene = scene();
    scene["meshes"].as_array_mut().unwrap().push(json!("sheet.gltf"));
    scene["collision"] = json!([2]);
    let placements = scene["placements"].as_array_mut().unwrap();
    for (translation, rotation) in [
        ([16.1, 0.0, 16.3], [0.0, 0.0, 0.0, 1.0]),
        ([24.0, 0.0, 24.0], [0.0, half, 0.0, half]),
        ([30.1, 0.0, 30.7], [0.0, -half, 0.0, half]),
    ] {
        placements.push(json!({
            "mesh": 2, "translation": translation, "rotation": rotation, "scale": 8,
        }));
    }
    let mut files = files(&scene);
    files.extend(sheet());
    let assets = cooked_from(&files);
    let mesh = collision_of(&assets, HOME).expect("the sheets cook");
    assert_eq!(mesh.triangles.len(), 3 * 2 * 16 * 16);
    let found = density_count(&mesh, DENSITY_EDGE, DENSITY_LIMIT);
    assert_eq!(found.boxes, DENSITY_LIMIT, "{found:?}");
}

/// The scene source's `collision` key refused: `null`, a number, an index past `meshes`, and
/// one listed twice, each of the last two naming `collision` and the index.
#[test]
fn each_refusal_of_the_collision_key() {
    for (case, value, words) in [
        ("null", Value::Null, "not the JSON of a scene source"),
        ("a number", json!(0), "not the JSON of a scene source"),
        ("past the list", json!([1, 2]), "`collision`: mesh 2, where the scene lists 2"),
        ("listed twice", json!([0, 1, 0]), "`collision`: mesh 0, listed twice"),
    ] {
        let mut scene = scene();
        scene["collision"] = value;
        let error = cook_in_memory(&files(&scene)).expect_err(case);
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{case}: {error}");
        assert!(error.message().starts_with("world.scene: "), "{case}: {error}");
        assert!(error.message().contains(words), "{case}: `{words}` not in {error}");
    }
}

/// A placement scaled so small that each of its triangles' three placed positions are one
/// point, beside one that is not: its triangles are left out and its vertices are written.
/// Where every entering placement is so, the region's mesh holds no triangle and the mesh
/// rules refuse it, naming the region; it is not cooked to no asset.
#[test]
fn a_placement_that_merges_positions_leaves_its_triangles_out() {
    let tiny = json!({
        "mesh": 2, "translation": [40, 0, 40], "rotation": [0, 0, 0, 1], "scale": 1e-20,
    });
    let mut beside = collision_scene();
    beside["placements"].as_array_mut().unwrap().push(tiny.clone());
    let assets = cooked_from(&collision_files(&beside));
    let export = export_of(&assets, "slab.mesh");
    let mesh = collision_of(&assets, HOME).unwrap();
    let n = export.vertices.len();
    assert_eq!(mesh.vertices.len(), 3 * n, "every vertex written");
    assert_eq!(mesh.triangles.len(), 2 * export.triangles.len(), "the third's left out");
    let point = Vec3::new(Scalar::from_f64(40.0), Scalar::ZERO, Scalar::from_f64(40.0));
    assert!(mesh.vertices[2 * n..].iter().all(|&vertex| vertex == point));

    let mut alone = scene();
    alone["meshes"].as_array_mut().unwrap().push(json!("slab.gltf"));
    alone["collision"] = json!([2]);
    alone["placements"].as_array_mut().unwrap().push(tiny);
    let error = cook_in_memory(&collision_files(&alone)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    let says = format!(
        "world.scene: region {:#018x} at (0, 0): its collision: `MeshSource::triangles` holds \
         no triangle",
        region(HOME)
    );
    assert_eq!(error.message(), says);
}

/// A static placement whose rotation's squared length is off one by just under the block's
/// thousandth is placed by its rotation made unit: where the unit rotation puts each vertex,
/// and not where the rotation as written would, about a thousandth of the distance away.
#[test]
fn a_rotation_off_unit_length_places_by_the_unit_rotation() {
    let stretch = 1.000_999_f64.sqrt();
    let half = core::f64::consts::FRAC_1_SQRT_2 * stretch;
    let mut scene = collision_scene();
    scene["placements"][4]["rotation"] = json!([0, half, 0, half]);
    let off = cooked_from(&collision_files(&scene));
    let unit = cooked_from(&collision_files(&collision_scene()));
    let export = export_of(&off, "slab.mesh");
    let (unit, off) = (collision_of(&unit, HOME).unwrap(), collision_of(&off, HOME).unwrap());
    let written = Quat::from_array([0.0, half, 0.0, half].map(Scalar::from_f64));
    let translation = Vec3::new(Scalar::from_f64(5.0), Scalar::ONE, Scalar::from_f64(6.0));
    let mut farthest = 0.0_f64;
    for (index, vertex) in export.vertices.iter().enumerate() {
        let (a, b) = (unit.vertices[index].to_array(), off.vertices[index].to_array());
        let near = a.iter().zip(b).all(|(a, b)| (a.to_f64() - b.to_f64()).abs() <= 1e-12);
        assert!(near, "vertex {index}: {b:?} against the unit rotation's {a:?}");
        let as_written = (written * (*vertex * Scalar::TWO) + translation).to_array();
        let apart = as_written.iter().zip(b).map(|(w, b)| (w.to_f64() - b.to_f64()).abs());
        farthest = apart.fold(farthest, f64::max);
    }
    assert!(farthest > 1e-4, "as written, a vertex lies {farthest} m away");
}

/// Two cooks of a scene with the key give equal bytes, and so does the scene with every
/// object's keys reversed. A `collision` that is empty, or lists only a mesh no static
/// placement names, gives the bytes of no key, and the list's order changes no byte.
#[test]
fn the_collision_key_changes_no_byte_it_does_not_place() {
    let scene = collision_scene();
    let first = cooked_from(&collision_files(&scene));
    assert!(first == cooked_from(&collision_files(&scene)), "two cooks differ");
    let mut files = collision_files(&scene);
    files.insert("world.scene".to_owned(), (reversed(&scene) + "\n").into_bytes());
    assert!(first == cooked_from(&files), "the keys reversed");
    for list in [json!([1, 2]), json!([2, 1])] {
        let mut listed = collision_scene();
        listed["collision"] = list;
        assert!(first == cooked_from(&collision_files(&listed)), "{}", listed["collision"]);
    }

    let none = cooked();
    for list in [json!([]), json!([1])] {
        let mut listed = self::scene();
        listed["collision"] = list;
        assert!(none == cooked_from(&self::files(&listed)), "{}", listed["collision"]);
    }
}

/// The names a region's `assets` lists are in its baseline's spawnable set, beside the meshes
/// `spawnable` lists, and in no other region's; one its asset set holds already is not. The
/// cook holds none of the assets and says nothing of it. Nothing else the scene cooks to
/// moves, and the list's order changes no byte.
#[test]
fn a_regions_assets_are_in_its_spawnable_set() {
    let names = ["characters/walker.skeleton", "characters/walker.state-machine"];
    let mut scene = scene();
    // The knight's mesh is HOME's by its resident's row, so its asset set holds it.
    scene["regions"][0]["assets"] = json!([names[0], "characters/knight.mesh"]);
    scene["regions"][1]["assets"] = json!(names);
    let assets = cooked_from(&files(&scene));
    let layout = RegionLayout::decode(&assets[RegionLayout::NAME].bytes).unwrap();
    let baseline = |guid: &str| {
        let entry = layout.entry(region(guid)).unwrap();
        Baseline::decode(&assets[&RegionBaseline::name(entry.baseline)].bytes).unwrap()
    };
    let set = |names: &[&str]| -> AssetSet {
        names.iter().map(|name| AssetId::from_name(name)).collect()
    };
    let block = format!("regions/{:016x}.block", region(HOME));
    assert_eq!(baseline(HOME).assets(), &set(&[&block, "characters/knight.mesh"]));
    assert_eq!(baseline(HOME).spawnable(), &set(&names[..1]));
    let both = set(&[names[0], names[1], "characters/knight.mesh"]);
    assert_eq!(baseline(WEST).spawnable(), &both);

    let kept = |assets: &BTreeMap<String, CookedAsset>| {
        let baseline = |name: &String| name.starts_with("region_baseline/");
        let kept = assets.iter().filter(|(name, _)| !baseline(name) && *name != RegionLayout::NAME);
        kept.map(|(name, asset)| (name.clone(), asset.version())).collect::<Vec<_>>()
    };
    assert_eq!(kept(&assets), kept(&cooked()), "an asset but a baseline or the layout moved");
    scene["regions"][1]["assets"] = json!([names[1], names[0]]);
    assert!(assets == cooked_from(&files(&scene)), "the names in another order");
}

/// A region whose `assets` is empty cooks to the bytes of no key. With
/// `the_region_assets_are_golden`, whose scene has none, a source from before the key cooks
/// to the bytes it cooked to.
#[test]
fn an_empty_assets_key_gives_the_bytes_of_no_key() {
    let mut scene = scene();
    scene["regions"][0]["assets"] = json!([]);
    assert!(cooked() == cooked_from(&files(&scene)));
}

#[test]
fn each_refusal_of_the_assets_key() {
    // Solved for: its xxh64 of seed zero is zero, the ID of no asset.
    let none = "ioqEfmvohoJyU*]9";
    assert_eq!(AssetId::from_name(none), AssetId::NONE);
    for (case, value, words) in [
        ("null", Value::Null, "`null`, where it is an array of strings"),
        ("a string", json!("a.skeleton"), "`\"a.skeleton\"`, where it is an array of strings"),
        ("an index", json!(["a.skeleton", 1]), "`[\"a.skeleton\",1]`, where it is an array"),
        ("an empty name", json!(["a.skeleton", ""]), "``, an empty name"),
        ("listed twice", json!(["a.skeleton", "b", "a.skeleton"]), "`a.skeleton`, listed twice"),
        ("no asset's ID", json!([none]), "`ioqEfmvohoJyU*]9`, whose ID is that of no asset"),
    ] {
        let mut scene = scene();
        scene["regions"][1]["assets"] = value;
        let error = cook_in_memory(&files(&scene)).expect_err(case);
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{case}: {error}");
        let says = format!("world.scene: region 1 at (-1, 0): `assets`: {words}");
        assert!(error.message().starts_with(&says), "{case}: `{says}` does not begin {error}");
    }
    // A name two regions list is each one's own.
    let mut scene = scene();
    for region in 0..2 {
        scene["regions"][region]["assets"] = json!(["a.skeleton"]);
    }
    cook_in_memory(&files(&scene)).unwrap();
}
