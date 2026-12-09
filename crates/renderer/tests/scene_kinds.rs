//! Each kind's refusals (`README.md`, "Cooked kinds"; "The scene's proof"): a valid value of
//! each kind, mutated once for each refusal listed, each refused with `InvalidData` naming
//! the field. Each bound is read from its constant, so a `validate` that compares against
//! anything else accepts `next_up` of it or refuses the constant itself (review finding
//! R2-3). A mutation is made so that one check alone refuses it where the kind allows; where
//! it cannot (a mesh with no level has no cluster to name a material), the field the
//! refusal names tells the checks apart.

use lactose_asset_api::{AssetId, AssetRef};
use lactose_core::ErrorKind;
use lactose_math::render::RenderPosition;
use lactose_present_api::RenderTransform;
use lactose_renderer::{
    Material, MaterialTexture, Mesh, MeshCluster, MeshLevel, MeshPart, Pipeline, SkinVertex,
    StaticBlock, StaticInstance, Texture, TextureFormat, Vertex, shader,
};
use lactose_rhi_api::{AddressMode, Filter, SamplerDesc};

/// `value` passes `validate`.
#[track_caller]
fn accepted<T: core::fmt::Debug>(value: &T, validate: impl Fn(&T) -> lactose_core::Result<()>) {
    if let Err(error) = validate(value) {
        panic!("refused ({}): {value:?}", error.message());
    }
}

/// `value` is refused with `InvalidData`, the message naming `field` as `validate` names a
/// field: "the {kind}'s {field}: ...".
#[track_caller]
fn refused<T: core::fmt::Debug>(
    value: &T,
    field: &str,
    validate: impl Fn(&T) -> lactose_core::Result<()>,
) {
    match validate(value) {
        Ok(()) => panic!("accepted, where `{field}` should refuse it: {value:?}"),
        Err(error) => {
            assert_eq!(error.kind(), ErrorKind::InvalidData, "{}", error.message());
            let named = format!("'s {field}:");
            assert!(error.message().contains(&named), "`{field}` not named: {}", error.message());
        }
    }
}

fn mesh_refused(mesh: &Mesh, field: &str) {
    refused(mesh, field, Mesh::validate);
}

fn pipeline(axes: u32) -> Pipeline {
    Pipeline::new(axes).expect("four axes")
}

fn material_ref(bits: u64) -> AssetRef<Material> {
    AssetRef::new(AssetId::from_bits(bits))
}

/// Cluster `cluster`'s four vertices: the corners of a square of side two about the origin.
fn square(cluster: usize) -> [Vertex; 4] {
    let z = 0.1 * cluster as f32;
    [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[x, y]| Vertex {
        position: [x, y, z],
        normal: [0.0, 0.0, 1.0],
        uv: [0.5, 0.5],
    })
}

/// A mesh every check passes: two levels, the finer with two parts of pipelines 0 and 1
/// and the coarser with one, four clusters of four vertices and two triangles, and two
/// materials. With `bones`, every part is skinned and every vertex has a skin vertex.
fn mesh(bones: u32) -> Mesh {
    let skinned = if bones == 0 { 0 } else { Pipeline::SKINNED };
    let clusters = [0, 1, 0, 1].map(|material| MeshCluster { vertices: 4, triangles: 2, material });
    let skin = SkinVertex { joints: [0, 1, 0, 0], weights: [200, 55, 0, 0] };
    Mesh {
        radius: 2.0,
        bones,
        levels: vec![MeshLevel { switch: 0.5, parts: 2 }, MeshLevel { switch: 0.25, parts: 1 }],
        parts: vec![
            MeshPart { pipeline: pipeline(skinned), clusters: 2 },
            MeshPart { pipeline: pipeline(skinned | Pipeline::ALPHA_TESTED), clusters: 1 },
            MeshPart { pipeline: pipeline(skinned), clusters: 1 },
        ],
        clusters: clusters.to_vec(),
        materials: vec![material_ref(20), material_ref(10)],
        vertices: (0..4).flat_map(square).collect(),
        indices: [0, 1, 2, 0, 2, 3].repeat(4),
        skin: if bones == 0 { Vec::new() } else { vec![skin; 16] },
    }
}

