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
const THIRD: u64 = 0x2200;
const FOURTH: u64 = 0x0330_0000_0000_0000;

/// A skinned mesh of two levels. The finer one has two parts: one cluster of one triangle,
/// then an alpha-tested part of three clusters, of one, two and one triangles; the coarser
/// one has one part of one cluster of one triangle. The counts of the header are pairwise
/// distinct, and every two neighbouring fields of one width differ, so a swap the encoder
/// and the decoder share changes the bytes.
pub(crate) fn mesh() -> Mesh {
    let vertex = |position, normal, uv| Vertex { position, normal, uv };
    let skin = |joints, weights| SkinVertex { joints, weights };
    let cluster = |vertices, triangles, material| MeshCluster { vertices, triangles, material };
    let skinned = Pipeline::new(Pipeline::SKINNED).unwrap();
    let alpha_tested = Pipeline::new(Pipeline::SKINNED | Pipeline::ALPHA_TESTED).unwrap();
    Mesh {
        radius: 2.0,
        bones: 7,
        levels: vec![MeshLevel { switch: 0.5, parts: 2 }, MeshLevel { switch: 0.0, parts: 1 }],
        parts: vec![
            MeshPart { pipeline: skinned, clusters: 1 },
            MeshPart { pipeline: alpha_tested, clusters: 3 },
            MeshPart { pipeline: skinned, clusters: 1 },
        ],
        clusters: vec![
            cluster(3, 1, 3),
            cluster(3, 1, 1),
            cluster(4, 2, 2),
            cluster(3, 1, 0),
            cluster(3, 1, 1),
        ],
        materials: [FIRST, SECOND, THIRD, FOURTH]
            .map(|bits| AssetRef::new(AssetId::from_bits(bits)))
            .to_vec(),
        vertices: vec![
            vertex([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0]),
            vertex([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0]),
            vertex([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [0.5, 1.0]),
            vertex([-1.0, -1.0, 0.0], [0.0, 0.0, -1.0], [0.0, 0.25]),
            vertex([1.0, -1.0, 0.0], [0.0, 0.0, -1.0], [1.0, 0.25]),
            vertex([1.0, 1.0, 0.0], [0.0, 0.0, -1.0], [1.0, 1.0]),
            vertex([-1.0, 1.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0]),
            vertex([0.5, 0.5, 1.0], [1.0, 0.0, 0.0], [0.25, 0.5]),
            vertex([0.25, -1.0, 0.5], [-1.0, 0.0, 0.0], [1.0, 0.25]),
            vertex([0.0, -1.0, -1.0], [0.0, -1.0, 0.0], [0.5, 0.0]),
            vertex([2.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.5]),
            vertex([0.0, 2.0, 0.0], [0.0, 1.0, 0.0], [0.5, 0.5]),
            vertex([0.0, 0.0, 2.0], [0.0, 0.0, 1.0], [0.0, 0.5]),
            vertex([1.0, 1.0, 1.0], [0.0, 1.0, 0.0], [0.25, 1.0]),
            vertex([-1.0, 0.0, 1.0], [0.0, 0.0, 1.0], [1.0, 0.0]),
            vertex([0.0, 0.5, -1.0], [0.0, 0.0, -1.0], [0.0, 1.0]),
        ],
        indices: vec![2, 0, 1, 0, 1, 2, 0, 2, 3, 3, 1, 0, 1, 2, 0, 0, 2, 1],
        skin: vec![
            skin([0, 1, 0, 0], [200, 55, 0, 0]),
            skin([1, 0, 0, 0], [255, 0, 0, 0]),
            skin([1, 0, 0, 0], [128, 127, 0, 0]),
            skin([0, 0, 0, 0], [255, 0, 0, 0]),
            skin([0, 1, 0, 0], [1, 254, 0, 0]),
            skin([1, 0, 0, 0], [100, 100, 55, 0]),
            skin([0, 1, 0, 0], [64, 64, 64, 63]),
            skin([6, 2, 0, 0], [150, 105, 0, 0]),
            skin([3, 4, 5, 0], [85, 85, 85, 0]),
            skin([5, 0, 0, 0], [255, 0, 0, 0]),
            skin([2, 3, 0, 0], [10, 245, 0, 0]),
            skin([4, 6, 1, 2], [60, 70, 80, 45]),
            skin([6, 0, 0, 0], [255, 0, 0, 0]),
            skin([3, 0, 0, 0], [255, 0, 0, 0]),
            skin([2, 5, 0, 0], [128, 127, 0, 0]),
            skin([0, 6, 0, 0], [5, 250, 0, 0]),
        ],
    }
}

/// The offsets of the golden bytes' parts: the header and the levels come before the
/// parts; the clusters and the materials before the vertices, then the indices and the
/// skin.
const PARTS: usize = 36 + 2 * 8;
const VERTICES: usize = PARTS + 3 * 8 + 5 * 12 + 4 * 8;
const INDICES: usize = VERTICES + 16 * 32;
const SKIN: usize = INDICES + 6 * 3;

/// [`mesh`]'s bytes, field by field.
pub(crate) fn golden() -> Vec<u8> {
    [
        &word(1)[..], // the format version
        &TWO,         // radius
        &word(7),     // bones
        &word(2),     // levels
        &word(3),     // parts
        &word(5),     // clusters
        &word(4),     // materials
        &word(16),    // vertices
        &word(6),     // triangles
        &HALF,        // level 0: switch
        &word(2),     // parts
        &ZERO,        // level 1: switch
        &word(1),     // parts
        &word(4),     // part 0: pipeline, `SKINNED`
        &word(1),     // clusters
        &word(5),     // part 1: pipeline, `SKINNED | ALPHA_TESTED`
        &word(3),     // clusters
        &word(4),     // part 2: pipeline, `SKINNED`
        &word(1),     // clusters
        // Each cluster: its vertices, its triangles and its material.
        &[word(3), word(1), word(3)].concat(),
        &[word(3), word(1), word(1)].concat(),
        &[word(4), word(2), word(2)].concat(),
        &[word(3), word(1), word(0)].concat(),
        &[word(3), word(1), word(1)].concat(),
        &FIRST.to_le_bytes(),
        &SECOND.to_le_bytes(),
        &THIRD.to_le_bytes(),
        &FOURTH.to_le_bytes(),
        // Each vertex: its position, its normal and its texture coordinates.
        &[ONE, ZERO, ZERO, ZERO, ZERO, ONE, ZERO, ZERO].concat(),
        &[ZERO, ONE, ZERO, ZERO, ZERO, ONE, ONE, ZERO].concat(),
        &[ZERO, ZERO, ONE, ZERO, ONE, ZERO, HALF, ONE].concat(),
        &[MINUS_ONE, MINUS_ONE, ZERO, ZERO, ZERO, MINUS_ONE, ZERO, QUARTER].concat(),
        &[ONE, MINUS_ONE, ZERO, ZERO, ZERO, MINUS_ONE, ONE, QUARTER].concat(),
        &[ONE, ONE, ZERO, ZERO, ZERO, MINUS_ONE, ONE, ONE].concat(),
        &[MINUS_ONE, ONE, ZERO, ZERO, ZERO, MINUS_ONE, ZERO, ONE].concat(),
        &[HALF, HALF, ONE, ONE, ZERO, ZERO, QUARTER, HALF].concat(),
        &[QUARTER, MINUS_ONE, HALF, MINUS_ONE, ZERO, ZERO, ONE, QUARTER].concat(),
        &[ZERO, MINUS_ONE, MINUS_ONE, ZERO, MINUS_ONE, ZERO, HALF, ZERO].concat(),
        &[TWO, ZERO, ZERO, ONE, ZERO, ZERO, ONE, HALF].concat(),
        &[ZERO, TWO, ZERO, ZERO, ONE, ZERO, HALF, HALF].concat(),
        &[ZERO, ZERO, TWO, ZERO, ZERO, ONE, ZERO, HALF].concat(),
        &[ONE, ONE, ONE, ZERO, ONE, ZERO, QUARTER, ONE].concat(),
        &[MINUS_ONE, ZERO, ONE, ZERO, ZERO, ONE, ONE, ZERO].concat(),
        &[ZERO, HALF, MINUS_ONE, ZERO, ZERO, MINUS_ONE, ZERO, ONE].concat(),
        // The triangles' local indices, cluster by cluster.
        &[2, 0, 1, 0, 1, 2, 0, 2, 3, 3, 1, 0, 1, 2, 0, 0, 2, 1],
        // Each skin vertex: its four joints, then its four weights.
        &[0, 1, 0, 0, 200, 55, 0, 0],
        &[1, 0, 0, 0, 255, 0, 0, 0],
        &[1, 0, 0, 0, 128, 127, 0, 0],
        &[0, 0, 0, 0, 255, 0, 0, 0],
        &[0, 1, 0, 0, 1, 254, 0, 0],
        &[1, 0, 0, 0, 100, 100, 55, 0],
        &[0, 1, 0, 0, 64, 64, 64, 63],
        &[6, 2, 0, 0, 150, 105, 0, 0],
        &[3, 4, 5, 0, 85, 85, 85, 0],
        &[5, 0, 0, 0, 255, 0, 0, 0],
        &[2, 3, 0, 0, 10, 245, 0, 0],
        &[4, 6, 1, 2, 60, 70, 80, 45],
        &[6, 0, 0, 0, 255, 0, 0, 0],
        &[3, 0, 0, 0, 255, 0, 0, 0],
        &[2, 5, 0, 0, 128, 127, 0, 0],
        &[0, 6, 0, 0, 5, 250, 0, 0],
    ]
    .concat()
}

#[test]
fn the_mesh_is_its_golden_bytes_at_version_one() {
    assert_eq!(Mesh::FORMAT_VERSION, 1, "a new version rewrites this module's bytes");
    let mesh = mesh();
    mesh.validate().unwrap();
    let golden = golden();
    assert_eq!(golden.len(), SKIN + 16 * 8);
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
    golden.truncate(SKIN);
    golden[8..12].copy_from_slice(&word(0));
    for (part, pipeline) in [0, 1, 0].into_iter().enumerate() {
        golden[PARTS + 8 * part..][..4].copy_from_slice(&word(pipeline));
    }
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
    let first_weight = SKIN + 4;
    bytes[first_weight] -= 1;
    assert_refused(Mesh::decode(&bytes), ErrorKind::InvalidData, "skin");
    // A pipeline index past the sixteen.
    let mut bytes = golden();
    bytes[PARTS..PARTS + 4].copy_from_slice(&word(16));
    assert_refused(Mesh::decode(&bytes), ErrorKind::InvalidData, "pipeline");
    // A cluster's local index at its vertex count.
    let mut bytes = golden();
    bytes[INDICES] = 3;
    assert_refused(Mesh::decode(&bytes), ErrorKind::InvalidData, "indices");
}

/// The loader holds the declared dependencies to the mesh's materials as a set, in
/// ascending order, as a cooked header lists them.
#[test]
fn the_loader_holds_its_dependencies_to_the_materials() {
    let golden = golden();
    let mut ascending = [FIRST, SECOND, THIRD, FOURTH].map(AssetId::from_bits);
    ascending.sort_unstable();
    assert_eq!(MeshLoader.load(&golden, &ascending).unwrap(), mesh());
    let other = AssetId::from_bits(0x99);
    let [first, second, third, fourth] = ascending;
    let others: [&[AssetId]; 6] = [
        &[],
        &ascending[..3],
        &[second, first, third, fourth],
        &[first, first, second, third, fourth],
        &[first, second, third, fourth, other],
        &[first, second, third, other],
    ];
    for declared in others {
        assert_refused(MeshLoader.load(&golden, declared), ErrorKind::InvalidData, "dependencies");
    }
}
