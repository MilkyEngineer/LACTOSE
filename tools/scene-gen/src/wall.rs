//! The scene `wall` (`README.md`, "The wall"): a floor and a wall in two regions, the
//! scenery whose collision the cook assembles (`tools/cook/README.md`, "The collision kind").
//! Every byte is a function of the constants below and of nothing `Field` holds.

use lactose_core::xxh64;
use lactose_math::Scalar;

use crate::Source;
use crate::json::Json;

/// The scene's name in `SCENES`.
pub(crate) const NAME: &str = "wall";

/// The scene source's path below the sources.
const PATH: &str = "wall.scene";

/// The scene's and the regions' authored GUIDs, each `wall` in ASCII and a number.
const SCENE_GUID: &str = "77616c6c000000000000000000000001";
const REGION_GUIDS: [&str; 2] =
    ["77616c6c000000000000000000000002", "77616c6c000000000000000000000003"];

/// The regions' cells, in ascending order, and their seeds.
const CELLS: [[i32; 2]; 2] = [[0, 0], [1, 0]];
const SEEDS: [u64; 2] = [1, 2];

/// The edge of a region's square cell, in metres.
const SIDE: f64 = 32.0;

/// The floor's edge, in metres: a square centred on its origin in the plane y = 0.
const FLOOR: f64 = 32.0;

/// The wall's length along x, height along y and thickness along z, in metres: a closed box
/// centred on its origin in x and z, standing on y = 0.
const WALL: [f64; 3] = [8.0, 4.0, 0.25];

/// The meshes, by their index in the scene source: the floor, then the wall. Each is
/// symmetric about its origin in x and z, so the half turn the cook gives a source, which
/// negates x and z, leaves it as written.
const MESHES: [&str; 2] = ["wall/floor", "wall/wall"];

/// The placements, each static, unturned and of scale one: its mesh and its translation. The
/// floor in each region's middle, and the wall on the first.
const PLACEMENTS: [(u32, [f64; 3]); 3] =
    [(0, [16.0, 0.0, 16.0]), (0, [48.0, 0.0, 16.0]), (1, [16.0, 0.0, 16.0])];

/// The scene's sources, in byte order of the paths: the scene source and each mesh's
/// document and buffer.
pub(crate) fn sources() -> Vec<Source> {
    let mut sources = vec![scene()];
    for (stem, (positions, normals, indices)) in MESHES.iter().zip([floor(), wall()]) {
        let bin = format!("{stem}.bin");
        let file = bin.rsplit('/').next().expect("a file name");
        let (text, buffer) = document(&positions, &normals, &indices, file);
        sources.push(Source { path: format!("{stem}.gltf"), bytes: text });
        sources.push(Source { path: bin, bytes: buffer });
    }
    sources.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    sources
}

/// The digest of each source, by its path, in byte order (`README.md`, "Digests"). The
/// scene has no values.
pub(crate) fn digests() -> Vec<(String, u64)> {
    sources()
        .into_iter()
        .map(|source| (source.path.clone(), digest(&source.path, &source.bytes)))
        .collect()
}

/// A digest (`README.md`, "Digests"): the xxh64, seed zero, of the name's length as a
/// little-endian `u64`, the name, the bytes' length as a little-endian `u64` and the bytes.
pub(crate) fn digest(name: &str, bytes: &[u8]) -> u64 {
    let mut whole = Vec::with_capacity(16 + name.len() + bytes.len());
    whole.extend_from_slice(&(name.len() as u64).to_le_bytes());
    whole.extend_from_slice(name.as_bytes());
    whole.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
    whole.extend_from_slice(bytes);
    xxh64(&whole, 0)
}

/// A mesh's positions, normals and triangles' indices, each triangle counter-clockwise seen
/// from outside.
type Shape = (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<u16>);

/// The floor: two triangles, facing +y.
fn floor() -> Shape {
    let half = Scalar::from_f64(FLOOR) * Scalar::HALF;
    let corners = [[-half, -half], [half, -half], [-half, half], [half, half]];
    let positions = corners.iter().map(|&[x, z]| narrowed([x, Scalar::ZERO, z])).collect();
    (positions, vec![[0.0, 1.0, 0.0]; 4], vec![0, 2, 1, 1, 2, 3])
}