/// A mesh of `levels` levels, each one part of one cluster of one triangle.
fn mesh_of_levels(levels: u32) -> Mesh {
    let count = levels as usize;
    Mesh {
        radius: 2.0,
        bones: 0,
        levels: (0..levels)
            .map(|level| MeshLevel { switch: (levels - level) as f32, parts: 1 })
            .collect(),
        parts: vec![MeshPart { pipeline: pipeline(0), clusters: 1 }; count],
        clusters: vec![MeshCluster { vertices: 3, triangles: 1, material: 0 }; count],
        materials: vec![material_ref(1)],
        vertices: (0..count).flat_map(|cluster| square(cluster)[..3].to_vec()).collect(),
        indices: [0, 1, 2].repeat(count),
        skin: Vec::new(),
    }
}

/// `mesh` with its first cluster grown to `vertices` vertices and `triangles` triangles,
/// the extra vertices copies of its first and the extra triangles `0 1 2`.
fn grown(vertices: u32, triangles: u32) -> Mesh {
    let mut mesh = mesh(0);
    let first = mesh.vertices[0];
    let extra = vertices as usize - 4;
    mesh.vertices.splice(4..4, core::iter::repeat_n(first, extra));
    mesh.indices.splice(6..6, [0, 1, 2].repeat(triangles as usize - 2));
    mesh.clusters[0].vertices = vertices;
    mesh.clusters[0].triangles = triangles;
    mesh
}

/// `next_up` of a bound: the least float above it.
fn above(bound: f32) -> f32 {
    bound.next_up()
}

#[test]
fn a_meshs_radius_and_bones_are_held_to_their_bounds() {
    accepted(&mesh(0), Mesh::validate);
    accepted(&mesh(2), Mesh::validate);

    for radius in [f32::NAN, f32::INFINITY, 0.0, -0.0, -1.0, above(Mesh::RADIUS_MAX)] {
        mesh_refused(&Mesh { radius, ..mesh(0) }, "radius");
    }
    accepted(&Mesh { radius: Mesh::RADIUS_MAX, ..mesh(0) }, Mesh::validate);

    // A vertex on the sphere is inside it; one just past it is not.
    let mut on = mesh(0);
    on.vertices[0].position = [2.0, 0.0, 0.0];
    accepted(&on, Mesh::validate);
    let mut outside = mesh(0);
    outside.vertices[0].position = [1.5, 1.5, 0.0];
    mesh_refused(&outside, "vertices");
    outside.vertices[0].position = [above(2.0), 0.0, 0.0];
    mesh_refused(&outside, "vertices");

    accepted(&mesh(Mesh::BONES_MAX), Mesh::validate);
    mesh_refused(&mesh(Mesh::BONES_MAX + 1), "bones");
}

