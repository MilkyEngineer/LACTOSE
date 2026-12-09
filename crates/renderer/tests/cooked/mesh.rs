//! The mesh's golden bytes (`README.md`, "Cooked kinds"; D150): a mesh written out by hand
//! from the README's statement of its bytes, independent of the encoder. The test fails
//! where `encode` or `decode` changes a byte while `FORMAT_VERSION` stays one: a changed
//! form raises the version, and this module is rewritten with it.

use lactose_asset_api::{Asset, AssetId, AssetRef, Loader};
use lactose_core::ErrorKind;
use lactose_renderer::{
    Mesh, MeshCluster, MeshLevel, MeshLoader, MeshPart, Pipeline, SkinVertex, Vertex,
};

use super::{assert_refused, word};

/// `f32` bits, written out: the golden bytes hold no float the test formats.
const ZERO: [u8; 4] = [0, 0, 0, 0];
const QUARTER: [u8; 4] = [0, 0, 0x80, 0x3E];
const HALF: [u8; 4] = [0, 0, 0, 0x3F];
const ONE: [u8; 4] = [0, 0, 0x80, 0x3F];
const TWO: [u8; 4] = [0, 0, 0, 0x40];
const MINUS_ONE: [u8; 4] = [0, 0, 0x80, 0xBF];

const FIRST: u64 = 0x0102_0304_0506_0708;
const SECOND: u64 = 0x11;

