//! The mesh kind (`README.md`, "The mesh kind"): every mesh node of a glTF source as one
//! `lactose-renderer` `Mesh`, its levels of detail authored, its triangles clustered, its
//! skin weights quantised, in the engine's frame.

use std::collections::BTreeMap;

use lactose_asset_api::{AssetId, AssetRef};
use lactose_core::{Error, ErrorKind, Result};
use lactose_renderer::{
    Mesh, MeshCluster, MeshLevel, MeshPart, Pipeline, SkinVertex, Vertex, shader,
};
use serde::Deserialize;

use crate::geometry::{Geometry, Primitive};
use crate::gltf::{Document, Hierarchy, invalid};
use crate::json::{self, MARK};
use crate::material::{self, ReadMaterial};
use crate::space::{Affine, turn_to_engine_frame};

/// The ending of a cooked mesh's name, in place of the source's `.gltf`.
pub(crate) const MESH: &str = ".mesh";

/// A mesh read from a source, and the materials it names, in the order of its
/// `materials`, each with its asset name.
pub(crate) struct ReadMesh {
    pub(crate) mesh: Mesh,
    pub(crate) materials: Vec<(String, ReadMaterial)>,
    /// The skin every mesh node names, or `None` for a mesh no skin moves.
    pub(crate) skin: Option<usize>,
}

/// The mesh of the source at `source` below the sources, whose name without `.gltf` is
/// `stem`: every node that names a mesh, `buffers` holding each buffer's bytes. Refused,
/// naming the node, the mesh, the primitive or the material where one is at fault: what
/// "The mesh kind" lists, and a mesh `Mesh::validate` refuses.
pub(crate) fn read(
    document: &Document,
    geometry: &Geometry,
    buffers: &[Vec<u8>],
    source: &str,
    stem: &str,
) -> Result<ReadMesh> {
    if !geometry.extensions_required.is_empty() {
        return Err(Error::new(
            ErrorKind::Unsupported,
            format!(
                "the extensions {:?} are required, and the reader reads none",
                geometry.extensions_required
            ),
        ));
    }
    let hierarchy = document.hierarchy()?;
    let mut places = Places::new(document, &hierarchy);
    let nodes: Vec<usize> = hierarchy
        .preorder
        .iter()
        .copied()
        .filter(|&node| geometry.nodes[node].mesh.is_some())
        .collect();

    // One skin moves every mesh node, or none does: `SKINNED` is the mesh's, on every part.
    let skins: Vec<Option<usize>> = nodes.iter().map(|&node| geometry.nodes[node].skin).collect();
    if let Some(at) = skins.iter().position(|skin| *skin != skins[0]) {
        return Err(document.refuse(
            nodes[at],
            format!(
                "a skin other than {}'s: every mesh node of a source has one skin, or none",
                document.label(nodes[0])
            ),
        ));
    }
    let skin = match skins[0] {
        None => None,
        Some(index) => Some(places.skin(geometry, buffers, nodes[0], index)?),
    };

    // The materials by glTF index, each read once, and the clusters by level, then by
    // pipeline, in the order the source gives them.
    let mut materials: BTreeMap<Option<usize>, ReadMaterial> = BTreeMap::new();
    let mut levels: Levels = BTreeMap::new();
    let mut marks: Vec<(usize, Option<(u32, f64)>)> = Vec::with_capacity(nodes.len());
    for &node in &nodes {
        let index = geometry.nodes[node].mesh.expect("a mesh node");
        let Some(mesh) = geometry.meshes.get(index) else {
            return Err(document.refuse(node, format!("mesh {index} is past the meshes")));
        };
        let label = match &mesh.name {
            Some(name) => format!("mesh {index} `{name}`"),
            None => format!("mesh {index}"),
        };
        let at = |error: Error| Error::new(error.kind(), format!("{label}: {}", error.message()));
        if mesh.primitives.is_empty() {
            return Err(at(invalid("no primitive, where a mesh draws one at least")));
        }
        let mark = level_mark(mesh).map_err(at)?;
        marks.push((node, mark));
        let level = mark.map_or(0, |(level, _)| level);
        let place = match &skin {
            // A skinned mesh's vertices are its bind pose, as written: glTF ignores the
            // node's transform.
            Some(_) => None,
            None => Some(places.world(node)?),
        };
        if let Some(place) = place
            && place.determinant() <= 0.0
        {
            return Err(document.refuse(
                node,
                "a transform that mirrors or flattens the mesh: apply it before export",
            ));
        }
        for (number, primitive) in mesh.primitives.iter().enumerate() {
            let at = |error: Error| {
                Error::new(
                    error.kind(),
                    format!("{label}, primitive {number}: {}", error.message()),
                )
            };
            let read = PrimitiveReader { geometry, buffers, place, skin: skin.as_ref() };
            let triangles = read.primitive(primitive).map_err(at)?;
            let material = match materials.get(&primitive.material) {
                Some(material) => material,
                None => {
                    let read = material::read(geometry, source, primitive.material).map_err(at)?;
                    materials.entry(primitive.material).or_insert(read)
                }
            };
            let mut axes = material.axes;
            if skin.is_some() {
                axes |= Pipeline::SKINNED;
            }
            let pipeline = Pipeline::new(axes).expect("the material's axes and `SKINNED`");
            let bucket = levels.entry(level).or_default().entry(pipeline.index()).or_default();
            for cluster in clusters(&triangles.indices) {
                bucket.push(Built {
                    material: primitive.material,
                    vertices: cluster.0.iter().map(|&v| triangles.vertices[v as usize]).collect(),
                    skin: match &triangles.skin {
                        Some(skin) => cluster.0.iter().map(|&v| skin[v as usize]).collect(),
                        None => Vec::new(),
                    },
                    indices: cluster.1,
                });
            }
        }
    }
    let switches = switches(document, &marks)?;
    let bones = skin.as_ref().map_or(0, |skin| skin.joints.len());
    let (mut mesh, keys) = assemble(levels, &switches, bones, stem);
    mesh.radius = match &skin {
        Some(skin) => reach(&mesh, skin),
        None => bound(mesh.vertices.iter().map(|vertex| vertex.position)),
    };
    mesh.validate()?;
    let materials = keys
        .into_iter()
        .map(|key| {
            let material = materials.remove(&key).expect("a material a cluster names");
            (material::name(stem, key), material)
        })
        .collect();
    Ok(ReadMesh { mesh, materials, skin: skins[0] })
}