#[test]
fn a_meshs_levels_and_switches_are_refused_as_listed() {
    mesh_refused(
        &Mesh {
            levels: Vec::new(),
            parts: Vec::new(),
            clusters: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
            ..mesh(0)
        },
        "levels",
    );
    accepted(&mesh_of_levels(1), Mesh::validate);
    accepted(&mesh_of_levels(Mesh::LEVELS_MAX), Mesh::validate);
    mesh_refused(&mesh_of_levels(Mesh::LEVELS_MAX + 1), "levels");

    // A level with no part, the parts still summing to those given.
    let mut empty = mesh(0);
    empty.levels[0].parts = 0;
    empty.levels[1].parts = 3;
    mesh_refused(&empty, "levels");
    // Levels whose parts sum to more, and to fewer, than the parts given.
    let mut more = mesh(0);
    more.levels[1].parts = 2;
    mesh_refused(&more, "levels");
    let mut fewer = mesh(0);
    fewer.levels[0].parts = 1;
    mesh_refused(&fewer, "levels");

    for switch in [f32::NAN, f32::INFINITY, above(MeshLevel::SWITCH_MAX)] {
        let mut mesh = mesh(0);
        mesh.levels[0].switch = switch;
        mesh_refused(&mesh, "switch");
    }
    let mut negative = mesh(0);
    negative.levels[1].switch = -f32::MIN_POSITIVE;
    mesh_refused(&negative, "switch");
    let mut zero = mesh(0);
    zero.levels[1].switch = 0.0;
    accepted(&zero, Mesh::validate);
    let mut bound = mesh(0);
    bound.levels[0].switch = MeshLevel::SWITCH_MAX;
    accepted(&bound, Mesh::validate);

    // Not less than the level before's: equal, and greater.
    for switch in [0.5, 0.75] {
        let mut mesh = mesh(0);
        mesh.levels[1].switch = switch;
        mesh_refused(&mesh, "switch");
    }
}

#[test]
fn a_meshs_parts_are_refused_as_listed() {
    // A part with no cluster, the clusters still summing to those given.
    let mut empty = mesh(0);
    empty.parts[0].clusters = 0;
    empty.parts[1].clusters = 3;
    mesh_refused(&empty, "parts");
    // Parts whose clusters do not sum to the clusters given.
    let mut more = mesh(0);
    more.parts[2].clusters = 2;
    mesh_refused(&more, "parts");

    // A level's parts in descending, and in equal, pipeline order.
    let mut descending = mesh(0);
    descending.parts.swap(0, 1);
    mesh_refused(&descending, "pipeline");
    let mut equal = mesh(0);
    equal.parts[1].pipeline = pipeline(0);
    mesh_refused(&equal, "pipeline");

    // `SKINNED` on a part of a mesh without bones, and off a part of one with them.
    let mut skinned = mesh(0);
    skinned.parts[2].pipeline = pipeline(Pipeline::SKINNED);
    mesh_refused(&skinned, "pipeline");
    let mut unskinned = mesh(2);
    unskinned.parts[2].pipeline = pipeline(0);
    mesh_refused(&unskinned, "pipeline");
}

#[test]
fn a_meshs_clusters_are_refused_as_listed() {
    // Two vertices, the sum kept and the cluster's indices within them.
    let mut two = mesh(0);
    two.clusters[0].vertices = 2;
    two.clusters[1].vertices = 6;
    two.indices[..6].copy_from_slice(&[0, 1, 0, 1, 0, 1]);
    mesh_refused(&two, "clusters");
    accepted(&grown(shader::CLUSTER_VERTICES, 2), Mesh::validate);
    mesh_refused(&grown(shader::CLUSTER_VERTICES + 1, 2), "clusters");

    // No triangle, the sum kept.
    let mut none = mesh(0);
    none.clusters[0].triangles = 0;
    none.clusters[1].triangles = 4;
    mesh_refused(&none, "clusters");
    accepted(&grown(4, shader::CLUSTER_TRIANGLES), Mesh::validate);
    mesh_refused(&grown(4, shader::CLUSTER_TRIANGLES + 1), "clusters");

    let mut unlisted = mesh(0);
    unlisted.clusters[0].material = 2;
    mesh_refused(&unlisted, "clusters");

    // Vertices that do not sum to those given, and triangles that do not sum to a third
    // of the indices: a triangle more, and an index more.
    let mut vertices = mesh(0);
    vertices.vertices.push(vertices.vertices[0]);
    mesh_refused(&vertices, "clusters");
    let mut triangle = mesh(0);
    triangle.indices.extend([0, 1, 2]);
    mesh_refused(&triangle, "clusters");
    let mut index = mesh(0);
    index.indices.push(0);
    mesh_refused(&index, "clusters");
}