/// The wall: a closed box of six faces, four vertices and two triangles each, the vertices
/// of a face written with its normal.
fn wall() -> Shape {
    let [length, height, thickness] = WALL.map(Scalar::from_f64);
    let (x, z) = (length * Scalar::HALF, thickness * Scalar::HALF);
    let (low, high) = ([-x, Scalar::ZERO, -z], [x, height, z]);
    let mut positions = Vec::with_capacity(24);
    let mut normals = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    // Each face by its axis and side; its corners run counter-clockwise seen from outside.
    for axis in 0..3 {
        for outward in [false, true] {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let side = if outward { high[axis] } else { low[axis] };
            let mut corners =
                [[low[u], low[v]], [high[u], low[v]], [high[u], high[v]], [low[u], high[v]]];
            if !outward {
                corners.reverse();
            }
            let first = u16::try_from(positions.len()).expect("24 vertices");
            for [a, b] in corners {
                let mut point = [Scalar::ZERO; 3];
                (point[axis], point[u], point[v]) = (side, a, b);
                positions.push(narrowed(point));
                let mut normal = [0.0; 3];
                normal[axis] = if outward { 1.0 } else { -1.0 };
                normals.push(normal);
            }
            indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
        }
    }
    (positions, normals, indices)
}

fn narrowed(point: [Scalar; 3]) -> [f32; 3] {
    point.map(Scalar::to_f32)
}

/// A mesh source of one level: the glTF document's text and its buffer's bytes, the buffer
/// named `bin`, with one opaque, one-sided material.
fn document(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    indices: &[u16],
    bin: &str,
) -> (Vec<u8>, Vec<u8>) {
    let mut buffer = Vec::new();
    let mut views = Vec::new();
    let mut view = |bytes: &[u8]| {
        let at = buffer.len();
        buffer.extend_from_slice(bytes);
        // Each view starts on a four-byte boundary, as a `FLOAT` accessor's must.
        buffer.resize(buffer.len().next_multiple_of(4), 0);
        views.push(Json::Object(vec![
            ("buffer", Json::integer(0u32)),
            ("byteOffset", Json::integer(at as u64)),
            ("byteLength", Json::integer(bytes.len() as u64)),
        ]));
        Json::integer((views.len() - 1) as u64)
    };
    let floats = |values: &[[f32; 3]]| -> Vec<u8> {
        values.iter().flatten().flat_map(|value| value.to_le_bytes()).collect()
    };
    let count = Json::integer(positions.len() as u64);
    let (low, high) = bounds(positions);
    let accessors = vec![
        Json::Object(vec![
            ("bufferView", view(&floats(positions))),
            ("componentType", Json::integer(5126u32)),
            ("count", count.clone()),
            ("type", Json::string("VEC3")),
            ("min", Json::Array(low.map(Json::float).to_vec())),
            ("max", Json::Array(high.map(Json::float).to_vec())),
        ]),
        Json::Object(vec![
            ("bufferView", view(&floats(normals))),
            ("componentType", Json::integer(5126u32)),
            ("count", count),
            ("type", Json::string("VEC3")),
        ]),
        Json::Object(vec![
            (
                "bufferView",
                view(&indices.iter().flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>()),
            ),
            ("componentType", Json::integer(5123u32)),
            ("count", Json::integer(indices.len() as u64)),
            ("type", Json::string("SCALAR")),
        ]),
    ];
    let primitive = Json::Object(vec![
        (
            "attributes",
            Json::Object(vec![("POSITION", Json::integer(0u32)), ("NORMAL", Json::integer(1u32))]),
        ),
        ("indices", Json::integer(2u32)),
        ("material", Json::integer(0u32)),
        ("mode", Json::integer(4u32)),
    ]);
    let material = Json::Object(vec![
        (
            "pbrMetallicRoughness",
            Json::Object(vec![
                (
                    "baseColorFactor",
                    Json::Array(vec![
                        Json::float(0.5),
                        Json::float(0.5),
                        Json::float(0.5),
                        Json::float(1.0),
                    ]),
                ),
                ("metallicFactor", Json::float(0.0)),
                ("roughnessFactor", Json::float(0.5)),
            ]),
        ),
        ("alphaMode", Json::string("OPAQUE")),
        ("doubleSided", Json::Bool(false)),
    ]);
    let document = Json::Object(vec![
        ("asset", Json::Object(vec![("version", Json::string("2.0"))])),
        ("scene", Json::integer(0u32)),
        (
            "scenes",
            Json::Array(vec![Json::Object(vec![(
                "nodes",
                Json::Array(vec![Json::integer(0u32)]),
            )])]),
        ),
        ("nodes", Json::Array(vec![Json::Object(vec![("mesh", Json::integer(0u32))])])),
        (
            "meshes",
            Json::Array(vec![Json::Object(vec![("primitives", Json::Array(vec![primitive]))])]),
        ),
        ("materials", Json::Array(vec![material])),
        ("accessors", Json::Array(accessors)),
        ("bufferViews", Json::Array(views)),
        (
            "buffers",
            Json::Array(vec![Json::Object(vec![
                ("uri", Json::string(bin)),
                ("byteLength", Json::integer(buffer.len() as u64)),
            ])]),
        ),
    ]);
    (document.text().into_bytes(), buffer)
}