/// A skinned mesh of two levels: the finer one part, alpha-tested, of one cluster of one
/// triangle with the second material; the coarser one part of one cluster of two triangles
/// with the first. Every two neighbouring fields of one width differ, so a swap the
/// encoder and the decoder share changes the bytes.
pub(crate) fn mesh() -> Mesh {
    let vertex = |position, normal, uv| Vertex { position, normal, uv };
    let skin = |joints, weights| SkinVertex { joints, weights };
    Mesh {
        radius: 2.0,
        bones: 2,
        levels: vec![MeshLevel { switch: 0.5, parts: 1 }, MeshLevel { switch: 0.0, parts: 1 }],
        parts: vec![
            MeshPart {
                pipeline: Pipeline::new(Pipeline::SKINNED | Pipeline::ALPHA_TESTED).unwrap(),
                clusters: 1,
            },
            MeshPart { pipeline: Pipeline::new(Pipeline::SKINNED).unwrap(), clusters: 1 },
        ],
        clusters: vec![
            MeshCluster { vertices: 3, triangles: 1, material: 1 },
            MeshCluster { vertices: 4, triangles: 2, material: 0 },
        ],
        materials: vec![
            AssetRef::new(AssetId::from_bits(FIRST)),
            AssetRef::new(AssetId::from_bits(SECOND)),
        ],
        vertices: vec![
            vertex([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0]),
            vertex([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0]),
            vertex([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [0.5, 1.0]),
            vertex([-1.0, -1.0, 0.0], [0.0, 0.0, -1.0], [0.0, 0.25]),
            vertex([1.0, -1.0, 0.0], [0.0, 0.0, -1.0], [1.0, 0.25]),
            vertex([1.0, 1.0, 0.0], [0.0, 0.0, -1.0], [1.0, 1.0]),
            vertex([-1.0, 1.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0]),
        ],
        indices: vec![2, 0, 1, 0, 1, 2, 0, 2, 3],
        skin: vec![
            skin([0, 1, 0, 0], [200, 55, 0, 0]),
            skin([1, 0, 0, 0], [255, 0, 0, 0]),
            skin([1, 0, 0, 0], [128, 127, 0, 0]),
            skin([0, 0, 0, 0], [255, 0, 0, 0]),
            skin([0, 1, 0, 0], [1, 254, 0, 0]),
            skin([1, 0, 0, 0], [100, 100, 55, 0]),
            skin([0, 1, 0, 0], [64, 64, 64, 63]),
        ],
    }
}

/// [`mesh`]'s bytes, field by field.
pub(crate) fn golden() -> Vec<u8> {
    [
        &word(1)[..], // the format version
        &TWO,         // radius
        &word(2),     // bones
        &word(2),     // levels
        &word(2),     // parts
        &word(2),     // clusters
        &word(2),     // materials
        &word(7),     // vertices
        &word(3),     // triangles
        &HALF,        // level 0: switch
        &word(1),     // parts
        &ZERO,        // level 1: switch
        &word(1),     // parts
        &word(5),     // part 0: pipeline, `SKINNED | ALPHA_TESTED`
        &word(1),     // clusters
        &word(4),     // part 1: pipeline, `SKINNED`
        &word(1),     // clusters
        &word(3),     // cluster 0: vertices
        &word(1),     // triangles
        &word(1),     // material
        &word(4),     // cluster 1: vertices
        &word(2),     // triangles
        &word(0),     // material
        &FIRST.to_le_bytes(),
        &SECOND.to_le_bytes(),
        &[ONE, ZERO, ZERO, ZERO, ZERO, ONE, ZERO, ZERO].concat(),
        &[ZERO, ONE, ZERO, ZERO, ZERO, ONE, ONE, ZERO].concat(),
        &[ZERO, ZERO, ONE, ZERO, ONE, ZERO, HALF, ONE].concat(),
        &[MINUS_ONE, MINUS_ONE, ZERO, ZERO, ZERO, MINUS_ONE, ZERO, QUARTER].concat(),
        &[ONE, MINUS_ONE, ZERO, ZERO, ZERO, MINUS_ONE, ONE, QUARTER].concat(),
        &[ONE, ONE, ZERO, ZERO, ZERO, MINUS_ONE, ONE, ONE].concat(),
        &[MINUS_ONE, ONE, ZERO, ZERO, ZERO, MINUS_ONE, ZERO, ONE].concat(),
        &[2, 0, 1, 0, 1, 2, 0, 2, 3], // the triangles' local indices
        &[0, 1, 0, 0, 200, 55, 0, 0],
        &[1, 0, 0, 0, 255, 0, 0, 0],
        &[1, 0, 0, 0, 128, 127, 0, 0],
        &[0, 0, 0, 0, 255, 0, 0, 0],
        &[0, 1, 0, 0, 1, 254, 0, 0],
        &[1, 0, 0, 0, 100, 100, 55, 0],
        &[0, 1, 0, 0, 64, 64, 64, 63],
    ]
    .concat()
}

#[test]
fn the_mesh_is_its_golden_bytes_at_version_one() {
    assert_eq!(Mesh::FORMAT_VERSION, 1, "a new version rewrites this module's bytes");
    let mesh = mesh();
    mesh.validate().unwrap();
    let golden = golden();
    assert_eq!(golden.len(), 36 + 2 * 8 + 2 * 8 + 2 * 12 + 2 * 8 + 7 * 32 + 3 * 3 + 7 * 8);
    assert_eq!(mesh.encode(), golden);
    assert_eq!(Mesh::decode(&golden).unwrap(), mesh);
}

/// Without bones the skin stream is absent from the bytes, and its count is the vertices'.
#[test]
fn a_mesh_without_bones_has_no_skin_bytes() {
    let mut mesh = mesh();
    mesh.bones = 0;
    mesh.skin.clear();
    for part in &mut mesh.parts {
        part.pipeline = Pipeline::new(part.pipeline.index() & !Pipeline::SKINNED).unwrap();
    }
    let mut golden = golden();
    golden.truncate(golden.len() - 7 * 8);
    golden[8..12].copy_from_slice(&word(0));
    golden[52..56].copy_from_slice(&word(1));
    golden[60..64].copy_from_slice(&word(0));
    assert_eq!(mesh.encode(), golden);
    assert_eq!(Mesh::decode(&golden).unwrap(), mesh);
}

/// The round trip both ways, on the golden mesh and on bytes decoded from it.
#[test]
fn decode_inverts_encode_and_encode_inverts_decode() {
    let mesh = mesh();
    assert_eq!(Mesh::decode(&mesh.encode()).unwrap(), mesh);
    let golden = golden();
    assert_eq!(Mesh::decode(&golden).unwrap().encode(), golden);
}

#[test]
fn bytes_of_another_version_are_a_version_mismatch() {
    for version in [0, 2, u32::MAX] {
        let mut bytes = golden();
        bytes[..4].copy_from_slice(&word(version));
        assert_refused(Mesh::decode(&bytes), ErrorKind::VersionMismatch, "format version");
    }
    // Read before any count: a header of another version alone is not refused for its
    // length.
    assert_refused(Mesh::decode(&word(2)), ErrorKind::VersionMismatch, "format version");
}

#[test]
fn bytes_shorter_or_longer_than_their_counts_are_refused() {
    let golden = golden();
    for length in [0, 3, 4, 35, 36, golden.len() - 1] {
        assert_refused(Mesh::decode(&golden[..length]), ErrorKind::InvalidData, "bytes");
    }
    let mut longer = golden.clone();
    longer.push(0);
    assert_refused(Mesh::decode(&longer), ErrorKind::InvalidData, "bytes");
    // A count the bytes cannot hold is refused before anything is allocated for it.
    for at in [12, 16, 20, 24, 28, 32] {
        let mut bytes = golden.clone();
        bytes[at..at + 4].copy_from_slice(&word(u32::MAX));
        assert_refused(Mesh::decode(&bytes), ErrorKind::InvalidData, "bytes");
    }
}

#[test]
fn bytes_of_a_mesh_validate_refuses_are_refused() {
    // The first skin vertex's weights summing to 254, the version left at one.
    let mut bytes = golden();
    let first_weight = bytes.len() - 7 * 8 + 4;
    bytes[first_weight] -= 1;
    assert_refused(Mesh::decode(&bytes), ErrorKind::InvalidData, "skin");
    // A pipeline index past the sixteen.
    let mut bytes = golden();
    bytes[52..56].copy_from_slice(&word(16));
    assert_refused(Mesh::decode(&bytes), ErrorKind::InvalidData, "pipeline");
    // A cluster's local index at its vertex count.
    let mut bytes = golden();
    let indices = 36 + 16 + 16 + 24 + 16 + 7 * 32;
    bytes[indices] = 3;
    assert_refused(Mesh::decode(&bytes), ErrorKind::InvalidData, "indices");
}

/// The loader holds the declared dependencies to the mesh's materials as a set, in
/// ascending order, as a cooked header lists them.
#[test]
fn the_loader_holds_its_dependencies_to_the_materials() {
    let golden = golden();
    let [first, second] = [FIRST, SECOND].map(AssetId::from_bits);
    let ascending = if first < second { [first, second] } else { [second, first] };
    assert_eq!(MeshLoader.load(&golden, &ascending).unwrap(), mesh());
    let other = AssetId::from_bits(0x99);
    let others: [&[AssetId]; 6] = [
        &[],
        &ascending[..1],
        &[ascending[1], ascending[0]],
        &[ascending[0], ascending[0], ascending[1]],
        &[ascending[0], ascending[1], other],
        &[ascending[0], other],
    ];
    for declared in others {
        assert_refused(MeshLoader.load(&golden, declared), ErrorKind::InvalidData, "dependencies");
    }
}
