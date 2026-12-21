//! The mesh kind and the rule from one source to several kinds (`README.md`, "Several kinds
//! from one source" and "The mesh kind"): the committed knight cooks to its skeleton, its
//! mesh and its material, each with the bytes it has alone; a built source's levels,
//! parts, clusters, places and materials; and each refusal on a mutated source.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::common;

use common::{
    Env, Gltf, image, knight, knight_bin, median_us, pin, published, renderer_loaders, sources,
    version_of,
};
use lactose_asset_api::{AssetId, AssetRef, Loader as _};
use lactose_cook::{Published, cook};
use lactose_core::{Error, ErrorKind};
use lactose_renderer::{
    Material, MaterialTexture, Mesh, MeshCluster, MeshLevel, MeshLoader, MeshPart, Pipeline,
    SkinVertex, Texture, Vertex, shader,
};
use lactose_rhi_api::{AddressMode, Filter, SamplerDesc};
use serde_json::{Value, json};

/// Cooks the tree `files` under a directory of `env`'s to `<name>.pack`.
fn cooked(env: &Env, name: &str, files: &[(String, Vec<u8>)]) -> (PathBuf, Vec<Published>) {
    let sources = env.dir.join(name);
    env.write_owned(&sources, files);
    let pack = env.dir.join(format!("{name}.pack"));
    let published = env.wait(cook(&env.io, &sources, &pack, None)).expect("the sources cook");
    (pack, published)
}

/// The material glTF gives a primitive that names none.
fn default_material() -> Material {
    Material {
        surface: 0,
        base_colour: [1.0; 4],
        emissive: [0.0; 3],
        alpha_cutoff: 0.5,
        metallic: 1.0,
        roughness: 1.0,
        normal_scale: 1.0,
        occlusion: 0.0,
        textures: [None; 4],
    }
}

/// The knight's mesh, worked out by hand from `knight.gltf` and the buffer
/// `tests/sources/characters/knight.bin` holds (`README.md`, "The mesh kind").
fn knight_mesh() -> Mesh {
    // At rest in the source's root space, as glTF ignores a skinned node's transform, then
    // turned half a turn about +Y: `(x, y, z)` to `(-x, y, -z)`.
    let vertex = |position: [f32; 3]| Vertex { position, normal: [0.0, 0.0, -1.0], uv: [0.0; 2] };
    Mesh {
        // The second vertex is 0.75 from `spine_twist`'s pivot, whose chain to the top is
        // 0.25 to `hips`, 1 to `Armature` and 0.5 from it to the origin: 2.5.
        radius: 2.5,
        bones: 6,
        levels: vec![MeshLevel { switch: 0.0, parts: 1 }],
        parts: vec![MeshPart { pipeline: Pipeline::new(Pipeline::SKINNED).unwrap(), clusters: 1 }],
        clusters: vec![MeshCluster { vertices: 3, triangles: 1, material: 0 }],
        materials: vec![AssetRef::new(AssetId::from_name("characters/knight.default.material"))],
        vertices: vec![
            vertex([0.0, 1.0, -0.5]),
            vertex([-0.75, 1.25, -0.5]),
            vertex([0.0, 1.5, -0.5]),
        ],
        indices: vec![0, 1, 2],
        skin: vec![
            SkinVertex { joints: [0, 0, 0, 0], weights: [255, 0, 0, 0] },
            SkinVertex { joints: [1, 0, 0, 0], weights: [255, 0, 0, 0] },
            // 0.75 and 0.25: 191.25 and 63.75, the byte left over to the larger remainder.
            SkinVertex { joints: [0, 1, 0, 0], weights: [191, 64, 0, 0] },
        ],
    }
}

/// The committed knight cooks to its skeleton, its mesh and its mesh's one material, the
/// default; the mesh and the material are the golden values, byte for byte.
#[test]
fn the_knight_cooks_to_its_skeleton_its_mesh_and_its_material() {
    let env = Env::new("knight-mesh");
    let pack = env.dir.join("knight.pack");
    let published = env.wait(cook(&env.io, &sources(), &pack, None)).unwrap();
    let names: Vec<&str> = published.iter().map(|asset| asset.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "characters/knight.default.material",
            "characters/knight.mesh",
            "characters/knight.render-skeleton",
            "characters/knight.skeleton"
        ]
    );
    let mesh = knight_mesh();
    let material = AssetId::from_name("characters/knight.default.material");
    let golden = version_of::<Mesh>(&mesh.encode(), &[material]);
    assert_eq!(common::published(&published, "characters/knight.mesh").version, golden);
    let golden = version_of::<Material>(&default_material().encode(), &[]);
    assert_eq!(published[0].version, golden);

    let id = AssetId::from_name("characters/knight.mesh");
    let pinned = pin(&env, &pack, renderer_loaders(), id);
    assert_eq!(pinned.handles().len(), 2, "the mesh and its material");
    assert_eq!(common::pinned::<Mesh>(&pinned, "characters/knight.mesh"), mesh);
    let loaded = common::pinned::<Material>(&pinned, "characters/knight.default.material");
    assert_eq!(loaded, default_material());
}

/// One source gives its skeleton and its mesh, each with the bytes and the ID it has
/// alone: the knight with no mesh node gives the same skeleton, and with no mark the same
/// mesh.
#[test]
fn a_skeleton_and_a_mesh_have_the_bytes_each_has_alone() {
    let env = Env::new("alone");
    let both = vec![("knight.gltf".to_owned(), knight()), ("knight.bin".to_owned(), knight_bin())];
    let (_, both) = cooked(&env, "both", &both);

    let mut source: Value = serde_json::from_slice(&knight()).unwrap();
    let node = source["nodes"].as_array_mut().unwrap().iter_mut();
    node.for_each(|node| _ = node.as_object_mut().unwrap().remove("mesh"));
    // No `knight.bin`: a source with no mesh is read as it was before the mesh kind.
    let skeleton = vec![("knight.gltf".to_owned(), serde_json::to_vec(&source).unwrap())];
    let (_, skeleton) = cooked(&env, "skeleton", &skeleton);
    assert_eq!(skeleton.len(), 1);
    assert_eq!(skeleton[0], *published(&both, "knight.skeleton"));

    let mut source: Value = serde_json::from_slice(&knight()).unwrap();
    let node = source["nodes"].as_array_mut().unwrap().iter_mut();
    node.for_each(|node| _ = node.as_object_mut().unwrap().remove("extras"));
    let mesh = vec![
        ("knight.gltf".to_owned(), serde_json::to_vec(&source).unwrap()),
        ("knight.bin".to_owned(), knight_bin()),
    ];
    let (_, mesh) = cooked(&env, "mesh", &mesh);
    let names: Vec<&str> = mesh.iter().map(|asset| asset.name.as_str()).collect();
    assert_eq!(names, ["knight.default.material", "knight.mesh", "knight.render-skeleton"]);
    assert_eq!(mesh[1], *published(&both, "knight.mesh"));
    assert_eq!(mesh[0], *published(&both, "knight.default.material"));
}