#[test]
fn a_meshs_materials_vertices_and_indices_are_refused_as_listed() {
    mesh_refused(&Mesh { materials: Vec::new(), ..mesh(0) }, "materials");
    let mut none = mesh(0);
    none.materials[0] = AssetRef::NONE;
    mesh_refused(&none, "materials");
    let mut equal = mesh(0);
    equal.materials[1] = equal.materials[0];
    mesh_refused(&equal, "materials");
    let mut unnamed = mesh(0);
    unnamed.materials.push(material_ref(30));
    mesh_refused(&unnamed, "materials");

    // A component that is not finite, in each of the three.
    for (component, value) in [(0, f32::NAN), (4, f32::NAN), (7, f32::INFINITY)] {
        let mut mesh = mesh(0);
        let vertex = &mut mesh.vertices[5];
        match component {
            0..3 => vertex.position[component] = value,
            3..6 => vertex.normal[component - 3] = value,
            _ => vertex.uv[component - 6] = value,
        }
        mesh_refused(&mesh, "vertices");
    }

    // A local index at its cluster's vertex count, in the second cluster.
    let mut index = mesh(0);
    index.indices[7] = 4;
    mesh_refused(&index, "indices");
}

#[test]
fn a_meshs_skin_is_refused_as_listed() {
    let skin = mesh(2).skin;
    mesh_refused(&Mesh { skin, ..mesh(0) }, "skin");
    let mut short = mesh(2);
    short.skin.pop();
    mesh_refused(&short, "skin");

    let refuse_skin = |vertex: SkinVertex| {
        let mut mesh = mesh(2);
        mesh.skin[3] = vertex;
        mesh_refused(&mesh, "skin");
    };
    // Weights that sum to 254, and to 256.
    refuse_skin(SkinVertex { joints: [0, 1, 0, 0], weights: [200, 54, 0, 0] });
    refuse_skin(SkinVertex { joints: [0, 1, 0, 0], weights: [200, 56, 0, 0] });
    // A joint at the bone count.
    refuse_skin(SkinVertex { joints: [0, 2, 0, 0], weights: [200, 55, 0, 0] });
    // An influence of weight zero that names bone one.
    refuse_skin(SkinVertex { joints: [0, 1, 1, 0], weights: [200, 55, 0, 0] });
    // A joint below the count, and every weight on one bone.
    let mut one = mesh(2);
    one.skin[3] = SkinVertex { joints: [1, 0, 0, 0], weights: [255, 0, 0, 0] };
    accepted(&one, Mesh::validate);
}

fn material() -> Material {
    let sampler = SamplerDesc {
        magnify: Filter::Linear,
        minify: Filter::Linear,
        mip: Filter::Nearest,
        address_u: AddressMode::Repeat,
        address_v: AddressMode::ClampToEdge,
    };
    let texture = MaterialTexture { texture: AssetRef::new(AssetId::from_bits(7)), sampler };
    Material {
        surface: 0,
        base_colour: [1.0, 0.5, 0.0, 1.0],
        emissive: [0.0, 2.0, 0.5],
        alpha_cutoff: 0.5,
        metallic: 0.0,
        roughness: 1.0,
        normal_scale: -3.0,
        occlusion: 0.25,
        textures: [Some(texture), None, Some(texture), None],
    }
}