/// The least and the greatest of each coordinate of `positions`, by compare and select.
pub(crate) fn bounds(positions: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for position in positions {
        for axis in 0..3 {
            if position[axis] < low[axis] {
                low[axis] = position[axis];
            }
            if position[axis] > high[axis] {
                high[axis] = position[axis];
            }
        }
    }
    (low, high)
}

/// The scene source (`tools/cook/README.md`, "The scene source"): the meshes, both listed in
/// `collision`, the two regions and the placements, in order.
fn scene() -> Source {
    let numbers =
        |values: &[f64]| Json::Array(values.iter().map(|&value| Json::Number(value)).collect());
    let regions = (0..2)
        .map(|region| {
            let [x, y] = CELLS[region];
            Json::Object(vec![
                ("guid", Json::string(REGION_GUIDS[region])),
                ("cell", numbers(&[f64::from(x), f64::from(y)])),
                ("seed", Json::Integer(SEEDS[region])),
                ("spawnable", Json::Array(Vec::new())),
            ])
        })
        .collect();
    let placements = PLACEMENTS
        .iter()
        .map(|&(mesh, translation)| {
            Json::Object(vec![
                ("mesh", Json::integer(mesh)),
                ("translation", numbers(&translation)),
                ("rotation", numbers(&[0.0, 0.0, 0.0, 1.0])),
                ("scale", Json::Number(1.0)),
            ])
        })
        .collect();
    let meshes = MESHES.iter().map(|stem| Json::string(format!("{stem}.gltf"))).collect();
    let document = Json::Object(vec![
        ("scene", Json::string(SCENE_GUID)),
        ("side", Json::Number(SIDE)),
        ("meshes", Json::Array(meshes)),
        ("collision", Json::Array(vec![Json::integer(0u32), Json::integer(1u32)])),
        ("regions", Json::Array(regions)),
        ("placements", Json::Array(placements)),
    ]);
    Source { path: PATH.to_owned(), bytes: document.text().into_bytes() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wall is a closed box: each edge of its triangles is met by exactly two, once in
    /// each direction, once its corners are taken by position; and each triangle's winding
    /// gives its face's normal.
    #[test]
    fn the_wall_is_a_closed_box_wound_outwards() {
        let (positions, normals, indices) = wall();
        let key = |index: u16| positions[usize::from(index)].map(f32::to_bits);
        let mut edges = std::collections::BTreeMap::new();
        for triangle in indices.chunks(3) {
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                *edges.entry((key(triangle[a]), key(triangle[b]))).or_insert(0) += 1;
            }
            let [a, b, c] = [0, 1, 2].map(|corner| positions[usize::from(triangle[corner])]);
            let (u, v) = (sub(b, a), sub(c, a));
            let cross =
                [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let normal = normals[usize::from(triangle[0])];
            let along: f32 = cross.iter().zip(normal).map(|(c, n)| c * n).sum();
            assert!(along > 0.0, "{triangle:?}");
        }
        assert_eq!(edges.len(), 36, "18 edges, each in both directions");
        for (&(a, b), &count) in &edges {
            assert_eq!(count, 1, "{a:?} to {b:?}");
            assert_eq!(edges.get(&(b, a)), Some(&1), "{a:?} to {b:?} is met back");
        }
    }

    fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }
}