/// glTF lets a skin's inverse bind matrices outnumber its joints: the first, one a joint,
/// are the joints', and the rest are not read. The knight with a seventh matrix, one that
/// is no joint's inverse, cooks to the knight's assets, byte for byte.
#[test]
fn a_skin_with_more_inverse_bind_matrices_than_joints_reads_the_first() {
    let env = Env::new("more-inverses");
    let files = vec![("knight.gltf".to_owned(), knight()), ("knight.bin".to_owned(), knight_bin())];
    let (knight_pack, knight_assets) = cooked(&env, "knight", &files);

    let mut bin = knight_bin();
    let at = bin.len();
    // The six matrices again, then a seventh of sevens, in a view of their own.
    bin.extend_from_within(..384);
    bin.extend([7.0_f32; 16].iter().flat_map(|value| value.to_le_bytes()));
    let mut source: Value = serde_json::from_slice(&knight()).unwrap();
    set(&mut source, "/buffers/0/byteLength", json!(bin.len()));
    let views = source["bufferViews"].as_array_mut().unwrap();
    views.push(json!({ "buffer": 0, "byteOffset": at, "byteLength": 448 }));
    set(&mut source, "/accessors/0/bufferView", json!(4));
    set(&mut source, "/accessors/0/count", json!(7));
    let files = vec![
        ("knight.gltf".to_owned(), serde_json::to_vec(&source).unwrap()),
        ("knight.bin".to_owned(), bin),
    ];
    let (more_pack, more) = cooked(&env, "more", &files);
    assert_eq!(more, knight_assets);
    assert_eq!(env.read(&more_pack), env.read(&knight_pack));
}

/// A grid of `n` by `n` quads in the source's `xz` plane, from 0 to 1, facing +Y: its
/// positions, normals, texture coordinates and indices, two triangles a quad.
pub(crate) fn grid(n: u32) -> [Vec<f32>; 3] {
    let side = n + 1;
    let mut positions = Vec::new();
    let mut uvs = Vec::new();
    for j in 0..side {
        for i in 0..side {
            let [x, z] = [i, j].map(|c| c as f32 / n as f32);
            positions.extend([x, 0.0, z]);
            uvs.extend([x, z]);
        }
    }
    let normals = [0.0, 1.0, 0.0].repeat((side * side) as usize);
    [positions, normals, uvs]
}

pub(crate) fn grid_indices(n: u32) -> Vec<u32> {
    let side = n + 1;
    let at = |i: u32, j: u32| j * side + i;
    let quads = (0..n).flat_map(|j| (0..n).map(move |i| (i, j)));
    quads
        .flat_map(|(i, j)| {
            [at(i, j), at(i, j + 1), at(i + 1, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1)]
        })
        .collect()
}

/// A primitive of the grid `n` with `material`, its accessors added to `gltf`.
pub(crate) fn grid_primitive(gltf: &mut Gltf, n: u32, material: Option<usize>) -> Value {
    let [positions, normals, uvs] = grid(n);
    let position = gltf.floats("VEC3", &positions);
    let normal = gltf.floats("VEC3", &normals);
    let uv = gltf.floats("VEC2", &uvs);
    let indices = gltf.integers("SCALAR", 5123, &grid_indices(n));
    let mut primitive = json!({
        "attributes": { "POSITION": position, "NORMAL": normal, "TEXCOORD_0": uv },
        "indices": indices,
    });
    if let Some(material) = material {
        primitive["material"] = json!(material);
    }
    primitive
}

