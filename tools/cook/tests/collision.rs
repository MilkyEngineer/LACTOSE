//! A source's collision export (`README.md`, "The collision kind"): the triangles of the
//! mesh the source cooks to, at its finest level, written in the cooked form
//! `lactose-physics-api` states and loaded through its loader over Rapier's builder.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use crate::common::Gltf;
use crate::mesh::{grid, grid_indices, grid_primitive, triangles};

use lactose_asset_api::{Asset as _, AssetKind, Loader as _};
use lactose_cook::{collision_export, cook_in_memory};
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{CollisionMesh, CollisionMeshLoader, MeshSource, MeshSurface, Ray};
use lactose_renderer::Mesh;
use serde_json::json;

/// The mesh `files` cook to under `stem`, decoded from its cooked bytes.
fn cooked_mesh(files: Vec<(String, Vec<u8>)>, stem: &str) -> Mesh {
    let sources: BTreeMap<String, Vec<u8>> = files.into_iter().collect();
    let assets = cook_in_memory(&sources).unwrap();
    let name = format!("{stem}.mesh");
    let (_, mesh) = assets.iter().find(|(published, _)| published.name == name).unwrap();
    // The export is no asset: the source cooks to no collision.
    let kinds: Vec<AssetKind> = assets.iter().map(|(_, asset)| asset.header.kind()).collect();
    assert!(!kinds.contains(&CollisionMesh::KIND), "{kinds:?}");
    Mesh::decode(&mesh.bytes).unwrap()
}

/// `[x, y, z]` widened to scalars exactly.
fn widened([x, y, z]: [f32; 3]) -> Vec3 {
    let [x, y, z] = [x, y, z].map(|c| Scalar::from_f64(f64::from(c)));
    Vec3::new(x, y, z)
}

/// The grid `n`'s vertices placed by `place` in the source's root space and turned into the
/// engine's frame, each once in the order its triangles first name it, and the triangles as
/// indices into them: a cluster's form, which the export keeps.
fn expected(n: u32, place: impl Fn([f32; 3]) -> [f32; 3]) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
    let [positions, _, _] = grid(n);
    let mut met: Vec<u32> = Vec::new();
    let mut corners = Vec::new();
    for index in grid_indices(n) {
        let at = met.iter().position(|&seen| seen == index).unwrap_or_else(|| {
            met.push(index);
            met.len() - 1
        });
        corners.push(u32::try_from(at).unwrap());
    }
    let vertices = met
        .iter()
        .map(|&index| {
            let at = 3 * index as usize;
            let [x, y, z] = place([positions[at], positions[at + 1], positions[at + 2]]);
            [-x + 0.0, y, -z + 0.0]
        })
        .collect();
    (vertices, corners.chunks(3).map(|t| [t[0], t[1], t[2]]).collect())
}

/// The cooked form of `vertices` and `triangles` with the default surface, written from
/// `crates/physics-api/README.md`'s statement: little-endian, each field at its width, in
/// order, with no padding.
fn stated(vertices: &[[f32; 3]], triangles: &[[u32; 3]]) -> Vec<u8> {
    let surface = MeshSurface::default();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&u32::try_from(Scalar::BYTES).unwrap().to_le_bytes());
    bytes.extend_from_slice(&surface.friction.to_canonical_bits().to_le_bytes());
    bytes.extend_from_slice(&surface.restitution.to_canonical_bits().to_le_bytes());
    bytes.extend_from_slice(&surface.groups.membership.to_le_bytes());
    bytes.extend_from_slice(&surface.groups.filter.to_le_bytes());
    bytes.extend_from_slice(&u32::try_from(vertices.len()).unwrap().to_le_bytes());
    for component in vertices.iter().flatten() {
        let scalar = Scalar::from_f64(f64::from(*component));
        bytes.extend_from_slice(&scalar.to_canonical_bits().to_le_bytes());
    }
    bytes.extend_from_slice(&u32::try_from(triangles.len()).unwrap().to_le_bytes());
    for index in triangles.iter().flatten() {
        bytes.extend_from_slice(&index.to_le_bytes());
    }
    bytes
}