/// The world transforms of a source's nodes, each composed once, as a mesh node and a
/// joint need them: the render skeleton's inverse binds are their inverses, so `Mesh::radius`
/// and every palette read the same numbers (`README.md`, "The render skeleton kind").
pub(crate) struct Places<'a> {
    document: &'a Document,
    parents: Vec<Option<usize>>,
    world: Vec<Option<Affine>>,
}

impl<'a> Places<'a> {
    /// The places of `document`'s nodes, whose forest is `hierarchy`, none yet composed.
    pub(crate) fn new(document: &'a Document, hierarchy: &Hierarchy) -> Self {
        let parents = (0..document.nodes.len()).map(|node| hierarchy.parent(node)).collect();
        Self { document, parents, world: vec![None; document.nodes.len()] }
    }

    /// `node`'s transform in the source's root space: its own and every ancestor's,
    /// composed root first.
    pub(crate) fn world(&mut self, node: usize) -> Result<Affine> {
        let mut chain = vec![node];
        while let Some(parent) = self.parents[*chain.last().expect("a node")] {
            if self.world[parent].is_some() {
                break;
            }
            chain.push(parent);
        }
        for &node in chain.iter().rev() {
            let parent = self.parents[node].map_or(Affine::IDENTITY, |parent| {
                self.world[parent].expect("a parent placed before its child")
            });
            self.world[node] = Some(parent.compose(self.document.affine(node)?));
        }
        Ok(self.world[node].expect("placed"))
    }

    /// The skin `index`, which `node` names: its joints' places and each joint's reach.
    /// Refused where a joint's inverse bind matrix is not the inverse of its place at rest
    /// (`binds_at_rest`): the mesh is drawn bound at the skeleton's rest.
    fn skin(
        &mut self,
        geometry: &Geometry,
        buffers: &[Vec<u8>],
        node: usize,
        index: usize,
    ) -> Result<Skin> {
        let Some(source) = geometry.skins.get(index) else {
            return Err(self.document.refuse(node, format!("skin {index} is past the skins")));
        };
        if source.joints.is_empty() || source.joints.len() > Mesh::BONES_MAX as usize {
            return Err(invalid(format!(
                "skin {index}: {} joints, where a mesh's skin has one to {}",
                source.joints.len(),
                Mesh::BONES_MAX
            )));
        }
        // glTF: with no accessor, each inverse bind matrix is the identity.
        let inverses = match source.inverse_bind_matrices {
            None => IDENTITY.repeat(source.joints.len()),
            Some(accessor) => geometry.floats(buffers, accessor, 16, false)?,
        };
        // glTF lets the accessor hold more matrices than joints: the first are the joints'.
        if inverses.len() < 16 * source.joints.len() {
            return Err(invalid(format!(
                "skin {index}: {} inverse bind matrices for {} joints, where a skin has one a \
                 joint at least",
                inverses.len() / 16,
                source.joints.len()
            )));
        }
        let mut joints = Vec::with_capacity(source.joints.len());
        for (&joint, inverse) in source.joints.iter().zip(inverses.as_chunks::<16>().0) {
            if joint >= self.parents.len() {
                return Err(invalid(format!("skin {index}: joint {joint} is past the nodes")));
            }
            if !binds_at_rest(self.world(joint)?, inverse) {
                return Err(Error::new(
                    ErrorKind::Unsupported,
                    format!(
                        "skin {index}: {}'s inverse bind matrix is not the inverse of its place \
                         at rest: bind the mesh at the skeleton's rest pose before export",
                        self.document.label(joint)
                    ),
                ));
            }
            let pivot = self.world(joint)?.columns[3];
            // The farthest the pivot can be carried from the origin by turning the joints
            // above it about their own pivots: each link of the chain to the top, then the
            // top's pivot, which nothing above it moves.
            let mut chain = 0.0;
            let mut at = joint;
            while let Some(parent) = self.parents[at] {
                let above = self.world(parent)?.columns[3];
                chain += distance(self.world(at)?.columns[3], above);
                at = parent;
            }
            chain += distance(self.world(at)?.columns[3], [0.0; 3]);
            joints.push(Joint { pivot, chain });
        }
        Ok(Skin { joints })
    }
}