/// A source of three levels on three nodes under one root, two materials, a textured one
/// and an alpha-tested, two-sided one, and a primitive with none.
fn levels_source() -> Gltf {
    let mut gltf = Gltf::default();
    let finest =
        json!([grid_primitive(&mut gltf, 8, Some(0)), grid_primitive(&mut gltf, 1, Some(1))]);
    let middle = json!([grid_primitive(&mut gltf, 2, Some(0))]);
    let coarsest = json!([grid_primitive(&mut gltf, 1, None)]);
    let mark = |index: u32, switch: f64| json!({ "lactose": { "level": { "index": index, "switch": switch } } });
    gltf.json["meshes"] = json!([
        { "name": "coarsest", "primitives": coarsest, "extras": mark(2, 0.03125) },
        { "name": "finest", "primitives": finest, "extras": mark(0, 0.5) },
        { "name": "middle", "primitives": middle, "extras": mark(1, 0.125) },
    ]);
    gltf.json["nodes"] = json!([
        { "name": "lods", "translation": [0, 1, 0], "children": [1, 2, 3] },
        { "name": "lod0", "mesh": 1, "translation": [1, 0, 2], "scale": [2, 2, 2] },
        { "name": "lod1", "mesh": 2 },
        { "name": "lod2", "mesh": 0, "rotation": [0, 1, 0, 0] },
    ]);
    gltf.json["materials"] = json!([
        { "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 }, "roughnessFactor": 0.5 } },
        {
            "alphaMode": "MASK",
            "alphaCutoff": 0.25,
            "doubleSided": true,
            "normalTexture": { "index": 0, "scale": 2 },
            "pbrMetallicRoughness": {
                "baseColorFactor": [1, 0.5, 0.25, 1],
                "metallicFactor": 0.75,
                "metallicRoughnessTexture": { "index": 1 },
            },
            "occlusionTexture": { "index": 1, "strength": 0.5 },
            "emissiveTexture": { "index": 2 },
            "emissiveFactor": [1, 0.5, 0],
        },
    ]);
    gltf.json["textures"] = json!([
        { "source": 0 },
        { "source": 1, "sampler": 0 },
        { "source": 2, "sampler": 1 },
    ]);
    gltf.json["images"] = json!([
        { "uri": "../images/rgba8.png" },
        { "uri": "../images/palette.png", "mimeType": "image/png" },
        { "uri": "../images/grey%20level.png" },
    ]);
    gltf.json["samplers"] = json!([
        { "magFilter": 9728, "minFilter": 9984, "wrapS": 33071 },
        { "minFilter": 9986, "wrapT": 33071 },
    ]);
    gltf
}

/// `levels_source`'s files under `props/`, and its images under `images/`.
fn levels_files(gltf: &Gltf) -> Vec<(String, Vec<u8>)> {
    let mut files = gltf.files("props/lods");
    files.push(("images/rgba8.png".to_owned(), image("rgba8.png")));
    files.push(("images/palette.png".to_owned(), image("palette.png")));
    files.push(("images/grey level.png".to_owned(), image("grey.png")));
    files
}

/// Each triangle of `mesh`'s level `level` as its three vertices, in the mesh's order.
pub(crate) fn triangles(mesh: &Mesh, level: usize) -> Vec<[Vertex; 3]> {
    let first_part: u32 = mesh.levels[..level].iter().map(|level| level.parts).sum();
    let parts = &mesh.parts[first_part as usize..(first_part + mesh.levels[level].parts) as usize];
    let first_cluster: u32 =
        mesh.parts[..first_part as usize].iter().map(|part| part.clusters).sum();
    let clusters: u32 = parts.iter().map(|part| part.clusters).sum();
    let mut vertex = 0;
    let mut index = 0;
    for cluster in &mesh.clusters[..first_cluster as usize] {
        vertex += cluster.vertices as usize;
        index += 3 * cluster.triangles as usize;
    }
    let mut out = Vec::new();
    for cluster in &mesh.clusters[first_cluster as usize..(first_cluster + clusters) as usize] {
        let vertices = &mesh.vertices[vertex..vertex + cluster.vertices as usize];
        for triangle in mesh.indices[index..index + 3 * cluster.triangles as usize].chunks(3) {
            out.push([0, 1, 2].map(|corner| vertices[usize::from(triangle[corner])]));
        }
        vertex += cluster.vertices as usize;
        index += 3 * cluster.triangles as usize;
    }
    out
}

/// The grid `n`'s triangles placed by `place` in the source's root space, then turned into
/// the engine's frame.
fn placed(n: u32, place: impl Fn([f32; 3]) -> [f32; 3]) -> Vec<[Vertex; 3]> {
    let [positions, _, uvs] = grid(n);
    let vertex = |index: u32| {
        let index = index as usize;
        let [x, y, z] =
            place([positions[3 * index], positions[3 * index + 1], positions[3 * index + 2]]);
        Vertex {
            position: [-x + 0.0, y, -z + 0.0],
            normal: [0.0, 1.0, 0.0],
            uv: [uvs[2 * index], uvs[2 * index + 1]],
        }
    };
    grid_indices(n).chunks(3).map(|t| [vertex(t[0]), vertex(t[1]), vertex(t[2])]).collect()
}

/// Levels from the marks, finest first; a part for each pipeline of a level, ascending;
/// clusters within the bounds, holding the source's triangles in order with every vertex
/// placed by its node; materials in the order the clusters first name them.
#[test]
fn levels_parts_clusters_and_places_follow_the_source() {
    let env = Env::new("levels");
    let gltf = levels_source();
    let (pack, published) = cooked(&env, "levels", &levels_files(&gltf));
    let names: Vec<&str> = published.iter().map(|asset| asset.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "images/grey level.srgb.texture",
            "images/palette.linear.texture",
            "images/rgba8.linear.texture",
            "images/rgba8.srgb.texture",
            "props/lods.0.material",
            "props/lods.1.material",
            "props/lods.default.material",
            "props/lods.mesh",
        ]
    );
    let pinned = pin(&env, &pack, renderer_loaders(), AssetId::from_name("props/lods.mesh"));
    assert_eq!(pinned.handles().len(), names.len(), "the mesh resolves to every asset");
    let mesh: Mesh = common::pinned(&pinned, "props/lods.mesh");

    let switches: Vec<f32> = mesh.levels.iter().map(|level| level.switch).collect();
    assert_eq!(switches, [0.5, 0.125, 0.03125]);
    let parts: Vec<u32> = mesh.levels.iter().map(|level| level.parts).collect();
    assert_eq!(parts, [2, 1, 1]);
    let pipelines: Vec<u32> = mesh.parts.iter().map(|part| part.pipeline.index()).collect();
    assert_eq!(pipelines, [0, Pipeline::ALPHA_TESTED | Pipeline::TWO_SIDED, 0, 0]);
    // 128 triangles in two clusters of 64, then one each.
    let clusters: Vec<u32> = mesh.parts.iter().map(|part| part.clusters).collect();
    assert_eq!(clusters, [2, 1, 1, 1]);
    for cluster in &mesh.clusters {
        assert!(cluster.vertices <= shader::CLUSTER_VERTICES);
        assert!(cluster.triangles <= shader::CLUSTER_TRIANGLES);
    }
    let materials: Vec<u32> = mesh.clusters.iter().map(|cluster| cluster.material).collect();
    assert_eq!(materials, [0, 0, 1, 0, 2]);
    let expected =
        ["props/lods.0.material", "props/lods.1.material", "props/lods.default.material"];
    let expected: Vec<_> = expected.map(|name| AssetRef::new(AssetId::from_name(name))).to_vec();
    assert_eq!(mesh.materials, expected);

    // `lods` lifts every level by one; `lod0` doubles and moves it, `lod2` turns it half
    // about +Y.
    let finest = |[x, y, z]: [f32; 3]| [2.0 * x + 1.0, 2.0 * y + 1.0, 2.0 * z + 2.0];
    let mut level0 = placed(8, finest);
    level0.extend(placed(1, finest));
    assert_eq!(triangles(&mesh, 0), level0);
    assert_eq!(triangles(&mesh, 1), placed(2, |[x, y, z]| [x, y + 1.0, z]));
    assert_eq!(triangles(&mesh, 2), placed(1, |[x, y, z]| [-x + 0.0, y + 1.0, -z + 0.0]));
    // Within a cluster, no vertex twice: each is its own, met in the triangles' order.
    let first = &mesh.vertices[..mesh.clusters[0].vertices as usize];
    for (at, vertex) in first.iter().enumerate() {
        assert!(!first[..at].contains(vertex), "vertex {at} twice in a cluster");
    }

    // The farthest vertex is the finest level's corner (-3, 1, -4): five metres and a bit.
    let squared = |[x, y, z]: [f32; 3]| [x, y, z].map(f64::from).iter().map(|c| c * c).sum::<f64>();
    let farthest = mesh.vertices.iter().map(|vertex| squared(vertex.position)).fold(0.0, f64::max);
    assert_eq!(farthest, 26.0);
    assert!(f64::from(mesh.radius).powi(2) >= farthest);
    assert!(f64::from(mesh.radius.next_down()).powi(2) < farthest);
}

