//! A scene source cooked to its regions (`README.md`, "The scene source" and "The step from a
//! scene source to its regions"): each region's block, baseline and asset sets, the layout,
//! their golden versions, and each refusal.

use std::collections::BTreeMap;

use lactose_asset::RegionBaseline;
use lactose_asset_api::{AssetId, AssetRef, AssetSet, CookedAsset};
use lactose_bundle::{AuthoredGuid, Baseline, LayoutEntry, RegionLayout, cooked_net_id};
use lactose_cook::cook_in_memory;
use lactose_core::{ErrorKind, xxh64};
use lactose_math::{Quat, Scalar, Vec3};
use lactose_physics_api::Transform;
use lactose_present_api::{MeshInstance, RenderTransform};
use lactose_reflect::Reflect;
use lactose_renderer::{StaticBlock, StaticInstance};
use serde_json::{Value, json};

use crate::common::{knight, knight_bin};
use crate::mesh::quad;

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