/// A source of one mesh node, moved, scaled and turned a quarter about `+Y`, drawing a grid
/// of eight triangles: its export is those triangles where the mesh kind draws them, in the
/// stated bytes, and they load through the collision kind's loader over Rapier's builder into
/// a mesh a ray finds where the source puts it.
#[test]
fn a_source_exports_its_collision_in_the_stated_bytes() {
    let mut gltf = Gltf::default();
    let primitive = grid_primitive(&mut gltf, 2, None);
    gltf.json["meshes"] = json!([{ "primitives": [primitive] }]);
    let half = core::f64::consts::FRAC_1_SQRT_2;
    gltf.json["nodes"] = json!([{
        "mesh": 0,
        "translation": [1, 2, 3],
        "rotation": [0, half, 0, half],
        "scale": [2, 2, 2],
    }]);
    let mesh = cooked_mesh(gltf.files("props/slab"), "props/slab");
    let export = collision_export(&mesh);

    // A quarter turn about +Y takes (x, y, z) to (z, y, -x), after the scale and before the
    // move; the half turn then negates x and z. The node's rotation is rounded as the source
    // holds it, so the export is compared with the positions the mesh kind drew, each within
    // a millionth of where the source puts it.
    let (placed, faces) = expected(2, |[x, y, z]| [2.0 * z + 1.0, 2.0 * y + 2.0, -2.0 * x + 3.0]);
    let drawn = triangles(&mesh, 0);
    assert_eq!(drawn.len(), faces.len());
    let mut vertices: Vec<[f32; 3]> = vec![[f32::NAN; 3]; placed.len()];
    for (triangle, face) in drawn.iter().zip(&faces) {
        for (vertex, &index) in triangle.iter().zip(face) {
            let near = vertex
                .position
                .iter()
                .zip(placed[index as usize])
                .all(|(a, b)| (a - b).abs() <= 1e-6);
            assert!(near, "vertex {index}: drawn {:?}, placed {placed:?}", vertex.position);
            vertices[index as usize] = vertex.position;
        }
    }
    let wanted = MeshSource {
        vertices: vertices.iter().copied().map(widened).collect(),
        triangles: faces.clone(),
        surface: MeshSurface::default(),
    };
    assert_eq!(export, wanted);

    let mut bytes = Vec::new();
    export.encode(&mut bytes).unwrap();
    assert_eq!(bytes, stated(&vertices, &faces));
    assert_eq!(bytes.len(), 24 + 2 * Scalar::BYTES + 3 * Scalar::BYTES * 9 + 12 * 8);

    let loader = CollisionMeshLoader::new(lactose_physics_rapier::mesh_builder());
    let loaded = loader.load(&bytes, &[]).unwrap();
    assert_eq!(loaded.cooked_len(), bytes.len() as u64);
    assert_eq!(loaded.surface(), MeshSurface::default());
    let built = lactose_physics_rapier::mesh_builder().build(wanted).unwrap();
    assert_eq!(loaded.structure_hash(), built.structure_hash());
    // The slab spans x and z from -3 to -1 at height 2: a ray down through (-2, 10, -2)
    // meets it eight units below.
    let down = Ray::new(
        Vec3::new(Scalar::from_i32(-2), Scalar::from_i32(10), Scalar::from_i32(-2)),
        -Vec3::Y,
        Scalar::from_i32(20),
    );
    let hit = loaded.cast_ray(&down).expect("the slab");
    assert!((hit.distance.to_f64() - 8.0).abs() < 1e-6, "{hit:?}");
}

/// A source of two levels: the export is the finest level's triangles alone, level 0's, as
/// the mesh kind draws them, and none of level 1's.
#[test]
fn the_export_reads_the_finest_level_alone() {
    let mut gltf = Gltf::default();
    let finest = grid_primitive(&mut gltf, 2, None);
    let coarser = grid_primitive(&mut gltf, 1, None);
    let mark = |index: u32, switch: f64| json!({ "lactose": { "level": { "index": index, "switch": switch } } });
    gltf.json["meshes"] = json!([
        { "name": "coarser", "primitives": [coarser], "extras": mark(1, 0.125) },
        { "name": "finest", "primitives": [finest], "extras": mark(0, 0.5) },
    ]);
    gltf.json["nodes"] = json!([
        { "name": "lods", "children": [1, 2] },
        { "name": "far", "mesh": 0, "translation": [0, 5, 0] },
        { "name": "near", "mesh": 1, "translation": [0, 1, 0] },
    ]);
    let mesh = cooked_mesh(gltf.files("props/lods"), "props/lods");
    assert_eq!(mesh.levels.len(), 2);
    assert_eq!(triangles(&mesh, 1).len(), 2);
    let export = collision_export(&mesh);
    let drawn: Vec<Vec3> =
        triangles(&mesh, 0).iter().flatten().map(|vertex| widened(vertex.position)).collect();
    let exported: Vec<Vec3> =
        export.triangles.iter().flatten().map(|&index| export.vertices[index as usize]).collect();
    assert_eq!(exported, drawn);
    let (vertices, faces) = expected(2, |[x, y, z]| [x, y + 1.0, z]);
    assert_eq!(export.vertices, vertices.into_iter().map(widened).collect::<Vec<_>>());
    assert_eq!(export.triangles, faces, "level 0's eight triangles and none of level 1's two");
}

