//! The scene source (`README.md`, "The scene source"): a world's placements and regions,
//! read so that each placement holds the bits its writer held, in its writer's order.

use std::collections::BTreeSet;

use lactose_asset_api::AssetId;
use lactose_bundle::AuthoredGuid;
use lactose_core::{Result, xxh64};
use lactose_ecs::RegionId;
use lactose_math::{Quat, Scalar, Vec3};
use lactose_physics_api::Transform;
use serde::Deserialize;
use serde_json::Value;

use crate::gltf::invalid;
use crate::json;

/// A scene source, read and held to its rules.
pub(crate) struct Scene {
    /// The scene's authored GUID, the first part of each moving placement's cooked ID.
    pub(crate) guid: AuthoredGuid,
    /// The edge of a region's square cell, in metres, above zero.
    pub(crate) side: Scalar,
    /// The glTF source of each mesh a placement names by its index here, a path below the
    /// sources, each once.
    pub(crate) meshes: Vec<String>,
    /// The meshes, by index, whose static placements enter their region's collision: the
    /// `collision` key's, empty where the source has none.
    pub(crate) collision: BTreeSet<u32>,
    /// The path below the sources of the scene's heights file, the `terrain` key's
    /// `heights`, or `None` for a scene with no terrain. Read as it is written: the cook
    /// holds the file to its rules.
    pub(crate) heights: Option<String>,
    /// The regions, in the source's order, each at a cell of its own and of an ID of its
    /// own.
    pub(crate) regions: Vec<Region>,
    /// The placements, in the source's order.
    pub(crate) placements: Vec<Placement>,
}

/// One region of a scene source.
pub(crate) struct Region {
    /// The region's ID: the xxh64, seed zero, of its authored GUID's sixteen bytes.
    pub(crate) id: RegionId,
    /// The region's cell in the atlas: its x along the world's x, its y along the world's z.
    pub(crate) cell: [i32; 2],
    /// The seed the region is created with in its cooked state.
    pub(crate) seed: u64,
    /// The meshes, by index, a resident of the region may name beyond its own asset set.
    pub(crate) spawnable: BTreeSet<u32>,
    /// The assets a resident may name that no mesh index reaches, each `AssetId::from_name`
    /// of a name the `assets` key lists, in the source's order: empty where the region has
    /// no key.
    pub(crate) assets: Vec<AssetId>,
}

/// One placement of a scene source.
pub(crate) struct Placement {
    /// The placement's authored GUID if it moves: a moving placement is a row of its
    /// region's baseline, and a static one an instance of its region's block.
    pub(crate) guid: Option<AuthoredGuid>,
    /// The mesh, an index into [`Scene::meshes`].
    pub(crate) mesh: u32,
    /// Where it is and how it is turned.
    pub(crate) transform: Transform,
    /// Its uniform scale, above zero; one for a moving placement.
    pub(crate) scale: Scalar,
}

