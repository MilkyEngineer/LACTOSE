//! The scene `reduced` (`README.md`, "The reduced scene"): 64 static quads of four emissive
//! colours in one region, what criterion 1(c) of the milestone 3 plan draws through the
//! client. Every byte is a function of the constants below and of nothing `Field` holds.

use lactose_math::Scalar;

use crate::Source;
use crate::json::Json;
use crate::wall::{bounds, digest};

/// The scene's name in `SCENES`.
pub(crate) const NAME: &str = "reduced";

/// The scene source's path below the sources.
const PATH: &str = "reduced.scene";

/// The scene's and the region's authored GUIDs, each `reduced` in ASCII and a number.
const SCENE_GUID: &str = "72656475636564000000000000000001";
const REGION_GUID: &str = "72656475636564000000000000000002";

/// The edge of a region's square cell, in metres: `terrain`'s, so that one client streams
/// either.
const SIDE: f64 = 128.0;

/// The kinds, each a mesh and its one material: the mesh source's stem, its emissive colour
/// and the half edge of its square, in metres.
const KINDS: [(&str, [f32; 3], f64); 4] = [
    ("reduced/red", [1.0, 0.0, 0.0], 0.35),
    ("reduced/cyan", [0.0, 1.0, 1.0], 0.28),
    ("reduced/yellow", [1.0, 1.0, 0.0], 0.35),
    ("reduced/blue", [0.0, 0.0, 1.0], 0.28),
];

/// The rows and the columns of the placements, and the steps between them, in metres.
const EDGE: u32 = 8;
const COLUMN: f64 = 1.2;
const ROW: f64 = 0.8;

/// The height of the lowest row, in metres: the rows are centred on y = 0.
const LOWEST: f64 = -2.8;

/// The placement moved nearer, and by what along x and z, in metres: seen from +z and above,
/// it hides part of what is behind it.
const NEARER: (u32, f64, f64) = (27, 0.8, 1.0);

/// The scene's sources, in byte order of the paths: the scene source and each mesh's
/// document and buffer.
pub(crate) fn sources() -> Vec<Source> {
    let mut sources = vec![scene()];
    for (stem, emissive, half) in KINDS {
        let bin = format!("{stem}.bin");
        let file = bin.rsplit('/').next().expect("a file name");
        let (text, buffer) = document(half, emissive, file);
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

/// A square of half edge `half` facing -z, so that the half turn the cook gives a source
/// turns it to +z: its glTF document's text and its buffer's bytes, the buffer named `bin`,
/// with one opaque, one-sided material that is black but for `emissive`.
fn document(half: f64, emissive: [f32; 3], bin: &str) -> (Vec<u8>, Vec<u8>) {
    let half = Scalar::from_f64(half).to_f32();
    let positions =
        [[half, -half, 0.0], [-half, -half, 0.0], [-half, half, 0.0], [half, half, 0.0]];
    let normals = [[0.0f32, 0.0, -1.0]; 4];
    let indices = [0u16, 1, 2, 0, 2, 3];
    let mut buffer: Vec<u8> = Vec::new();
    buffer.extend(positions.iter().flatten().flat_map(|value| value.to_le_bytes()));
    buffer.extend(normals.iter().flatten().flat_map(|value| value.to_le_bytes()));
    buffer.extend(indices.iter().flat_map(|index| index.to_le_bytes()));
    let view = |at: u32, length: u32| {
        Json::Object(vec![
            ("buffer", Json::integer(0u32)),
            ("byteOffset", Json::integer(at)),
            ("byteLength", Json::integer(length)),
        ])
    };
    let floats = |values: &[f32]| Json::Array(values.iter().map(|&v| Json::float(v)).collect());
    let (low, high) = bounds(&positions);
    let accessor = |view: u32, component: u32, count: u32, kind: &str| {
        vec![
            ("bufferView", Json::integer(view)),
            ("componentType", Json::integer(component)),
            ("count", Json::integer(count)),
            ("type", Json::string(kind)),
        ]
    };
    let mut position = accessor(0, 5126, 4, "VEC3");
    position.extend([("min", floats(&low)), ("max", floats(&high))]);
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
                ("baseColorFactor", floats(&[0.0, 0.0, 0.0, 1.0])),
                ("metallicFactor", Json::float(0.0)),
                ("roughnessFactor", Json::float(1.0)),
            ]),
        ),
        ("emissiveFactor", floats(&emissive)),
        ("alphaMode", Json::string("OPAQUE")),
        ("doubleSided", Json::Bool(false)),
    ]);
    let one = |value: Json| Json::Array(vec![value]);
    let document = Json::Object(vec![
        ("asset", Json::Object(vec![("version", Json::string("2.0"))])),
        ("scene", Json::integer(0u32)),
        ("scenes", one(Json::Object(vec![("nodes", one(Json::integer(0u32)))]))),
        ("nodes", one(Json::Object(vec![("mesh", Json::integer(0u32))]))),
        ("meshes", one(Json::Object(vec![("primitives", one(primitive))]))),
        ("materials", one(material)),
        (
            "accessors",
            Json::Array(vec![
                Json::Object(position),
                Json::Object(accessor(1, 5126, 4, "VEC3")),
                Json::Object(accessor(2, 5123, 6, "SCALAR")),
            ]),
        ),
        ("bufferViews", Json::Array(vec![view(0, 48), view(48, 48), view(96, 12)])),
        (
            "buffers",
            one(Json::Object(vec![
                ("uri", Json::string(bin)),
                ("byteLength", Json::integer(buffer.len() as u64)),
            ])),
        ),
    ]);
    (document.text().into_bytes(), buffer)
}