/// glTF's 4 by 4 identity, column-major.
const IDENTITY: [f32; 16] =
    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// How far from the identity `binds_at_rest` lets an entry of a joint's place times its
/// inverse bind matrix be: in the linear part, this; in the translation, this times one
/// plus the joint's farthest coordinate from the origin. An exporter writes both matrices
/// in `f32`, whose rounding over a chain of 64 joints leaves the product within about a
/// sixtieth of this, and over 256 within a thirty-fourth
/// (`a_bind_at_rest_passes_and_another_pose_does_not`); a mesh bound in another
/// pose differs by a turn or a shift the eye sees, `1e-2` radians or a millimetre a metre,
/// a hundred times the tolerance and more. It is a check of the source alone: the radius
/// reads the joints' rest transforms and never the matrices.
const BIND_TOLERANCE: f64 = 1e-4;

/// Whether `inverse`, a joint's inverse bind matrix as glTF writes it, column-major, is the
/// inverse of `world`, the joint's place at rest in the source's root space: their product
/// the identity within [`BIND_TOLERANCE`], computed in `f64` with additions, subtractions
/// and products alone, each correctly rounded. A value that is not finite is no inverse.
fn binds_at_rest(world: Affine, inverse: &[f32; 16]) -> bool {
    let entry = |row: usize, column: usize| f64::from(inverse[4 * column + row]);
    let [x, y, z, t] = world.columns;
    let reach = 1.0 + t.iter().fold(0.0_f64, |most, coordinate| most.max(coordinate.abs()));
    let near = |value: f64, identity: f64, tolerance: f64| (value - identity).abs() <= tolerance;
    (0..4).all(|column| {
        let one = |row: usize| if row == column { 1.0 } else { 0.0 };
        let tolerance = if column == 3 { BIND_TOLERANCE * reach } else { BIND_TOLERANCE };
        let rows = (0..3).all(|row| {
            let product = x[row] * entry(0, column)
                + y[row] * entry(1, column)
                + z[row] * entry(2, column)
                + t[row] * entry(3, column);
            near(product, one(row), tolerance)
        });
        // The bottom row of the product is the inverse's own.
        rows && near(entry(3, column), one(3), BIND_TOLERANCE)
    })
}

/// A mesh's skin: its joints, in the order the skin vertices name them.
struct Skin {
    joints: Vec<Joint>,
}

#[derive(Clone, Copy)]
struct Joint {
    /// The joint's pivot at rest, in the source's root space.
    pivot: [f64; 3],
    /// The farthest a turn of the joints above it carries its pivot from the origin.
    chain: f64,
}

/// One primitive's triangles: its vertices in the engine's frame, their skin vertices
/// where the mesh has a skin, and three indices into them a triangle.
struct Triangles {
    vertices: Vec<Vertex>,
    skin: Option<Vec<SkinVertex>>,
    indices: Vec<u32>,
}

struct PrimitiveReader<'a> {
    geometry: &'a Geometry,
    buffers: &'a [Vec<u8>],
    /// The node's transform, for a mesh with no skin.
    place: Option<Affine>,
    skin: Option<&'a Skin>,
}