/// How far a static placement's rotation's squared length may lie from one, in 64-bit
/// floats: the static block's own slack (`crates/renderer/README.md`, "Cooked kinds"). A
/// moving placement's is held to `Transform::validate` instead, as its row is.
const ROTATION_SLACK: f64 = 1.0e-3;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneFile {
    scene: String,
    side: f64,
    meshes: Vec<String>,
    /// Optional, and refused as `null` as any value is: `Vec`'s own reading refuses it.
    #[serde(default)]
    collision: Vec<u32>,
    /// Optional, and refused as `null`, an array or an object of another key.
    #[serde(default, deserialize_with = "present_object")]
    terrain: Option<TerrainFile>,
    #[serde(deserialize_with = "json::objects")]
    regions: Vec<RegionFile>,
    #[serde(deserialize_with = "json::objects")]
    placements: Vec<PlacementFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TerrainFile {
    heights: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegionFile {
    guid: String,
    cell: [i32; 2],
    seed: u64,
    spawnable: Vec<u32>,
    /// Optional, and refused as `null`. Read as it is written, so that `read_assets` names
    /// the region whatever the value is.
    #[serde(default, deserialize_with = "present_value")]
    assets: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlacementFile {
    #[serde(default, deserialize_with = "present")]
    guid: Option<String>,
    mesh: u32,
    translation: [f64; 3],
    rotation: [f64; 4],
    scale: f64,
}

impl Scene {
    /// Reads a scene source and holds it to "The scene source"'s rules: `InvalidData`,
    /// naming the region or the placement, for any it breaks.
    pub(crate) fn parse(source: &[u8]) -> Result<Self> {
        let mut deserializer = serde_json::Deserializer::from_slice(source);
        let file: SceneFile = json::object(&mut deserializer)
            .and_then(|file| deserializer.end().map(|()| file))
            .map_err(|error| invalid(format!("not the JSON of a scene source: {error}")))?;
        let guid =
            read_guid(&file.scene).map_err(|what| invalid(format!("the scene's GUID: {what}")))?;
        let side = Scalar::from_f64(file.side);
        if !(side.is_finite() && side > Scalar::ZERO) {
            return Err(invalid(format!("a side of {} m, where it is above zero", file.side)));
        }
        let mut paths = BTreeSet::new();
        for (index, path) in file.meshes.iter().enumerate() {
            if !path.ends_with(".gltf") || !paths.insert(path.as_str()) {
                return Err(invalid(format!(
                    "mesh {index}, `{path}`: a path that does not end in `.gltf`, or one listed \
                     twice"
                )));
            }
        }
        let count = file.meshes.len();
        let mesh = |mesh: u32| {
            if (mesh as usize) < count {
                Ok(mesh)
            } else {
                Err(format!("mesh {mesh}, where the scene lists {count}"))
            }
        };
        let mut collision = BTreeSet::new();
        for index in file.collision {
            let at = |what: String| invalid(format!("`collision`: {what}"));
            let index = mesh(index).map_err(at)?;
            if !collision.insert(index) {
                return Err(at(format!("mesh {index}, listed twice")));
            }
        }
        let mut ids = BTreeSet::new();
        let mut cells = BTreeSet::new();
        let mut regions = Vec::with_capacity(file.regions.len());
        for (index, region) in file.regions.into_iter().enumerate() {
            let [x, y] = region.cell;
            let at = |what: String| invalid(format!("region {index} at ({x}, {y}): {what}"));
            let guid = read_guid(&region.guid).map_err(|what| at(format!("its GUID: {what}")))?;
            let id = RegionId(xxh64(&guid.0, 0));
            if !ids.insert(id) {
                return Err(at(format!("its ID {:#018x} is another region's", id.0)));
            }
            if !cells.insert(region.cell) {
                return Err(at("a cell another region is at".to_owned()));
            }
            let mut spawnable = BTreeSet::new();
            for index in region.spawnable {
                let index = mesh(index).map_err(|what| at(format!("its spawnable set: {what}")))?;
                if !spawnable.insert(index) {
                    return Err(at(format!("its spawnable set: mesh {index}, listed twice")));
                }
            }
            let assets = region.assets.as_ref().map_or(Ok(Vec::new()), read_assets);
            let assets = assets.map_err(|what| at(format!("`assets`: {what}")))?;
            regions.push(Region { id, cell: region.cell, seed: region.seed, spawnable, assets });
        }
        let placements = file.placements.into_iter().enumerate().map(|(index, placement)| {
            Placement::read(placement, mesh)
                .map_err(|what| invalid(format!("placement {index}: {what}")))
        });
        let placements = placements.collect::<Result<_>>()?;
        let heights = file.terrain.map(|terrain| terrain.heights);
        Ok(Self { guid, side, meshes: file.meshes, collision, heights, regions, placements })
    }

    /// The cell of the region that holds `placement`: `floor(x / side)` and
    /// `floor(z / side)` of its translation, in 64-bit floats from its scalars' values.
    /// `None` where a cell is outside an `i32`.
    pub(crate) fn cell(&self, placement: &Placement) -> Option<[i32; 2]> {
        let side = self.side.to_f64();
        let axis = |value: Scalar| {
            let cell = (value.to_f64() / side).floor();
            // Both bounds are exact in an `f64`, so the cast below loses nothing.
            (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&cell).then_some(cell as i32)
        };
        let translation = placement.transform.translation;
        Some([axis(translation.x)?, axis(translation.z)?])
    }
}

impl Placement {
    fn read(
        file: PlacementFile,
        mesh: impl Fn(u32) -> core::result::Result<u32, String>,
    ) -> core::result::Result<Self, String> {
        let guid = file.guid.as_deref().map(read_guid).transpose()?;
        let mesh = mesh(file.mesh)?;
        let [x, y, z] = file.translation.map(Scalar::from_f64);
        let translation = Vec3::new(x, y, z);
        let rotation = Quat::from_array(file.rotation.map(Scalar::from_f64));
        let scale = Scalar::from_f64(file.scale);
        if !(translation.is_finite() && rotation.is_finite() && scale.is_finite()) {
            return Err("a translation, a rotation or a scale that is not finite".to_owned());
        }
        let transform = Transform::new(translation, rotation);
        if guid.is_some() {
            // A moving placement is a row every backend must accept.
            transform
                .validate()
                .map_err(|invalid| format!("a moving placement whose {invalid}"))?;
        } else {
            let length: f64 = rotation.to_array().iter().map(|c| c.to_f64() * c.to_f64()).sum();
            if (length - 1.0).abs() > ROTATION_SLACK {
                return Err(format!(
                    "a rotation whose squared length, {length}, is not within a thousandth of one"
                ));
            }
        }
        if scale <= Scalar::ZERO || (guid.is_some() && scale != Scalar::ONE) {
            return Err(format!(
                "a scale of {}, where a placement's is above zero and a moving one's is one",
                file.scale
            ));
        }
        Ok(Self { guid, mesh, transform, scale })
    }
}

/// The IDs of the names a region's `assets` lists, in its order.
fn read_assets(value: &Value) -> core::result::Result<Vec<AssetId>, String> {
    let not_names = || format!("`{value}`, where it is an array of strings");
    let listed = value.as_array().ok_or_else(not_names)?;
    let mut names = BTreeSet::new();
    let mut ids = Vec::with_capacity(listed.len());
    for name in listed {
        let name = name.as_str().ok_or_else(not_names)?;
        if name.is_empty() {
            return Err("``, an empty name".to_owned());
        }
        if !names.insert(name) {
            return Err(format!("`{name}`, listed twice"));
        }
        let id = AssetId::from_name(name);
        if id == AssetId::NONE {
            return Err(format!("`{name}`, whose ID is that of no asset"));
        }
        ids.push(id);
    }
    Ok(ids)
}

/// A key that may be left out but, when present, is a string: `null` is refused.
fn present<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> core::result::Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

/// A key that may be left out and, when present, is kept whatever its value, `null` too.
fn present_value<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> core::result::Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

/// A key that may be left out but, when present, is an object and nothing else: `null` is
/// refused.
fn present_object<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> core::result::Result<Option<T>, D::Error> {
    json::object(deserializer).map(Some)
}

/// An authored GUID written as 32 lowercase hexadecimal digits, the first byte first.
fn read_guid(text: &str) -> core::result::Result<AuthoredGuid, String> {
    let digits = text.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    match u128::from_str_radix(text, 16) {
        Ok(value) if text.len() == 32 && digits => Ok(AuthoredGuid(value.to_be_bytes())),
        _ => Err(format!("`{text}`, where a GUID is 32 lowercase hexadecimal digits")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUID: &str = "000102030405060708090a0b0c0d0e0f";

    fn source(placements: &str) -> String {
        format!(
            "{{\"scene\":\"{GUID}\",\"side\":64,\"meshes\":[\"a.gltf\"],\"regions\":[{{\"guid\":\
             \"{GUID}\",\"cell\":[0,0],\"seed\":7,\"spawnable\":[]}}],\"placements\":[{placements}]}}"
        )
    }

    /// A number is read to its correctly rounded `f64` and narrowed once, and `-0` keeps its
    /// sign: each placement holds the bits its writer's widened scalar had.
    #[test]
    fn a_number_reads_to_the_bits_its_writer_held() {
        let values = [
            0.1f32,
            -0.0,
            1.0e-7,
            16_777_217.0,
            -1234.567,
            f32::MIN_POSITIVE,
            f32::from_bits(0x3E99_999B),
        ];
        for value in values {
            let text = f64::from(value).to_string();
            let placement = format!(
                "{{\"mesh\":0,\"translation\":[{text},{text},{text}],\"rotation\":[0,0,0,1],\
                 \"scale\":1}}"
            );
            let scene = Scene::parse(source(&placement).as_bytes()).unwrap();
            let read = scene.placements[0].transform.translation;
            for axis in read.to_array() {
                let wide = Scalar::from_f32(value);
                assert_eq!(axis.to_canonical_bits(), wide.to_canonical_bits(), "{value}: {text}");
            }
        }
        let scene = Scene::parse(
            source("{\"mesh\":0,\"translation\":[-0,0,0],\"rotation\":[0,0,0,1],\"scale\":1}")
                .as_bytes(),
        )
        .unwrap();
        let x = scene.placements[0].transform.translation.x;
        assert!(x.to_f64().is_sign_negative(), "`-0` is read as -0.0");
        assert_eq!(read_guid(GUID).unwrap().0, core::array::from_fn(|byte| byte as u8));
    }

    #[test]
    fn a_placement_outside_the_rules_is_refused() {
        let placement = |guid: &str, rotation: &str, scale: &str| {
            format!(
                "{{{guid}\"mesh\":0,\"translation\":[1,2,3],\"rotation\":[{rotation}],\"scale\":\
                 {scale}}}"
            )
        };
        let moving = format!("\"guid\":\"{GUID}\",");
        for (case, text) in [
            ("a moving placement scaled", placement(&moving, "0,0,0,1", "2")),
            ("a scale of zero", placement("", "0,0,0,1", "0")),
            ("a rotation of no unit length", placement("", "0,0,0,0.9", "1")),
            (
                "a moving rotation past `Transform`'s tolerance",
                placement(&moving, "0,0,0,1.0004", "1"),
            ),
            ("a moving rotation of four decimals", placement(&moving, "0,0.7071,0,0.7071", "1")),
            ("a GUID of null", placement("\"guid\":null,", "0,0,0,1", "1")),
            ("a number past an `f64`", placement("", "0,0,0,1", "1e400")),
            (
                "a mesh past the list",
                placement("", "0,0,0,1", "1").replace("\"mesh\":0", "\"mesh\":1"),
            ),
            ("an unknown key", placement("", "0,0,0,1", "1").replace("\"scale\"", "\"sclae\"")),
            (
                "a key twice",
                placement("", "0,0,0,1", "1").replace("\"mesh\":0", "\"mesh\":0,\"mesh\":0"),
            ),
            (
                "a GUID in capitals",
                placement(&moving.to_uppercase().replace("GUID", "guid"), "0,0,0,1", "1"),
            ),
            ("a placement as an array", "[0,[1,2,3],[0,0,0,1],1]".to_owned()),
        ] {
            let error = Scene::parse(source(&text).as_bytes()).err().expect(case);
            assert_eq!(error.kind(), lactose_core::ErrorKind::InvalidData, "{case}: {error}");
        }
        Scene::parse(source(&placement(&moving, "0,0,0,1", "1")).as_bytes()).unwrap();
        // The block's slack, not `Transform`'s, holds a static placement.
        Scene::parse(source(&placement("", "0,0.7071,0,0.7071", "1")).as_bytes()).unwrap();
        Scene::parse(source(&placement("", "0,0,0,1.0004", "1")).as_bytes()).unwrap();
    }
}