/// The second material, every factor and texture from the source, its occlusion read from
/// the metallic-roughness texture's red; its golden bytes; and the textures each use names.
#[test]
fn a_material_holds_its_factors_textures_and_samplers() {
    let env = Env::new("material");
    let (pack, published) = cooked(&env, "material", &levels_files(&levels_source()));
    let texture = |name: &str, sampler| MaterialTexture {
        texture: AssetRef::new(AssetId::from_name(name)),
        sampler,
    };
    let linear = SamplerDesc {
        magnify: Filter::Linear,
        minify: Filter::Linear,
        mip: Filter::Linear,
        address_u: AddressMode::Repeat,
        address_v: AddressMode::Repeat,
    };
    let nearest = SamplerDesc {
        magnify: Filter::Nearest,
        minify: Filter::Nearest,
        mip: Filter::Nearest,
        address_u: AddressMode::ClampToEdge,
        ..linear
    };
    let mip_linear =
        SamplerDesc { minify: Filter::Nearest, address_v: AddressMode::ClampToEdge, ..linear };
    let expected = Material {
        surface: 0,
        base_colour: [1.0, 0.5, 0.25, 1.0],
        emissive: [1.0, 0.5, 0.0],
        alpha_cutoff: 0.25,
        metallic: 0.75,
        roughness: 1.0,
        normal_scale: 2.0,
        occlusion: 0.5,
        textures: [
            None,
            Some(texture("images/rgba8.linear.texture", linear)),
            Some(texture("images/palette.linear.texture", nearest)),
            Some(texture("images/grey level.srgb.texture", mip_linear)),
        ],
    };
    let dependencies = [
        "images/rgba8.linear.texture",
        "images/palette.linear.texture",
        "images/grey level.srgb.texture",
    ]
    .map(AssetId::from_name);
    let golden = version_of::<Material>(&expected.encode(), &dependencies);
    assert_eq!(common::published(&published, "props/lods.1.material").version, golden);

    let id = AssetId::from_name("props/lods.1.material");
    let pinned = pin(&env, &pack, renderer_loaders(), id);
    assert_eq!(pinned.handles().len(), 4, "the material and its three textures");
    assert_eq!(common::pinned::<Material>(&pinned, "props/lods.1.material"), expected);
    let first: Material = common::pinned(
        &pin(&env, &pack, renderer_loaders(), AssetId::from_name("props/lods.0.material")),
        "props/lods.0.material",
    );
    assert_eq!(first.roughness, 0.5);
    assert_eq!(first.textures[0], Some(texture("images/rgba8.srgb.texture", linear)));
    let grey: Texture = common::pinned(&pinned, "images/grey level.srgb.texture");
    assert_eq!((grey.width, grey.height, grey.mips), (2, 1, 2));
}

/// Two sources whose materials use one image in one way cook one texture.
#[test]
fn a_texture_two_sources_use_is_cooked_once() {
    let env = Env::new("shared");
    let gltf = levels_source();
    let mut files = levels_files(&gltf);
    files.extend(gltf.files("props/copy"));
    let (_, published) = cooked(&env, "shared", &files);
    let textures = published.iter().filter(|asset| asset.name.ends_with(".texture")).count();
    assert_eq!(textures, 4);
    assert_eq!(published.len(), 4 + 2 * 4);
}

/// Cooking a mesh source twice, and its tree written in another order, gives the same
/// pack.
#[test]
fn a_mesh_source_cooks_to_the_same_bytes_twice() {
    let env = Env::new("mesh-twice");
    let files = levels_files(&levels_source());
    let (first, _) = cooked(&env, "first", &files);
    let mut reversed = files.clone();
    reversed.reverse();
    let (second, _) = cooked(&env, "second", &reversed);
    assert_eq!(env.read(&first), env.read(&second));
}

// ---- Refusals ----

/// The source `files`, mutated by `mutate` (its `.gltf` as JSON, then the files by path),
/// cooked under a directory of `env`'s: the refusal, after checking no pack was written.
fn refused(
    env: &Env,
    name: &str,
    files: Vec<(String, Vec<u8>)>,
    mutate: impl FnOnce(&mut Value, &mut BTreeMap<String, Vec<u8>>),
) -> Error {
    let mut files: BTreeMap<String, Vec<u8>> = files.into_iter().collect();
    let gltf = files.keys().find(|path| path.ends_with(".gltf")).unwrap().clone();
    let mut json: Value = serde_json::from_slice(&files[&gltf]).unwrap();
    mutate(&mut json, &mut files);
    if let Some(bytes) = files.get_mut(&gltf) {
        *bytes = serde_json::to_vec_pretty(&json).unwrap();
    }
    let sources = env.dir.join(name);
    let files: Vec<(String, Vec<u8>)> = files.into_iter().collect();
    env.write_owned(&sources, &files);
    let pack = env.dir.join(format!("{name}.pack"));
    let error = env.wait(cook(&env.io, &sources, &pack, None)).expect_err("the cook is refused");
    let read = env.wait(env.io.read_file(&pack)).expect_err("no pack is written");
    assert_eq!(read.kind(), ErrorKind::NotFound);
    error
}