/// A grid of 512 triangles, which the mesh kind cooks to more than one cluster: the export's
/// triangles are the drawn ones, position for position, so each cluster's indices are offset
/// to its own vertices.
#[test]
fn the_export_offsets_each_clusters_triangles_to_its_own_vertices() {
    let mut gltf = Gltf::default();
    let primitive = grid_primitive(&mut gltf, 16, None);
    gltf.json["meshes"] = json!([{ "primitives": [primitive] }]);
    gltf.json["nodes"] = json!([{ "mesh": 0 }]);
    let mesh = cooked_mesh(gltf.files("props/big"), "props/big");
    assert!(mesh.clusters.len() > 1, "one cluster");
    let export = collision_export(&mesh);
    let drawn: Vec<Vec3> =
        triangles(&mesh, 0).iter().flatten().map(|vertex| widened(vertex.position)).collect();
    let exported: Vec<Vec3> =
        export.triangles.iter().flatten().map(|&index| export.vertices[index as usize]).collect();
    assert_eq!(exported.len(), 3 * 512);
    assert_eq!(exported, drawn);
    export.encode(&mut Vec::new()).unwrap();
}

/// A source the mesh kind accepts and draws, three of whose triangles name three distinct
/// vertices two of which share a position (a seam's split vertex, which differs in its
/// texture coordinate), the shared position first and second, first and third, and second
/// and third: the export leaves those three out and keeps the other two, so it is written,
/// where keeping any of them would fail the cook.
#[test]
fn the_export_leaves_out_a_triangle_of_two_equal_positions() {
    let mut gltf = Gltf::default();
    // A quad of two triangles, and three over vertices 1 and 4, which share a position, in
    // each of the three places a pair of corners can take.
    let positions = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0];
    let position = gltf.floats("VEC3", &positions);
    let normal = gltf.floats("VEC3", &[0.0, 1.0, 0.0].repeat(5));
    let uv = gltf.floats("VEC2", &[0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.5, 0.5]);
    let indices = gltf.integers("SCALAR", 5123, &[0, 2, 1, 1, 2, 3, 0, 4, 1, 4, 1, 2, 1, 2, 4]);
    gltf.json["meshes"] = json!([{ "primitives": [{
        "attributes": { "POSITION": position, "NORMAL": normal, "TEXCOORD_0": uv },
        "indices": indices,
    }] }]);
    gltf.json["nodes"] = json!([{ "mesh": 0 }]);
    let mesh = cooked_mesh(gltf.files("props/seam"), "props/seam");
    let drawn = triangles(&mesh, 0);
    assert_eq!(drawn.len(), 5, "the mesh kind draws the seam's triangles");
    // Each pair of corners is the equal pair in one drawn triangle.
    let pairs: Vec<[bool; 3]> = drawn
        .iter()
        .map(|triangle| triangle.map(|vertex| widened(vertex.position)))
        .map(|[a, b, c]| [a == b, a == c, b == c])
        .filter(|equal| equal.contains(&true))
        .collect();
    for equal in [[true, false, false], [false, true, false], [false, false, true]] {
        assert!(pairs.contains(&equal), "{pairs:?}");
    }
    let export = collision_export(&mesh);
    export.encode(&mut Vec::new()).expect("the export is written");
    let distinct: Vec<[Vec3; 3]> = drawn
        .iter()
        .map(|triangle| triangle.map(|vertex| widened(vertex.position)))
        .filter(|[a, b, c]| a != b && b != c && a != c)
        .collect();
    assert_eq!(distinct.len(), 2);
    let exported: Vec<[Vec3; 3]> = export
        .triangles
        .iter()
        .map(|triangle| triangle.map(|index| export.vertices[index as usize]))
        .collect();
    assert_eq!(exported, distinct);
    assert_eq!(export.vertices.len(), mesh.vertices.len(), "every vertex is still written");
}