#[test]
fn a_materials_factors_and_textures_are_refused_as_listed() {
    accepted(&material(), Material::validate);
    // A surface other than zero is `admit`'s to refuse.
    accepted(&Material { surface: 3, ..material() }, Material::validate);
    let refuse = |material: Material, field: &str| refused(&material, field, Material::validate);

    // Not finite: the normal scale and the emissive colour have no other bound.
    refuse(Material { normal_scale: f32::NAN, ..material() }, "normal_scale");
    refuse(Material { normal_scale: f32::INFINITY, ..material() }, "normal_scale");
    refuse(Material { emissive: [0.0, f32::INFINITY, 0.0], ..material() }, "emissive");
    refuse(Material { base_colour: [0.0, 0.0, f32::NAN, 1.0], ..material() }, "base_colour");
    refuse(Material { occlusion: f32::NAN, ..material() }, "occlusion");

    // Outside zero to one, each factor that has the bound, on each side.
    let low = -f32::MIN_POSITIVE;
    let high = above(1.0);
    for bad in [low, high] {
        for component in 0..4 {
            let mut base_colour = [0.5; 4];
            base_colour[component] = bad;
            refuse(Material { base_colour, ..material() }, "base_colour");
        }
        refuse(Material { alpha_cutoff: bad, ..material() }, "alpha_cutoff");
        refuse(Material { metallic: bad, ..material() }, "metallic");
        refuse(Material { roughness: bad, ..material() }, "roughness");
        refuse(Material { occlusion: bad, ..material() }, "occlusion");
    }
    for edge in [0.0, 1.0] {
        let edges = Material {
            base_colour: [edge; 4],
            alpha_cutoff: edge,
            metallic: edge,
            roughness: edge,
            occlusion: edge,
            ..material()
        };
        accepted(&edges, Material::validate);
    }

    refuse(Material { emissive: [0.0, 0.0, low], ..material() }, "emissive");
    accepted(&Material { emissive: [0.0, 1.0e6, 0.0], ..material() }, Material::validate);

    let mut none = material();
    let texture = none.textures[0].expect("a texture");
    none.textures[1] = Some(MaterialTexture { texture: AssetRef::NONE, ..texture });
    refuse(none, "textures");
}

/// The bytes of a texture's texels over `mips` mips, stated here apart from
/// `Texture::bytes`.
fn texel_bytes(width: u32, height: u32, mips: u32) -> usize {
    (0..mips).map(|mip| 4 * (width >> mip).max(1) as usize * (height >> mip).max(1) as usize).sum()
}

fn texture(width: u32, height: u32, mips: u32) -> Texture {
    let texels = vec![0x5a; texel_bytes(width, height, mips)];
    Texture { format: TextureFormat::Rgba8Srgb, width, height, mips, texels }
}

#[test]
fn a_textures_bytes_are_its_mips() {
    assert_eq!(texture(4, 2, 3).bytes(), 4 * (8 + 2 + 1));
    assert_eq!(texture(1, 1, 1).bytes(), 4);
    assert_eq!(texture(3, 5, 3).bytes(), 4 * (15 + 2 + 1));
    let full = Texture { texels: Vec::new(), ..texture(1, 1, 1) };
    let side = Texture::SIDE_MAX;
    let chain = (0..Texture::MIPS_MAX).map(|mip| 4 * u64::from(side >> mip).pow(2)).sum::<u64>();
    assert_eq!(
        Texture { width: side, height: side, mips: Texture::MIPS_MAX, ..full }.bytes(),
        chain
    );
    // A count `validate` refuses has bytes too, each mip past the chain one texel.
    assert_eq!(Texture { mips: 40, ..texture(1, 1, 1) }.bytes(), 4 * 40);
}

#[test]
fn a_textures_sides_mips_and_texels_are_refused_as_listed() {
    let refuse = |texture: Texture, field: &str| refused(&texture, field, Texture::validate);
    accepted(&texture(4, 2, 3), Texture::validate);
    accepted(&texture(4, 2, 1), Texture::validate);
    accepted(&texture(Texture::SIDE_MAX, 1, Texture::MIPS_MAX), Texture::validate);
    accepted(&texture(1, Texture::SIDE_MAX, Texture::MIPS_MAX), Texture::validate);

    refuse(texture(0, 4, 3), "width");
    refuse(texture(4, 0, 3), "height");
    refuse(texture(Texture::SIDE_MAX + 1, 1, Texture::MIPS_MAX), "width");
    refuse(texture(1, Texture::SIDE_MAX + 1, Texture::MIPS_MAX), "height");

    refuse(texture(4, 2, 0), "mips");
    // The full chain of a side of four is three mips, `floor(log2(4)) + 1`, whatever the
    // other side.
    refuse(texture(4, 2, 4), "mips");
    refuse(texture(4, 4, 4), "mips");
    accepted(&texture(7, 1, 3), Texture::validate);
    refuse(texture(7, 1, 4), "mips");

    let mut long = texture(4, 2, 3);
    long.texels.push(0);
    refuse(long, "texels");
    let mut short = texture(4, 2, 3);
    short.texels.truncate(40);
    refuse(short, "texels");
}