/// The translation of the placement `index`, the rows from the top: the first column at
/// x = 0, the least x of the region's cell, and every placement but the nearer one in the
/// plane z = 0.
fn translation(index: u32) -> [Scalar; 3] {
    let along = |step: f64, count: u32| Scalar::from_f64(step) * Scalar::from_f64(count.into());
    let mut at = [
        along(COLUMN, index % EDGE),
        Scalar::from_f64(LOWEST) + along(ROW, EDGE - 1 - index / EDGE),
        Scalar::ZERO,
    ];
    let (nearer, x, z) = NEARER;
    if index == nearer {
        at[0] += Scalar::from_f64(x);
        at[2] = Scalar::from_f64(z);
    }
    at
}

/// The scene source (`tools/cook/README.md`, "The scene source"): the four meshes, the region
/// and the placements, in order.
fn scene() -> Source {
    let numbers = |values: &[f64]| Json::Array(values.iter().map(|&v| Json::Number(v)).collect());
    let region = Json::Object(vec![
        ("guid", Json::string(REGION_GUID)),
        ("cell", numbers(&[0.0, 0.0])),
        ("seed", Json::Integer(1)),
        ("spawnable", Json::Array(Vec::new())),
    ]);
    let placements = (0..EDGE * EDGE)
        .map(|index| {
            let (row, column) = (index / EDGE, index % EDGE);
            Json::Object(vec![
                ("mesh", Json::integer((column + 2 * row) % 4)),
                ("translation", numbers(&translation(index).map(Scalar::to_f64))),
                ("rotation", numbers(&[0.0, 0.0, 0.0, 1.0])),
                ("scale", Json::Number(1.0)),
            ])
        })
        .collect();
    let meshes = KINDS.iter().map(|(stem, ..)| Json::string(format!("{stem}.gltf"))).collect();
    let document = Json::Object(vec![
        ("scene", Json::string(SCENE_GUID)),
        ("side", Json::Number(SIDE)),
        ("meshes", Json::Array(meshes)),
        ("regions", Json::Array(vec![region])),
        ("placements", Json::Array(placements)),
    ]);
    Source { path: PATH.to_owned(), bytes: document.text().into_bytes() }
}