impl PrimitiveReader<'_> {
    fn primitive(&self, primitive: &Primitive) -> Result<Triangles> {
        if primitive.mode.is_some_and(|mode| mode != TRIANGLES) {
            return Err(Error::new(
                ErrorKind::Unsupported,
                format!(
                    "the mode {}, where the reader reads triangles (4)",
                    primitive.mode.unwrap_or(0)
                ),
            ));
        }
        if primitive.targets.is_some() {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "morph targets, which the engine does not draw: apply them before export",
            ));
        }
        let attribute = |name: &str| primitive.attributes.get(name).copied();
        let required = |name: &str| {
            attribute(name).ok_or_else(|| invalid(format!("no `{name}` attribute: export it")))
        };
        let positions = self.floats(required("POSITION")?, 3, false)?;
        let normals = self.floats(required("NORMAL")?, 3, false)?;
        let count = positions.len() / 3;
        let uvs = match attribute("TEXCOORD_0") {
            Some(index) => self.floats(index, 2, true)?,
            None => vec![0.0; 2 * count],
        };
        if normals.len() / 3 != count || uvs.len() / 2 != count {
            return Err(invalid("attributes of different counts"));
        }
        let mut vertices = Vec::with_capacity(count);
        for vertex in 0..count {
            let position = core::array::from_fn(|axis| f64::from(positions[3 * vertex + axis]));
            let normal = core::array::from_fn(|axis| f64::from(normals[3 * vertex + axis]));
            let (position, normal) = match self.place {
                Some(place) => (place.point(position), place.normal(normal)),
                None => (position, normal),
            };
            let length =
                (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
            if !(length > 0.0 && length.is_finite()) {
                return Err(invalid(format!("vertex {vertex}'s normal has no direction")));
            }
            // Each component rounded once to `f32`; `+ 0.0` writes the zero the turn negates
            // as `+0`, so a vertex's bytes carry no sign a zero was given.
            let narrow = |c: f64| c as f32 + 0.0;
            vertices.push(Vertex {
                position: turn_to_engine_frame(position).map(narrow),
                normal: turn_to_engine_frame(normal.map(|c| c / length)).map(narrow),
                uv: [uvs[2 * vertex], uvs[2 * vertex + 1]].map(|c| c + 0.0),
            });
        }
        let skin = match self.skin {
            None => None,
            Some(skin) => Some(self.skin(primitive, count, skin.joints.len())?),
        };
        let indices = match primitive.indices {
            Some(index) => self.geometry.integers(self.buffers, index, 1, true)?,
            None => (0..count as u32).collect(),
        };
        if indices.len() % 3 != 0 {
            return Err(invalid(format!(
                "{} indices, not a whole number of triangles",
                indices.len()
            )));
        }
        if let Some(index) = indices.iter().find(|&&index| index as usize >= count) {
            return Err(invalid(format!("the index {index}, past the {count} vertices")));
        }
        // A triangle that names a vertex twice covers nothing, and is left out.
        let indices: Vec<u32> = indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|&&[a, b, c]| a != b && b != c && c != a)
            .flatten()
            .copied()
            .collect();
        if indices.is_empty() {
            return Err(invalid("no triangle that names three vertices"));
        }
        Ok(Triangles { vertices, skin, indices })
    }

    fn floats(&self, index: usize, components: usize, normalized: bool) -> Result<Vec<f32>> {
        let floats = self.geometry.floats(self.buffers, index, components, normalized)?;
        if let Some(value) = floats.iter().find(|value| !value.is_finite()) {
            return Err(invalid(format!("accessor {index}: the value {value}")));
        }
        Ok(floats)
    }

    /// The skin vertices of a primitive of `count` vertices, for a skin of `bones` joints:
    /// four influences each, their weights quantised to sum 255 (`quantise`).
    fn skin(&self, primitive: &Primitive, count: usize, bones: usize) -> Result<Vec<SkinVertex>> {
        let attribute = |name: &str| primitive.attributes.get(name).copied();
        if attribute("JOINTS_1").is_some() || attribute("WEIGHTS_1").is_some() {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "more than four influences a vertex (`JOINTS_1`): limit them to four on export",
            ));
        }
        let (Some(joints), Some(weights)) = (attribute("JOINTS_0"), attribute("WEIGHTS_0")) else {
            return Err(invalid("a skinned primitive with no `JOINTS_0` or `WEIGHTS_0`"));
        };
        let joints = self.geometry.integers(self.buffers, joints, 4, false)?;
        let weights = self.floats(weights, 4, true)?;
        if joints.len() / 4 != count || weights.len() / 4 != count {
            return Err(invalid("attributes of different counts"));
        }
        let mut skin = Vec::with_capacity(count);
        for vertex in 0..count {
            let weights: [f32; 4] = core::array::from_fn(|i| weights[4 * vertex + i]);
            let Some(quantised) = quantise(weights) else {
                return Err(invalid(format!(
                    "vertex {vertex}'s weights {weights:?}: one below zero, or none above"
                )));
            };
            let mut skin_vertex = SkinVertex { joints: [0; 4], weights: quantised };
            for influence in 0..4 {
                let joint = joints[4 * vertex + influence];
                // The source's weight, not the byte: a weight that rounds to zero still
                // names its joint.
                if weights[influence] > 0.0 && joint as usize >= bones {
                    return Err(invalid(format!(
                        "vertex {vertex}'s joint {joint}, past the skin's {bones}"
                    )));
                }
                if quantised[influence] != 0 {
                    // Below `BONES_MAX`, 256.
                    skin_vertex.joints[influence] = joint as u8;
                }
            }
            skin.push(skin_vertex);
        }
        Ok(skin)
    }
}

/// glTF's mode of a primitive of triangles.
const TRIANGLES: u32 = 4;