fn mesh_ref(bits: u64) -> AssetRef<Mesh> {
    AssetRef::new(AssetId::from_bits(bits))
}

fn instance(mesh: u32) -> StaticInstance {
    let position = RenderPosition { cell: [3, -1, 9], offset: [1.0, -2.0, 31.5] };
    let half = core::f32::consts::FRAC_1_SQRT_2;
    StaticInstance {
        transform: RenderTransform { position, rotation: [0.0, half, 0.0, half] },
        mesh,
        scale: 2.0,
    }
}

fn block() -> StaticBlock {
    StaticBlock {
        meshes: vec![mesh_ref(10), mesh_ref(20)],
        instances: vec![instance(1), instance(0)],
    }
}

#[test]
fn a_blocks_meshes_and_instances_are_refused_as_listed() {
    let refuse = |block: StaticBlock, field: &str| refused(&block, field, StaticBlock::validate);
    accepted(&block(), StaticBlock::validate);
    accepted(&StaticBlock { meshes: Vec::new(), instances: Vec::new() }, StaticBlock::validate);

    refuse(StaticBlock { meshes: vec![mesh_ref(20), mesh_ref(10)], ..block() }, "meshes");
    refuse(StaticBlock { meshes: vec![mesh_ref(10), mesh_ref(10)], ..block() }, "meshes");
    refuse(StaticBlock { meshes: vec![AssetRef::NONE, mesh_ref(10)], ..block() }, "meshes");
    refuse(StaticBlock { instances: vec![instance(0), instance(0)], ..block() }, "meshes");
    refuse(
        StaticBlock { instances: vec![instance(1), instance(0), instance(2)], ..block() },
        "instances",
    );

    let with = |change: &dyn Fn(&mut StaticInstance)| {
        let mut block = block();
        change(&mut block.instances[1]);
        block
    };
    for scale in [f32::NAN, f32::INFINITY, 0.0, -1.0, above(StaticInstance::SCALE_MAX)] {
        refuse(with(&|instance| instance.scale = scale), "scale");
    }
    let bound = StaticInstance::SCALE_MAX;
    accepted(&with(&|instance| instance.scale = bound), StaticBlock::validate);
    accepted(&with(&|instance| instance.scale = f32::MIN_POSITIVE), StaticBlock::validate);

    let half = RenderPosition::CELL_SIZE / 2.0;
    for (axis, offset) in [(0, f32::NAN), (1, f32::INFINITY), (2, above(half)), (0, -above(half))] {
        refuse(with(&|instance| instance.transform.position.offset[axis] = offset), "offset");
    }
    accepted(
        &with(&|instance| instance.transform.position.offset = [half, -half, half]),
        StaticBlock::validate,
    );

    // A squared length more than a thousandth from one, on each side, and not finite; and
    // one within it.
    for rotation in [
        [0.0, 0.0, 0.0, 1.001],
        [0.0, 0.0, 0.0, 0.999],
        [0.0, 0.0, f32::NAN, 1.0],
        [f32::INFINITY, 0.0, 0.0, 0.0],
        [0.0; 4],
    ] {
        refuse(with(&|instance| instance.transform.rotation = rotation), "rotation");
    }
    for rotation in [[0.0, 0.0, 0.0, 1.0004], [0.0, 0.0, 0.0, -0.9996], [0.5; 4]] {
        accepted(&with(&|instance| instance.transform.rotation = rotation), StaticBlock::validate);
    }
}