/// One node, one mesh, one primitive of a quad with a textured material: it cooks.
pub(crate) fn quad() -> Vec<(String, Vec<u8>)> {
    let mut gltf = Gltf::default();
    let primitive = grid_primitive(&mut gltf, 1, Some(0));
    gltf.json["meshes"] = json!([{ "primitives": [primitive] }]);
    gltf.json["nodes"] = json!([{ "mesh": 0 }]);
    gltf.json["materials"] =
        json!([{ "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 } } }]);
    gltf.json["textures"] = json!([{ "source": 0 }]);
    gltf.json["images"] = json!([{ "uri": "rgba8.png" }]);
    let mut files = gltf.files("quad");
    files.push(("rgba8.png".to_owned(), image("rgba8.png")));
    files
}

fn set(json: &mut Value, pointer: &str, value: Value) {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    let parent = json.pointer_mut(parent).unwrap_or_else(|| panic!("{parent} is in the source"));
    match parent {
        Value::Array(list) => list[key.parse::<usize>().unwrap()] = value,
        object => _ = object.as_object_mut().unwrap().insert(key.to_owned(), value),
    }
}

fn remove(json: &mut Value, pointer: &str) {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    json.pointer_mut(parent).unwrap().as_object_mut().unwrap().remove(key).expect("removed");
}

type Mutation = Box<dyn FnOnce(&mut Value, &mut BTreeMap<String, Vec<u8>>)>;

/// A mutation of the source's JSON alone: `value` at each pointer.
fn json_edits(edits: &[(&'static str, Value)]) -> Mutation {
    let edits = edits.to_vec();
    Box::new(move |json, _| {
        for (pointer, value) in edits {
            set(json, pointer, value);
        }
    })
}

fn assert_refusal(error: &Error, kind: ErrorKind, prefix: &str, words: &str, case: &str) {
    assert_eq!(error.kind(), kind, "{case}: {error}");
    let message = error.message();
    assert!(message.starts_with(prefix), "{case}: {error}");
    assert!(message.contains(words), "{case}: `{words}` not in {error}");
}

#[test]
fn the_quad_cooks() {
    let env = Env::new("quad");
    let (_, published) = cooked(&env, "quad", &quad());
    let names: Vec<&str> = published.iter().map(|asset| asset.name.as_str()).collect();
    assert_eq!(names, ["quad.0.material", "quad.mesh", "rgba8.srgb.texture"]);
}

/// Each refusal of the mesh kind's reading, on a mutation of the quad: the error names
/// the source, then what in it is at fault, and nothing is written.
#[test]
fn each_refusal_of_a_mutated_mesh_source() {
    use ErrorKind::{InvalidData, NotFound, Unsupported};
    let primitive = "/meshes/0/primitives/0";
    let mark = |index: u32, switch: f64| json!({ "lactose": { "level": { "index": index, "switch": switch } } });
    let two_meshes = |extras: [Value; 2]| -> Mutation {
        Box::new(move |json: &mut Value, _: &mut BTreeMap<String, Vec<u8>>| {
            let mesh = json["meshes"][0].clone();
            let [a, b] = extras;
            json["meshes"] = json!([mesh.clone(), mesh]);
            set(json, "/meshes/0/extras", a);
            set(json, "/meshes/1/extras", b);
            json["nodes"] = json!([{ "mesh": 0 }, { "mesh": 1 }]);
        })
    };
    let cases: Vec<(&str, Mutation, ErrorKind, &str, &str)> = vec![
        (
            "lines",
            json_edits(&[("/meshes/0/primitives/0/mode", json!(1))]),
            Unsupported,
            "quad.gltf: ",
            "primitive 0: the mode 1",
        ),
        (
            "morph targets",
            json_edits(&[("/meshes/0/primitives/0/targets", json!([]))]),
            Unsupported,
            "quad.gltf: ",
            "morph targets",
        ),
        (
            "sparse",
            json_edits(&[("/accessors/0/sparse", json!({ "count": 1 }))]),
            Unsupported,
            "quad.gltf: ",
            "accessor 0: sparse",
        ),
        (
            "no normal",
            Box::new(move |json, _| remove(json, &format!("{primitive}/attributes/NORMAL"))),
            InvalidData,
            "quad.gltf: ",
            "no `NORMAL` attribute",
        ),
        (
            "short positions",
            json_edits(&[("/accessors/0/componentType", json!(5123))]),
            InvalidData,
            "quad.gltf: ",
            "accessor 0: the component type 5123",
        ),
        (
            "vec2 positions",
            json_edits(&[("/accessors/0/type", json!("VEC2"))]),
            InvalidData,
            "quad.gltf: ",
            "a VEC2, where the reader takes a VEC3",
        ),
        (
            "past the view",
            json_edits(&[("/accessors/0/count", json!(5))]),
            InvalidData,
            "quad.gltf: ",
            "accessor 0: 5 elements past the end",
        ),
        (
            "ragged indices",
            json_edits(&[("/accessors/3/count", json!(5))]),
            InvalidData,
            "quad.gltf: ",
            "5 indices, not a whole number of triangles",
        ),
        (
            "index past the vertices",
            json_edits(&[
                ("/accessors/0/count", json!(3)),
                ("/accessors/1/count", json!(3)),
                ("/accessors/2/count", json!(3)),
            ]),
            InvalidData,
            "quad.gltf: ",
            "past the 3 vertices",
        ),
        (
            "mirrored",
            json_edits(&[("/nodes/0/scale", json!([-1, 1, 1]))]),
            InvalidData,
            "quad.gltf: node 0: ",
            "mirrors",
        ),
        (
            "flattened",
            json_edits(&[("/nodes/0/scale", json!([1, 0, 1]))]),
            InvalidData,
            "quad.gltf: node 0: ",
            "flattens",
        ),
        (
            "extension required",
            json_edits(&[("/extensionsRequired", json!(["KHR_draco_mesh_compression"]))]),
            Unsupported,
            "quad.gltf: ",
            "required",
        ),
        (
            "blend",
            json_edits(&[("/materials/0/alphaMode", json!("BLEND"))]),
            Unsupported,
            "quad.gltf: ",
            "material 0: `alphaMode` `BLEND`",
        ),
        (
            "second uv",
            json_edits(&[(
                "/materials/0/pbrMetallicRoughness/baseColorTexture/texCoord",
                json!(1),
            )]),
            Unsupported,
            "quad.gltf: ",
            "TEXCOORD_1",
        ),
        (
            "mirrored repeat",
            json_edits(&[
                ("/samplers", json!([{ "wrapS": 33648 }])),
                ("/textures/0/sampler", json!(0)),
            ]),
            Unsupported,
            "quad.gltf: ",
            "MIRRORED_REPEAT",
        ),
        (
            "no mips",
            json_edits(&[
                ("/samplers", json!([{ "minFilter": 9729 }])),
                ("/textures/0/sampler", json!(0)),
            ]),
            Unsupported,
            "quad.gltf: ",
            "reads no mip",
        ),
        (
            "occlusion alone",
            json_edits(&[("/materials/0/occlusionTexture", json!({ "index": 0 }))]),
            Unsupported,
            "quad.gltf: ",
            "an occlusion texture without a metallic-roughness texture",
        ),
        (
            "occlusion of another image",
            Box::new(|json, _| {
                let surface = json!({ "index": 0 });
                set(json, "/materials/0/pbrMetallicRoughness/metallicRoughnessTexture", surface);
                set(json, "/materials/0/occlusionTexture", json!({ "index": 1 }));
                json["textures"].as_array_mut().unwrap().push(json!({ "source": 1 }));
                json["images"].as_array_mut().unwrap().push(json!({ "uri": "other.png" }));
            }),
            Unsupported,
            "quad.gltf: ",
            "pack occlusion into its red channel",
        ),
        (
            "data uri",
            json_edits(&[("/buffers/0/uri", json!("data:application/octet-stream;base64,AAAA"))]),
            Unsupported,
            "quad.gltf: buffer 0: ",
            "`data:` URI",
        ),
        (
            "no buffer uri",
            Box::new(|json, _| remove(json, "/buffers/0/uri")),
            Unsupported,
            "quad.gltf: buffer 0: ",
            "no `uri`",
        ),
        (
            "buffer outside",
            json_edits(&[("/buffers/0/uri", json!("../quad.bin"))]),
            InvalidData,
            "quad.gltf: buffer 0: ",
            "leaves the sources directory",
        ),
        (
            "buffer missing",
            Box::new(|_, files| _ = files.remove("quad.bin")),
            NotFound,
            "quad.gltf: buffer 0: ",
            "`quad.bin` is not a file",
        ),
        (
            "buffer in another case",
            json_edits(&[("/buffers/0/uri", json!("Quad.bin"))]),
            NotFound,
            "quad.gltf: buffer 0: ",
            "exact case",
        ),
        (
            "buffer short",
            json_edits(&[("/buffers/0/byteLength", json!(100_000))]),
            InvalidData,
            "quad.gltf: buffer 0: ",
            "`byteLength` is 100000",
        ),
        (
            "jpeg uri",
            json_edits(&[("/images/0/uri", json!("photo.jpg"))]),
            Unsupported,
            "quad.gltf: ",
            "image 0: a JPEG",
        ),
        (
            "jpeg mime type",
            json_edits(&[("/images/0/mimeType", json!("image/jpeg"))]),
            Unsupported,
            "quad.gltf: ",
            "export it as a PNG",
        ),
        (
            "image in a view",
            Box::new(|json, _| {
                set(json, "/images/0", json!({ "bufferView": 0, "mimeType": "image/png" }))
            }),
            Unsupported,
            "quad.gltf: ",
            "an image in a buffer view",
        ),
        (
            "png ending in capitals",
            json_edits(&[("/images/0/uri", json!("rgba8.PNG"))]),
            InvalidData,
            "quad.gltf: ",
            "rename it `rgba8.png`",
        ),
        (
            "image in another case",
            json_edits(&[("/images/0/uri", json!("RGBA8.png"))]),
            NotFound,
            "RGBA8.png: ",
            "exact case",
        ),
        (
            "a mark on one mesh of two",
            two_meshes([mark(0, 0.5), json!({})]),
            InvalidData,
            "quad.gltf: node 1: ",
            "no level mark",
        ),
        (
            "a level missing",
            two_meshes([mark(0, 0.5), mark(2, 0.25)]),
            InvalidData,
            "quad.gltf: ",
            "no mesh node draws level 1",
        ),
        (
            "two switches for a level",
            two_meshes([mark(0, 0.5), mark(0, 0.25)]),
            InvalidData,
            "quad.gltf: node 1: ",
            "level 0's switch 0.25",
        ),
        (
            "switches rising",
            two_meshes([mark(0, 0.25), mark(1, 0.5)]),
            InvalidData,
            "quad.gltf: ",
            "switch",
        ),
        (
            "too many levels",
            two_meshes([mark(0, 0.5), mark(8, 0.25)]),
            InvalidData,
            "quad.gltf: node 1: ",
            "at most 8 levels",
        ),
        (
            "an unknown key in the mark",
            json_edits(&[(
                "/meshes/0/extras",
                json!({ "lactose": { "level": { "index": 0, "switch": 0, "lod": 1 } } }),
            )]),
            InvalidData,
            "quad.gltf: mesh 0: ",
            "unknown field `lod`",
        ),
        (
            "a level written as an array",
            json_edits(&[("/meshes/0/extras", json!({ "lactose": { "level": [0, 0] } }))]),
            InvalidData,
            "quad.gltf: mesh 0: ",
            "a JSON object",
        ),
        (
            "a mesh past the meshes",
            json_edits(&[("/nodes/0/mesh", json!(5))]),
            InvalidData,
            "quad.gltf: node 0: ",
            "mesh 5 is past the meshes",
        ),
        (
            "a material past the materials",
            json_edits(&[("/meshes/0/primitives/0/material", json!(7))]),
            InvalidData,
            "quad.gltf: mesh 0, primitive 0: ",
            "past the materials",
        ),
        (
            "a texture past the textures",
            json_edits(&[("/materials/0/pbrMetallicRoughness/baseColorTexture/index", json!(5))]),
            InvalidData,
            "quad.gltf: mesh 0, primitive 0: ",
            "material 0: texture 5: past the textures",
        ),
        (
            "an image past the images",
            json_edits(&[("/textures/0/source", json!(4))]),
            InvalidData,
            "quad.gltf: mesh 0, primitive 0: ",
            "past the images",
        ),
        (
            "a sampler past the samplers",
            json_edits(&[("/textures/0/sampler", json!(3))]),
            InvalidData,
            "quad.gltf: mesh 0, primitive 0: ",
            "sampler 3 is past the samplers",
        ),
        (
            "positions past the accessors",
            json_edits(&[("/meshes/0/primitives/0/attributes/POSITION", json!(99))]),
            InvalidData,
            "quad.gltf: mesh 0, primitive 0: ",
            "accessor 99: past the accessors",
        ),
        (
            "indices past the accessors",
            json_edits(&[("/meshes/0/primitives/0/indices", json!(99))]),
            InvalidData,
            "quad.gltf: mesh 0, primitive 0: ",
            "accessor 99: past the accessors",
        ),
        (
            "a view past the views",
            json_edits(&[("/accessors/0/bufferView", json!(99))]),
            InvalidData,
            "quad.gltf: mesh 0, primitive 0: ",
            "buffer view 99 is past the views",
        ),
        (
            "a buffer past the buffers",
            json_edits(&[("/bufferViews/0/buffer", json!(3))]),
            InvalidData,
            "quad.gltf: mesh 0, primitive 0: ",
            "buffer 3 is past the buffers",
        ),
        (
            "a normal of no direction",
            Box::new(|json, files| {
                let at = json["bufferViews"][1]["byteOffset"].as_u64().unwrap() as usize;
                files.get_mut("quad.bin").unwrap()[at..at + 12].fill(0);
            }),
            InvalidData,
            "quad.gltf: mesh 0, primitive 0: ",
            "vertex 0's normal has no direction",
        ),
        (
            "a matrix beside a translation",
            json_edits(&[
                ("/nodes/0/matrix", json!([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])),
                ("/nodes/0/translation", json!([5, 0, 0])),
            ]),
            InvalidData,
            "quad.gltf: node 0: ",
            "both a matrix and a translation, rotation or scale",
        ),
        (
            "an image named only by its ending",
            json_edits(&[("/images/0/uri", json!(".png"))]),
            InvalidData,
            "quad.gltf: ",
            "a name that is only an ending",
        ),
        (
            "a mesh of no primitive",
            json_edits(&[("/meshes/0/primitives", json!([]))]),
            InvalidData,
            "quad.gltf: mesh 0: ",
            "no primitive",
        ),
        (
            "a level of no primitive",
            Box::new(move |json, _| {
                let mut empty = json["meshes"][0].clone();
                empty["primitives"] = json!([]);
                empty["extras"] = mark(1, 0.25);
                set(json, "/meshes/0/extras", mark(0, 0.5));
                json["meshes"].as_array_mut().unwrap().push(empty);
                json["nodes"] = json!([{ "mesh": 0 }, { "mesh": 1 }]);
            }),
            InvalidData,
            "quad.gltf: mesh 1: ",
            "no primitive",
        ),
        (
            "no triangle",
            Box::new(|json, files| {
                // Every index of the quad's six made zero: two triangles that name one vertex.
                let at = json["bufferViews"][3]["byteOffset"].as_u64().unwrap() as usize;
                let bin = files.get_mut("quad.bin").unwrap();
                bin[at..at + 12].fill(0);
            }),
            InvalidData,
            "quad.gltf: ",
            "no triangle that names three vertices",
        ),
    ];
    let env = Env::new("mesh-refusals");
    for (case, mutation, kind, prefix, words) in cases {
        let name = case.replace(' ', "-");
        let error = refused(&env, &name, quad(), mutation);
        assert_refusal(&error, kind, prefix, words, case);
    }
}

/// The skin's refusals, on mutations of the knight: more than four influences, mixed
/// skins, a skin past the skins, a skin of too many joints or of a joint past the nodes, a
/// joint past the skin, weights below zero or of which none is above zero, and a bind other
/// than the rest.
#[test]
fn each_refusal_of_a_mutated_skin() {
    use ErrorKind::{InvalidData, Unsupported};
    let knight =
        || vec![("knight.gltf".to_owned(), knight()), ("knight.bin".to_owned(), knight_bin())];
    let cases: Vec<(&str, Mutation, ErrorKind, &str)> = vec![
        (
            "eight influences",
            json_edits(&[("/meshes/0/primitives/0/attributes/JOINTS_1", json!(3))]),
            Unsupported,
            "more than four influences",
        ),
        (
            "a second mesh node with no skin",
            Box::new(|json, _| {
                let nodes = json["nodes"].as_array_mut().unwrap();
                nodes.push(json!({ "name": "prop", "mesh": 0 }));
            }),
            InvalidData,
            "node 9 `prop`: a skin other than node 6 `body_mesh`'s",
        ),
        (
            "a joint past the skin",
            // The first vertex's first joint, at the joints' view's first byte.
            Box::new(|_, files| files.get_mut("knight.bin").unwrap()[456] = 6),
            InvalidData,
            "vertex 0's joint 6, past the skin's 6",
        ),
        (
            "no weight above zero",
            Box::new(|_, files| files.get_mut("knight.bin").unwrap()[468..484].fill(0)),
            InvalidData,
            "vertex 0's weights [0.0, 0.0, 0.0, 0.0]",
        ),
        (
            "a weight below zero",
            // The first vertex's second weight, at the weights' view's fifth byte.
            Box::new(|_, files| {
                files.get_mut("knight.bin").unwrap()[472..476]
                    .copy_from_slice(&(-0.5_f32).to_le_bytes());
            }),
            InvalidData,
            "vertex 0's weights [",
        ),
        (
            "a weight that rounds to zero on a joint past the skin",
            // The first vertex's second joint, weighted by less than a byte's 1/255.
            Box::new(|_, files| {
                let bin = files.get_mut("knight.bin").unwrap();
                bin[457] = 200;
                bin[472..476].copy_from_slice(&(1e-6_f32).to_le_bytes());
            }),
            InvalidData,
            "vertex 0's joint 200, past the skin's 6",
        ),
        (
            "a skin past the skins",
            json_edits(&[("/nodes/6/skin", json!(3))]),
            InvalidData,
            "node 6 `body_mesh`: skin 3 is past the skins",
        ),
        (
            "a skin of 257 joints",
            Box::new(|json, _| {
                let joints: Vec<u32> = (0..257).map(|at| [1, 2, 3, 4, 5, 7][at % 6]).collect();
                set(json, "/skins/0/joints", json!(joints));
            }),
            InvalidData,
            "skin 0: 257 joints, where a mesh's skin has one to 256",
        ),
        (
            "a joint past the nodes",
            json_edits(&[("/skins/0/joints/0", json!(99))]),
            InvalidData,
            "skin 0: joint 99 is past the nodes",
        ),
        (
            "a bind other than the rest",
            // Column 3, row 0 of the first inverse bind matrix, `hips`'s: its x translation,
            // moved by ten.
            Box::new(|_, files| {
                let bin = files.get_mut("knight.bin").unwrap();
                let x = f32::from_le_bytes(bin[48..52].try_into().unwrap());
                bin[48..52].copy_from_slice(&(x - 10.0).to_le_bytes());
            }),
            Unsupported,
            "skin 0: node 1 `hips`'s inverse bind matrix is not the inverse of its place at rest",
        ),
        (
            "fewer inverse bind matrices than joints",
            json_edits(&[("/accessors/0/count", json!(5))]),
            InvalidData,
            "skin 0: 5 inverse bind matrices for 6 joints",
        ),
        (
            "inverse bind matrices of another type",
            json_edits(&[("/skins/0/inverseBindMatrices", json!(1))]),
            InvalidData,
            "accessor 1: a VEC3, where the reader takes a MAT4",
        ),
    ];
    let env = Env::new("skin-refusals");
    for (case, mutation, kind, words) in cases {
        let name = case.replace(' ', "-");
        let error = refused(&env, &name, knight(), mutation);
        assert_refusal(&error, kind, "knight.gltf: ", words, case);
    }
}

/// A node whose `mesh` is written twice, or is neither `null` nor an index, is refused,
/// naming the node: the source cannot say whether it holds a mesh. The JSON is written as
/// text, since a `Value` keeps one of two equal keys.
#[test]
fn a_node_whose_mesh_cannot_be_read_is_refused() {
    let text = String::from_utf8(knight()).unwrap();
    let cases = [
        ("twice", r#""mesh": 0, "mesh": 0"#, "node 6: its `mesh` is written twice"),
        ("a string", r#""mesh": "0""#, r#"node 6: its `mesh` is `"0"`, not an index of a mesh"#),
        ("below zero", r#""mesh": -1"#, "node 6: its `mesh` is `-1`, not an index of a mesh"),
    ];
    let env = Env::new("unread-mesh");
    for (case, written, words) in cases {
        let source = text.replacen(r#""mesh": 0"#, written, 1);
        assert_ne!(source, text, "{case}: the knight writes `\"mesh\": 0`");
        let files = [("knight.gltf", source.as_bytes()), ("knight.bin", &knight_bin()[..])];
        let sources = env.dir.join(case.replace(' ', "-"));
        env.write_tree(&sources, &files);
        let pack = env.dir.join(format!("{}.pack", case.replace(' ', "-")));
        let error = env.wait(cook(&env.io, &sources, &pack, None)).expect_err("refused");
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{case}: {error}");
        assert_eq!(error.message(), format!("knight.gltf: {words}"), "{case}");
    }
}

/// The dependency set of the pack holds its own assets alone: what the store resolves
/// from the mesh is the mesh, its materials and their textures.
#[test]
fn a_mesh_depends_on_its_materials_and_a_material_on_its_textures() {
    let env = Env::new("dependencies");
    let (pack, _) = cooked(&env, "dependencies", &quad());
    let pinned = pin(&env, &pack, renderer_loaders(), AssetId::from_name("quad.mesh"));
    let mut ids: Vec<AssetId> = pinned.handles().iter().map(|handle| handle.id()).collect();
    ids.sort_unstable();
    let mut expected =
        ["quad.mesh", "quad.0.material", "rgba8.srgb.texture"].map(AssetId::from_name);
    expected.sort_unstable();
    assert_eq!(ids, expected);
}

/// Row 136: one call of `MeshLoader::load` on a mesh of the plan's scene, three authored
/// levels of 1,024, 128 and 16 triangles (`docs/plans/milestone-3.md`, decision 5.1),
/// against section 5.1's 0.5 ms slice. The median of 101 calls. It is the store's one
/// synchronous call: the call `ErasedLoader::load_checked` makes after the kind's and the
/// cooked format's checks. The store hashes the bytes before it, through `VersionCheck` in
/// pieces with a yield between them (D173), never in one call, so no hash is timed here.
/// Then the same of a larger mesh, stated, since no bound of the kind's makes one largest
/// (`large_mesh`).
#[test]
#[ignore = "a measurement: `--run-ignored only --release --no-capture`"]
fn the_mesh_kind_loads_against_the_slice() {
    let env = Env::new("mesh-load");
    let mut gltf = Gltf::default();
    let finest = json!([grid_primitive(&mut gltf, 16, None), grid_primitive(&mut gltf, 16, None)]);
    let middle = json!([grid_primitive(&mut gltf, 8, None)]);
    let coarsest = json!([grid_primitive(&mut gltf, 2, None), grid_primitive(&mut gltf, 2, None)]);
    let mark = |index: u32, switch: f64| json!({ "lactose": { "level": { "index": index, "switch": switch } } });
    gltf.json["meshes"] = json!([
        { "primitives": finest, "extras": mark(0, 0.25) },
        { "primitives": middle, "extras": mark(1, 0.0625) },
        { "primitives": coarsest, "extras": mark(2, 0.015625) },
    ]);
    gltf.json["nodes"] = json!([{ "mesh": 0 }, { "mesh": 1 }, { "mesh": 2 }]);
    let (pack, published) = cooked(&env, "field", &gltf.files("field"));
    let mesh: Mesh = common::pinned(
        &pin(&env, &pack, renderer_loaders(), AssetId::from_name("field.mesh")),
        "field.mesh",
    );
    let triangles: Vec<usize> = (0..3).map(|level| triangles(&mesh, level).len()).collect();
    assert_eq!(triangles, [1024, 128, 16]);

    let asset = common::published(&published, "field.mesh");
    let bytes = mesh.encode();
    let dependencies = [AssetId::from_name("field.default.material")];
    let cooked = lactose_asset_api::CookedAsset::new::<Mesh>(bytes.clone(), dependencies);
    assert_eq!(cooked.version(), asset.version, "the bytes the pack holds");
    let loader_us = median_us(|| {
        _ = MeshLoader.load(&bytes, &dependencies).unwrap();
    });
    println!(
        "measure: mesh_load_us {loader_us:.2} ({} bytes, {} vertices, {} clusters)",
        bytes.len(),
        mesh.vertices.len(),
        mesh.clusters.len(),
    );

    let mesh = large_mesh();
    let bytes = mesh.encode();
    let dependencies = [AssetId::from_name("large.material")];
    assert_eq!(MeshLoader.load(&bytes, &dependencies).unwrap(), mesh);
    let loader_us = median_us(|| {
        _ = MeshLoader.load(&bytes, &dependencies).unwrap();
    });
    println!(
        "measure: mesh_load_us.large {loader_us:.2} ({} bytes, {} vertices, {} clusters)",
        bytes.len(),
        mesh.vertices.len(),
        mesh.clusters.len(),
    );
}

/// A mesh larger than any of the plan's scene, stated since the kind bounds none: each
/// count of `Mesh::validate` holds to 32 bits, and what a scene holds is its pools'
/// capacities (`SceneDesc`), which are the caller's. 65,536 vertices, skinned by 256 bones,
/// in one level of one part of 512 full clusters, each of 128 vertices and 64 triangles.
fn large_mesh() -> Mesh {
    let clusters = 512;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut skin = Vec::new();
    for cluster in 0..clusters {
        for vertex in 0..shader::CLUSTER_VERTICES {
            let [x, z] = [vertex % 16, vertex / 16 + 8 * (cluster % 64)].map(|c| c as f32 / 512.0);
            vertices.push(Vertex {
                position: [x, cluster as f32 / 512.0, z],
                normal: [0.0, 1.0, 0.0],
                uv: [x, z],
            });
            let joint = ((cluster + vertex) % 256) as u8;
            skin.push(SkinVertex {
                joints: [joint, joint.wrapping_add(1), 0, 0],
                weights: [128, 127, 0, 0],
            });
        }
        // Sixty-four triangles over the cluster's 128 vertices, each vertex named.
        for triangle in 0..shader::CLUSTER_TRIANGLES as u8 {
            indices.extend([2 * triangle, 2 * triangle + 1, (2 * triangle + 2) % 128]);
        }
    }
    Mesh {
        radius: 2.0,
        bones: 256,
        levels: vec![MeshLevel { switch: 0.0, parts: 1 }],
        parts: vec![MeshPart { pipeline: Pipeline::new(Pipeline::SKINNED).unwrap(), clusters }],
        clusters: (0..clusters)
            .map(|_| MeshCluster {
                vertices: shader::CLUSTER_VERTICES,
                triangles: shader::CLUSTER_TRIANGLES,
                material: 0,
            })
            .collect(),
        materials: vec![AssetRef::new(AssetId::from_name("large.material"))],
        vertices,
        indices,
        skin,
    }
}