/// Four weights as bytes that sum to 255: each weight's share of their sum times 255,
/// rounded down, then the bytes left over given one each to the shares that lost the
/// most, the first first where two lost alike. `None` for a weight below zero, or none
/// above. In 64-bit floats, each operation correctly rounded, so the bytes are the same on
/// every host.
pub(crate) fn quantise(weights: [f32; 4]) -> Option<[u8; 4]> {
    if weights.iter().any(|&weight| weight < 0.0) {
        return None;
    }
    let sum: f64 = weights.iter().copied().map(f64::from).sum();
    // The weights are finite, so the sum is too.
    if sum <= 0.0 {
        return None;
    }
    let shares = weights.map(|weight| f64::from(weight) / sum * 255.0);
    // Each at most 255.
    let mut bytes = shares.map(|share| share.floor() as u8);
    let given: u32 = bytes.iter().copied().map(u32::from).sum();
    let mut order = [0, 1, 2, 3];
    // Stable: ties keep the first first.
    order.sort_by(|&a, &b| {
        let lost = |i: usize| shares[i] - f64::from(bytes[i]);
        lost(b).total_cmp(&lost(a))
    });
    for &influence in order.iter().take(255 - given as usize) {
        bytes[influence] += 1;
    }
    Some(bytes)
}

/// The vertices of each cluster of `indices`' triangles, as indices into the primitive's
/// vertices in the order the cluster first meets them, and the triangles' local indices:
/// the triangles in their order, a cluster closed where the next triangle would take it
/// past `CLUSTER_TRIANGLES` triangles or `CLUSTER_VERTICES` vertices. A vertex two
/// clusters use is in each, so no cluster shares one with another.
pub(crate) fn clusters(indices: &[u32]) -> Vec<(Vec<u32>, Vec<u8>)> {
    let mut clusters = Vec::new();
    let mut local: BTreeMap<u32, u8> = BTreeMap::new();
    let mut vertices: Vec<u32> = Vec::new();
    let mut locals: Vec<u8> = Vec::new();
    for triangle in indices.as_chunks::<3>().0 {
        let mut new = 0;
        for (at, vertex) in triangle.iter().enumerate() {
            if !local.contains_key(vertex) && !triangle[..at].contains(vertex) {
                new += 1;
            }
        }
        let full = locals.len() / 3 == shader::CLUSTER_TRIANGLES as usize
            || vertices.len() + new > shader::CLUSTER_VERTICES as usize;
        if full {
            clusters.push((core::mem::take(&mut vertices), core::mem::take(&mut locals)));
            local.clear();
        }
        for &vertex in triangle {
            let index = *local.entry(vertex).or_insert_with(|| {
                vertices.push(vertex);
                // Below `CLUSTER_VERTICES`, 128.
                (vertices.len() - 1) as u8
            });
            locals.push(index);
        }
    }
    if !locals.is_empty() {
        clusters.push((vertices, locals));
    }
    clusters
}

/// A cluster built from a primitive.
struct Built {
    material: Option<usize>,
    vertices: Vec<Vertex>,
    skin: Vec<SkinVertex>,
    indices: Vec<u8>,
}

/// A mesh's clusters by level, then by pipeline index.
type Levels = BTreeMap<u32, BTreeMap<u32, Vec<Built>>>;

/// The mesh of `levels`, its radius left at zero, and the materials its clusters name, by
/// glTF index, in the order they first name them.
fn assemble(
    levels: Levels,
    switches: &[f32],
    bones: usize,
    stem: &str,
) -> (Mesh, Vec<Option<usize>>) {
    let mut mesh = Mesh {
        radius: 0.0,
        // At most `BONES_MAX`, as the skin's reading holds it.
        bones: bones as u32,
        levels: Vec::new(),
        parts: Vec::new(),
        clusters: Vec::new(),
        materials: Vec::new(),
        vertices: Vec::new(),
        indices: Vec::new(),
        skin: Vec::new(),
    };
    let mut keys: Vec<Option<usize>> = Vec::new();
    // Each count is held by `Mesh::validate` after, so a cast that loses bits fails it.
    for (level, parts) in levels {
        mesh.levels.push(MeshLevel { switch: switches[level as usize], parts: parts.len() as u32 });
        for (pipeline, clusters) in parts {
            let pipeline = Pipeline::new(pipeline).expect("a pipeline's index");
            mesh.parts.push(MeshPart { pipeline, clusters: clusters.len() as u32 });
            for cluster in clusters {
                let material = match keys.iter().position(|key| *key == cluster.material) {
                    Some(at) => at,
                    None => {
                        keys.push(cluster.material);
                        keys.len() - 1
                    }
                };
                mesh.clusters.push(MeshCluster {
                    vertices: cluster.vertices.len() as u32,
                    triangles: (cluster.indices.len() / 3) as u32,
                    material: material as u32,
                });
                mesh.vertices.extend(cluster.vertices);
                mesh.skin.extend(cluster.skin);
                mesh.indices.extend(cluster.indices);
            }
        }
    }
    mesh.materials = keys
        .iter()
        .map(|&key| AssetRef::new(AssetId::from_name(&material::name(stem, key))))
        .collect();
    (mesh, keys)
}

/// A mesh's mark: `extras.lactose`, `{"level": {"index": i, "switch": s}}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MeshMark {
    #[serde(deserialize_with = "json::object")]
    level: LevelMark,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LevelMark {
    index: u32,
    switch: f64,
}

