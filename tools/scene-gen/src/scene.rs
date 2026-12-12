//! The scene source (`README.md`, "The scene source"): a field's placements and regions in
//! the format `tools/cook/README.md` states, so that the cook holds each placement's bits in
//! the placements' order.

use std::collections::BTreeSet;

use lactose_core::{Error, ErrorKind, Result};
use lactose_math::{Scalar, Vec3};

use crate::Source;
use crate::draw;
use crate::field::{Field, MESHES, Placement, mesh_stem};
use crate::json::Json;

/// The scene source's path below the sources.
const PATH: &str = "field.scene";

/// The draws' streams (`README.md`, "Determinism").
const SCENE_GUID: &str = "scene.guid";
const REGION_GUID: &str = "region.guid";
const REGION_SEED: &str = "region.seed";
const PLACEMENT_GUID: &str = "placement.guid";

/// The scene source of `field`, whose placements are `placements`: its GUID, the region's
/// side, the 64 mesh sources, a region at each cell a placement is in, in ascending order of
/// the cells, and every placement in order. `InvalidData` for a migrant whose destination,
/// the cell after its own along x, holds no placement.
pub(crate) fn source(field: &Field, placements: &[Placement]) -> Result<Source> {
    let cells: BTreeSet<[i32; 2]> = placements
        .iter()
        .map(|placement| cell(field.region, placement.transform.translation))
        .collect();
    if let Some(migrant) = field.migrant {
        let [x, y] = cell(field.region, placements[migrant as usize].transform.translation);
        if !cells.contains(&[x + 1, y]) {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!(
                    "a migrant placement {migrant} in the cell ({x}, {y}), where the cell after \
                     it along x, its destination, holds no placement"
                ),
            ));
        }
    }
    let spawnable: BTreeSet<u32> = placements
        .iter()
        .enumerate()
        .filter(|&(index, placement)| placement.moving && field.migrant != Some(index as u32))
        .map(|(_, placement)| placement.mesh)
        .collect();
    let spawnable = Json::Array(spawnable.into_iter().map(Json::integer).collect());
    let regions = cells
        .iter()
        .map(|&[x, y]| {
            let key = u64::from(x.cast_unsigned()) << 32 | u64::from(y.cast_unsigned());
            Json::Object(vec![
                ("guid", guid(field.seed, REGION_GUID, key)),
                ("cell", Json::Array(vec![Json::Number(f64::from(x)), Json::Number(f64::from(y))])),
                ("seed", Json::Integer(draw::bits(field.seed, REGION_SEED, key, 0))),
                ("spawnable", spawnable.clone()),
            ])
        })
        .collect();
    let meshes = (0..MESHES).map(|index| Json::string(format!("{}.gltf", mesh_stem(index))));
    let head = Json::Object(vec![
        ("scene", guid(field.seed, SCENE_GUID, 0)),
        ("side", Json::Number(field.region.to_f64())),
        ("meshes", Json::Array(meshes.collect())),
        ("regions", Json::Array(regions)),
    ]);
    // The placements are written one at a time into the document's last array, where a value
    // of the whole would hold each of them at once.
    let mut text = head.text();
    let closed = text.pop().zip(text.pop());
    assert_eq!(closed, Some(('\n', '}')), "an object's text ends in a closing brace and a newline");
    text.push_str(",\"placements\":[");
    for (index, placement) in placements.iter().enumerate() {
        if index > 0 {
            text.push(',');
        }
        let key = u64::try_from(index).expect("a placement's index fits a `u64`");
        let mut entries = Vec::with_capacity(5);
        if placement.moving {
            entries.push(("guid", guid(field.seed, PLACEMENT_GUID, key)));
        }
        let translation = placement.transform.translation.to_array();
        let rotation = placement.transform.rotation.to_array();
        entries.extend([
            ("mesh", Json::integer(placement.mesh)),
            ("translation", numbers(&translation)),
            ("rotation", numbers(&rotation)),
            ("scale", Json::Number(placement.scale.to_f64())),
        ]);
        Json::Object(entries).write(&mut text);
    }
    text.push_str("]}\n");
    Ok(Source { path: PATH.to_owned(), bytes: text.into_bytes() })
}

/// The region cell that holds `translation`, by the cook's rule (`tools/cook/README.md`,
/// "The step from a scene source to its regions"): `floor(x / side)` and `floor(z / side)`
/// in 64-bit floats of the scalars' values. A field's placements are far inside an `i32`'s
/// cells.
fn cell(side: Scalar, translation: Vec3) -> [i32; 2] {
    // A division and a floor of `f64`s are correctly rounded on every host.
    let axis = |value: Scalar| {
        let cell = (value.to_f64() / side.to_f64()).floor();
        assert!(cell.abs() < f64::from(i32::MAX), "a field's cell fits an `i32`");
        cell as i32
    };
    [axis(translation.x), axis(translation.z)]
}

/// A GUID of two draws of `stream` for element `key`, the first the high half, as 32
/// lowercase hexadecimal digits.
fn guid(seed: u64, stream: &str, key: u64) -> Json {
    let high = u128::from(draw::bits(seed, stream, key, 0));
    let low = u128::from(draw::bits(seed, stream, key, 1));
    Json::string(format!("{:032x}", high << 64 | low))
}

/// Scalars as an array of their values, each widened exactly to an `f64`.
fn numbers(values: &[Scalar]) -> Json {
    Json::Array(values.iter().map(|value| Json::Number(value.to_f64())).collect())
}