/// The level and switch a mesh's mark names, or `None` for a mesh with no mark.
fn level_mark(mesh: &crate::geometry::MeshSource) -> Result<Option<(u32, f64)>> {
    if let Some(path) = &mesh.extras.repeated {
        return Err(invalid(format!("`extras.{path}` is written twice")));
    }
    let Some(value) = &mesh.extras.mark else { return Ok(None) };
    let mark: MeshMark =
        json::object(value).map_err(|error| invalid(format!("`extras.{MARK}`: {error}")))?;
    Ok(Some((mark.level.index, mark.level.switch)))
}

/// Each level's switch, finest first: zero for a source with no level mark, where the
/// mesh has one level. Refused: a mark on some mesh nodes' meshes and not on others, a
/// level no mesh node draws, more than `Mesh::LEVELS_MAX`, and two switches for one level.
fn switches(document: &Document, marks: &[(usize, Option<(u32, f64)>)]) -> Result<Vec<f32>> {
    if marks.iter().all(|(_, mark)| mark.is_none()) {
        return Ok(vec![0.0]);
    }
    let mut switches: BTreeMap<u32, (usize, f64)> = BTreeMap::new();
    for &(node, mark) in marks {
        let Some((level, switch)) = mark else {
            return Err(document.refuse(
                node,
                "a mesh with no level mark beside meshes with one: mark every mesh's level",
            ));
        };
        if level >= Mesh::LEVELS_MAX {
            return Err(document.refuse(
                node,
                format!("level {level}, where a mesh has at most {} levels", Mesh::LEVELS_MAX),
            ));
        }
        let (first, first_switch) = *switches.entry(level).or_insert((node, switch));
        if first_switch.to_bits() != switch.to_bits() {
            return Err(document.refuse(
                node,
                format!(
                    "level {level}'s switch {switch}, where {} gives it {first_switch}",
                    document.label(first)
                ),
            ));
        }
    }
    // The levels are distinct, so one is missing below the count exactly where one is
    // above it.
    let count = switches.len() as u32;
    if let Some(level) = (0..count).find(|level| !switches.contains_key(level)) {
        let last = switches.keys().next_back().expect("a level");
        return Err(invalid(format!(
            "no mesh node draws level {level}, where one draws level {last}"
        )));
    }
    Ok(switches.values().map(|&(_, switch)| switch as f32).collect())
}

/// The least `f32` radius whose square, in 64-bit floats, is at least every `positions`'
/// squared length from the origin, as `Mesh::validate` holds a vertex to it.
fn bound(positions: impl Iterator<Item = [f32; 3]>) -> f32 {
    let squared = positions.map(|[x, y, z]| {
        let [x, y, z] = [x, y, z].map(f64::from);
        x * x + y * y + z * z
    });
    radius(squared.fold(0.0, f64::max), 0.0)
}

/// The skin's reach: the farthest any turn of the joints about their rest pivots carries
/// a vertex from the origin. A vertex weighted to a joint is carried at most its distance
/// from the joint's pivot, plus the joint's chain; a blend of joints, within the farthest.
fn reach(mesh: &Mesh, skin: &Skin) -> f32 {
    let mut squared = 0.0_f64;
    let mut reach = 0.0_f64;
    for (vertex, skin_vertex) in mesh.vertices.iter().zip(&mesh.skin) {
        let [x, y, z] = turn_to_engine_frame(vertex.position.map(f64::from));
        squared = squared.max(x * x + y * y + z * z);
        for (joint, weight) in skin_vertex.joints.into_iter().zip(skin_vertex.weights) {
            if weight == 0 {
                continue;
            }
            let joint = skin.joints[usize::from(joint)];
            reach = reach.max(distance([x, y, z], joint.pivot) + joint.chain);
        }
    }
    radius(squared, reach)
}

/// The least `f32` at or above `reach` whose square, in 64-bit floats, is at least
/// `squared`.
fn radius(squared: f64, reach: f64) -> f32 {
    let mut radius = (reach.max(squared.sqrt())) as f32;
    while f64::from(radius) < reach || f64::from(radius) * f64::from(radius) < squared {
        radius = radius.next_up();
    }
    radius
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let [x, y, z] = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (x * x + y * y + z * z).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A turn by the unit quaternion `q`, `[x, y, z, w]`, as a column-major 3 by 3.
    fn turn(q: [f32; 4]) -> [[f64; 3]; 3] {
        let [x, y, z, w] = q.map(f64::from);
        [
            [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
            [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
            [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
        ]
    }

    /// A chain of 256 joints, a skin's most, as an exporter writes it: each joint's rotation, a
    /// unit quaternion in `f32`, and translation, up to 8 metres, in `f32`; each inverse bind
    /// matrix the inverse of the joint's place composed and inverted in `f32` arithmetic.
    /// The cook's places, composed in `f64` from the same `f32` values, pass; a turn of
    /// `1e-2` radians, or a shift of a millimetre a metre of reach, does not.
    #[test]
    fn a_bind_at_rest_passes_and_another_pose_does_not() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            // A value from -1 to 1.
            (state >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
        };
        let mut world = Affine::IDENTITY;
        let mut exported: ([[f32; 3]; 3], [f32; 3]) =
            ([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.0; 3]);
        let mut worst: f64 = 0.0;
        let mut worst_of_64 = 0.0;
        for joint in 0..Mesh::BONES_MAX {
            let q = [next(), next(), next(), next()];
            let length = (q.iter().map(|c| c * c).sum::<f64>()).sqrt();
            let q = q.map(|c| (c / length) as f32);
            let t = [next(), next(), next()].map(|c| (8.0 * c) as f32);
            let local = Affine {
                columns: {
                    let [x, y, z] = turn(q);
                    [x, y, z, t.map(f64::from)]
                },
            };
            world = world.compose(local);
            // The exporter's place, in `f32`: its parent's times the local.
            let (rotation, translation) = exported;
            let local_turn = turn(q).map(|column| column.map(|v| v as f32));
            let apply = |m: [[f32; 3]; 3], v: [f32; 3]| -> [f32; 3] {
                core::array::from_fn(|i| m[0][i] * v[0] + m[1][i] * v[1] + m[2][i] * v[2])
            };
            let place = apply(rotation, t);
            exported = (
                local_turn.map(|column| apply(rotation, column)),
                core::array::from_fn(|i| translation[i] + place[i]),
            );
            // Its inverse, in `f32`: the transposed turn, and the translation turned back.
            let (rotation, translation) = exported;
            let back: [[f32; 3]; 3] =
                core::array::from_fn(|c| core::array::from_fn(|r| rotation[r][c]));
            let shift = apply(back, translation);
            let mut inverse = [0.0_f32; 16];
            for column in 0..3 {
                inverse[4 * column..4 * column + 3].copy_from_slice(&back[column]);
            }
            inverse[12..15].copy_from_slice(&shift.map(|v| -v));
            inverse[15] = 1.0;
            assert!(binds_at_rest(world, &inverse));
            // How near the tolerance it passed, in units of the tolerance.
            let reach = 1.0 + world.columns[3].iter().fold(0.0_f64, |most, v| most.max(v.abs()));
            for column in 0..4 {
                for row in 0..3 {
                    let product = (0..4)
                        .map(|k| world.columns[k][row] * f64::from(inverse[4 * column + k]))
                        .sum::<f64>();
                    let one = if row == column { 1.0 } else { 0.0 };
                    let tolerance =
                        if column == 3 { BIND_TOLERANCE * reach } else { BIND_TOLERANCE };
                    worst = worst.max((product - one).abs() / tolerance);
                }
            }
            // Another pose: the place turned by 1e-2 radians about z, or shifted by a
            // millimetre a metre of reach.
            let (sin, cos) = (1e-2_f64.sin(), 1e-2_f64.cos());
            let turned =
                Affine { columns: [[cos, sin, 0.0], [-sin, cos, 0.0], [0.0, 0.0, 1.0], [0.0; 3]] };
            assert!(!binds_at_rest(world.compose(turned), &inverse));
            let mut shifted = world;
            shifted.columns[3][0] += 1e-3 * reach;
            assert!(!binds_at_rest(shifted, &inverse));
            if joint == 63 {
                worst_of_64 = worst;
            }
        }
        // Printed for the record, over the first 64 joints and over all 256.
        println!(
            "the worst entry of the chain's products: {worst_of_64:e} of the tolerance over 64 \
             joints, {worst:e} over 256"
        );
        assert!(worst < 1.0 / 16.0, "{worst}");
        // A value that is not finite is no inverse.
        let mut inverse = IDENTITY;
        inverse[0] = f32::NAN;
        assert!(!binds_at_rest(Affine::IDENTITY, &inverse));
        assert!(binds_at_rest(Affine::IDENTITY, &IDENTITY));
    }

    /// Each cluster bound at the bound and one past: 64 triangles, then 65; 128 vertices,
    /// then 129; and both at once.
    #[test]
    fn a_cluster_closes_at_each_bound_and_not_before() {
        let shapes = |indices: &[u32]| -> Vec<(usize, usize)> {
            clusters(indices)
                .iter()
                .map(|(vertices, locals)| (vertices.len(), locals.len() / 3))
                .collect()
        };
        let strip = |n: u32| -> Vec<u32> { (0..n).flat_map(|t| [t, t + 1, t + 2]).collect() };
        assert_eq!(shapes(&strip(64)), [(66, 64)]);
        assert_eq!(shapes(&strip(65)), [(66, 64), (3, 1)]);
        // 42 separate triangles, 126 vertices, then two that bring one vertex each: 128 in
        // one cluster; a third such triangle opens a second.
        let mut indices: Vec<u32> = (0..126).collect();
        indices.extend([0, 1, 126, 0, 1, 127]);
        assert_eq!(shapes(&indices), [(128, 44)]);
        indices.extend([0, 1, 128]);
        assert_eq!(shapes(&indices), [(128, 44), (3, 1)]);
        // The 64th triangle brings the 128th vertex.
        let mut both: Vec<u32> = (0..126).collect();
        both.extend([0, 1, 126]);
        for _ in 0..20 {
            both.extend([0, 1, 2]);
        }
        both.extend([0, 1, 127]);
        assert_eq!(shapes(&both), [(128, 64)]);
    }

    /// Over two million sets of weights, from subnormals to the largest `f32`: the bytes
    /// sum to 255, and each is its share of 255 rounded down, or up by one.
    #[test]
    fn every_weight_byte_is_its_share_rounded_down_or_up() {
        let check = |weights: [f32; 4]| {
            let bytes = quantise(weights).expect("a weight above zero");
            assert_eq!(bytes.iter().copied().map(u32::from).sum::<u32>(), 255, "{weights:?}");
            let total: f64 = weights.iter().copied().map(f64::from).sum();
            for (&weight, &byte) in weights.iter().zip(&bytes) {
                let share = (f64::from(weight) / total * 255.0).floor();
                let byte = f64::from(byte);
                assert!(byte == share || byte == share + 1.0, "{weights:?}: {bytes:?}");
            }
        };
        for value in [1e-45_f32, 1e-38, 0.25, 1.0, 3.0e38, f32::MAX] {
            check([value; 4]);
        }
        check([1.0, 1.0, 1.0, 0.0]);
        for small in [1e-45_f32, 1e-7, 1e-3, 0.002, 0.00196, 0.00197] {
            check([1.0 - small, small, 0.0, 0.0]);
        }
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..2_000_000 {
            let weights: [f32; 4] = core::array::from_fn(|_| {
                let bits = next();
                match bits % 5 {
                    0 => 0.0,
                    1 => f32::from_bits((bits >> 8) as u32 & 0x7F7F_FFFF),
                    _ => (bits >> 40) as f32 / (1_u64 << 24) as f32,
                }
            });
            if weights.iter().any(|&weight| weight > 0.0) {
                check(weights);
            }
        }
    }

    #[test]
    fn weights_are_quantised_to_sum_255() {
        assert_eq!(quantise([1.0, 0.0, 0.0, 0.0]), Some([255, 0, 0, 0]));
        assert_eq!(quantise([0.5, 0.5, 0.0, 0.0]), Some([128, 127, 0, 0]));
        assert_eq!(quantise([0.25; 4]), Some([64, 64, 64, 63]));
        // 127.5, 63.75 and 63.75: the two bytes left over go to the two that lost 0.75.
        assert_eq!(quantise([2.0, 1.0, 1.0, 0.0]), Some([127, 64, 64, 0]));
        assert_eq!(quantise([0.0; 4]), None);
        assert_eq!(quantise([1.0, -0.1, 0.0, 0.0]), None);
        for weights in [[0.7, 0.2, 0.1, 0.0], [0.333, 0.333, 0.334, 0.0], [0.9, 0.05, 0.03, 0.02]] {
            let bytes = quantise(weights).unwrap();
            assert_eq!(bytes.iter().copied().map(u32::from).sum::<u32>(), 255, "{weights:?}");
        }
    }

    /// No cluster passes either bound, and each holds every vertex its triangles name.
    #[test]
    fn clusters_hold_their_vertices_within_the_bounds() {
        // A strip of 300 triangles: 302 vertices, each used by up to three triangles.
        let indices: Vec<u32> = (0..300).flat_map(|t| [t, t + 1, t + 2]).collect();
        let built = clusters(&indices);
        let mut triangles = 0;
        for (vertices, locals) in &built {
            assert!(vertices.len() <= shader::CLUSTER_VERTICES as usize);
            assert!(locals.len() / 3 <= shader::CLUSTER_TRIANGLES as usize);
            for (at, &local) in locals.iter().enumerate() {
                assert_eq!(vertices[usize::from(local)], indices[3 * triangles + at]);
            }
            triangles += locals.len() / 3;
        }
        assert_eq!(triangles, 300);
        assert_eq!(built.len(), 300_usize.div_ceil(64));
        // A fan whose triangles each bring two new vertices closes at 128 vertices: 63
        // triangles bring 127, the 64th would bring 129.
        let indices: Vec<u32> = (0..100).flat_map(|t| [0, 2 * t + 1, 2 * t + 2]).collect();
        let built = clusters(&indices);
        assert_eq!(built[0].0.len(), 127);
        assert_eq!(built[0].1.len() / 3, 63);
    }

    #[test]
    fn a_radius_holds_every_position_as_validate_reads_it() {
        let positions = [[0.1, 0.2, 0.3], [-0.3, 0.1, 0.2]];
        let radius = bound(positions.into_iter());
        let squared = positions.map(|p| p.map(f64::from)).map(|[x, y, z]| x * x + y * y + z * z);
        let farthest = squared.into_iter().fold(0.0, f64::max);
        assert!(farthest <= f64::from(radius) * f64::from(radius));
        // The least such radius: one step down leaves the farthest outside.
        assert!(f64::from(radius.next_down()) * f64::from(radius.next_down()) < farthest);
    }
}
