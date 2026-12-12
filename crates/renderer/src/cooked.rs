//! The cooked kinds the GPU scene is filled from (architecture section 14; the milestone 3
//! plan, decisions 5.7 and 5.8): a mesh as pool-ready streams, clusters and authored levels
//! of detail, a material, an uncompressed texture, and a region's static instance block.
//! `lactose-present-api` cannot name the runtime mesh type and gives it to this crate
//! (D157); `tools/cook` and a client binary are leaf crates and name it here.
//!
//! `README.md`, "Cooked kinds", states each kind's bytes and every refusal.

use core::fmt::Display;

use lactose_asset_api::{Asset, AssetId, AssetKind, AssetRef, Loader};
use lactose_core::{Error, ErrorKind, Result};
use lactose_math::render::RenderPosition;
use lactose_present_api::RenderTransform;
use lactose_rhi_api::{AddressMode, Filter, Format, SamplerDesc};

use crate::records::{Pipeline, SkinVertex, Vertex};
use crate::shader::{CLUSTER_TRIANGLES, CLUSTER_VERTICES};

/// A cooked mesh: every level of detail's vertices, clustered, in the order the pools
/// hold them, so that an arrival copies the three streams as they are and writes only the
/// small tables with the bases the pools gave.
///
/// The firsts are implied by the order and never stored: a level's parts follow the level
/// before's, a part's clusters the part before's, a cluster's vertices and its triangles'
/// local indices the cluster before's. So one mesh has one byte string.
#[derive(Clone, PartialEq, Debug)]
pub struct Mesh {
    /// The radius of a sphere about the mesh's origin that holds every vertex of every
    /// level, in metres, above zero and at most [`RADIUS_MAX`](Self::RADIUS_MAX). For a
    /// mesh with bones the cooker gives the skeleton's reach: no pose puts a vertex
    /// outside it. The cull's bound is this, times the instance's scale, about the
    /// instance's origin.
    pub radius: f32,
    /// The bones the skin stream names, at most [`BONES_MAX`](Self::BONES_MAX): the
    /// length of the palette an instance is skinned with. Zero for a mesh with no skin.
    pub bones: u32,
    /// The levels of detail, finest first, from one to
    /// [`LEVELS_MAX`](Self::LEVELS_MAX).
    pub levels: Vec<MeshLevel>,
    /// The parts of every level, in level order.
    pub parts: Vec<MeshPart>,
    /// The clusters of every part, in part order.
    pub clusters: Vec<MeshCluster>,
    /// The materials a cluster names by its index here, no two equal and none empty. The
    /// mesh's dependencies are these, as a set.
    pub materials: Vec<AssetRef<Material>>,
    /// The vertices of every cluster, in cluster order. No cluster shares a vertex with
    /// another.
    pub vertices: Vec<Vertex>,
    /// The triangles of every cluster, in cluster order: three local indices each, a byte
    /// each, into the cluster's own vertices.
    pub indices: Vec<u8>,
    /// One skin vertex for each vertex, in the same order, or none for a mesh with no
    /// bones.
    pub skin: Vec<SkinVertex>,
}

impl Mesh {
    /// The most levels of detail a mesh has.
    pub const LEVELS_MAX: u32 = 8;

    /// The most bones a mesh's skin names: a joint is a byte.
    pub const BONES_MAX: u32 = 256;

    /// The largest radius, `2^20` metres: with [`StaticInstance::SCALE_MAX`] and the
    /// least field of view, it keeps every product of the cull's rule finite
    /// (`README.md`, "The cull").
    pub const RADIUS_MAX: f32 = 1_048_576.0;

    /// Holds the mesh to `README.md`, "Cooked kinds": `InvalidData`, naming the field,
    /// for each refusal listed there. A mesh that passes is one every call of this crate
    /// accepts.
    pub fn validate(&self) -> Result<()> {
        let refuse = |field: &str, what: &str| refuse("mesh", field, what);
        // The header stores each count as a `u32`; the sums below are taken in 64 bits.
        let counts = [
            ("levels", self.levels.len()),
            ("parts", self.parts.len()),
            ("clusters", self.clusters.len()),
            ("materials", self.materials.len()),
            ("vertices", self.vertices.len()),
            ("indices", self.indices.len() / 3),
        ];
        if let Some((field, _)) = counts.iter().find(|(_, count)| u32::try_from(*count).is_err()) {
            return Err(refuse(field, "a count beyond 32 bits"));
        }
        let radius = self.radius;
        if !radius.is_finite() || radius <= 0.0 || radius > Self::RADIUS_MAX {
            return Err(refuse("radius", "not finite, not above zero, or above `RADIUS_MAX`"));
        }
        if self.bones > Self::BONES_MAX {
            return Err(refuse("bones", "more than `BONES_MAX`"));
        }

        if self.levels.is_empty() || self.levels.len() > Self::LEVELS_MAX as usize {
            return Err(refuse("levels", "none, or more than `LEVELS_MAX`"));
        }
        let mut before: Option<f32> = None;
        for level in &self.levels {
            if level.parts == 0 {
                return Err(refuse("levels", "a level with no part"));
            }
            let switch = level.switch;
            if !switch.is_finite() || switch < 0.0 || switch > MeshLevel::SWITCH_MAX {
                return Err(refuse("switch", "not finite, below zero, or above `SWITCH_MAX`"));
            }
            if before.is_some_and(|before| switch >= before) {
                return Err(refuse("switch", "not less than the level before's"));
            }
            before = Some(switch);
        }
        if sum(self.levels.iter().map(|level| level.parts)) != self.parts.len() as u64 {
            return Err(refuse("levels", "parts that do not sum to the parts given"));
        }

        for part in &self.parts {
            if part.clusters == 0 {
                return Err(refuse("parts", "a part with no cluster"));
            }
            if part.pipeline.has(Pipeline::SKINNED) != (self.bones != 0) {
                return Err(refuse("pipeline", "`SKINNED` other than where the mesh has bones"));
            }
        }
        if sum(self.parts.iter().map(|part| part.clusters)) != self.clusters.len() as u64 {
            return Err(refuse("parts", "clusters that do not sum to the clusters given"));
        }
        let mut first = 0;
        for level in &self.levels {
            let parts = &self.parts[first..first + level.parts as usize];
            if parts.windows(2).any(|pair| pair[0].pipeline >= pair[1].pipeline) {
                return Err(refuse("pipeline", "a level's parts not in ascending pipeline order"));
            }
            first += parts.len();
        }

        // The materials before the clusters that name them, so that a mesh with none is
        // refused for it and not for its first cluster's material.
        if self.materials.is_empty() {
            return Err(refuse("materials", "none"));
        }
        if self.materials.iter().any(|material| material.id().is_none()) {
            return Err(refuse("materials", "`AssetId::NONE`"));
        }
        let mut ids: Vec<AssetId> = self.materials.iter().map(|material| material.id()).collect();
        ids.sort_unstable();
        if ids.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(refuse("materials", "two equal"));
        }

        for cluster in &self.clusters {
            if !(3..=CLUSTER_VERTICES).contains(&cluster.vertices) {
                return Err(refuse("clusters", "fewer than three vertices, or too many"));
            }
            if !(1..=CLUSTER_TRIANGLES).contains(&cluster.triangles) {
                return Err(refuse("clusters", "no triangle, or too many"));
            }
            if cluster.material as usize >= self.materials.len() {
                return Err(refuse("clusters", "a material the mesh does not list"));
            }
        }
        if sum(self.clusters.iter().map(|cluster| cluster.vertices)) != self.vertices.len() as u64 {
            return Err(refuse("clusters", "vertices that do not sum to the vertices given"));
        }
        let triangles = sum(self.clusters.iter().map(|cluster| cluster.triangles));
        if 3 * triangles != self.indices.len() as u64 {
            return Err(refuse("clusters", "triangles that do not sum to a third of the indices"));
        }

        let mut named = vec![false; self.materials.len()];
        for cluster in &self.clusters {
            named[cluster.material as usize] = true;
        }
        if named.contains(&false) {
            return Err(refuse("materials", "one no cluster names"));
        }

        let bound = f64::from(radius) * f64::from(radius);
        for vertex in &self.vertices {
            let components = vertex.position.iter().chain(&vertex.normal).chain(&vertex.uv);
            if !components.copied().all(f32::is_finite) {
                return Err(refuse("vertices", "a component that is not finite"));
            }
            let [x, y, z] = vertex.position.map(f64::from);
            if x * x + y * y + z * z > bound {
                return Err(refuse("vertices", "a position outside the radius"));
            }
        }
        let mut first = 0;
        for cluster in &self.clusters {
            let indices = &self.indices[first..first + 3 * cluster.triangles as usize];
            if indices.iter().any(|&index| u32::from(index) >= cluster.vertices) {
                return Err(refuse("indices", "at or above the cluster's vertex count"));
            }
            first += indices.len();
        }

        let skin_length = if self.bones == 0 { 0 } else { self.vertices.len() };
        if self.skin.len() != skin_length {
            return Err(refuse("skin", "not empty with no bones, or not one for each vertex"));
        }
        for skin in &self.skin {
            if sum(skin.weights.map(u32::from)) != 255 {
                return Err(refuse("skin", "weights that do not sum to 255"));
            }
            if skin.joints.iter().any(|&joint| u32::from(joint) >= self.bones) {
                return Err(refuse("skin", "a joint at or above the bone count"));
            }
            let mut influences = skin.joints.into_iter().zip(skin.weights);
            if influences.any(|(joint, weight)| weight == 0 && joint != 0) {
                return Err(refuse("skin", "an influence of weight zero naming a bone but zero"));
            }
        }
        Ok(())
    }

    /// The mesh's cooked bytes: the one byte string of a mesh that passes
    /// [`validate`](Self::validate).
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let triangles = self.indices.len() / 3;
        let counts = [
            self.levels.len(),
            self.parts.len(),
            self.clusters.len(),
            self.materials.len(),
            self.vertices.len(),
            triangles,
        ];
        let mut out = Vec::with_capacity(
            36 + 8 * self.levels.len()
                + 8 * self.parts.len()
                + 12 * self.clusters.len()
                + 8 * self.materials.len()
                + 32 * self.vertices.len()
                + 3 * triangles
                + 8 * self.skin.len(),
        );
        put(&mut out, [Self::FORMAT_VERSION, self.radius.to_bits(), self.bones]);
        put(&mut out, counts.map(|count| u32::try_from(count).expect("a count `validate` holds")));
        for level in &self.levels {
            put(&mut out, [level.switch.to_bits(), level.parts]);
        }
        for part in &self.parts {
            put(&mut out, [part.pipeline.index(), part.clusters]);
        }
        for cluster in &self.clusters {
            put(&mut out, [cluster.vertices, cluster.triangles, cluster.material]);
        }
        for material in &self.materials {
            out.extend_from_slice(&material.id().to_bits().to_le_bytes());
        }
        for vertex in &self.vertices {
            out.extend_from_slice(&vertex.to_bytes());
        }
        out.extend_from_slice(&self.indices[..3 * triangles]);
        if self.bones != 0 {
            for skin in &self.skin {
                out.extend_from_slice(&skin.joints);
                out.extend_from_slice(&skin.weights);
            }
        }
        out
    }

    /// The mesh `bytes` hold. `VersionMismatch` for bytes of another format version;
    /// `InvalidData` for bytes shorter or longer than their header's counts say, and for a
    /// mesh [`validate`](Self::validate) refuses.
    /// `decode(encode(m))` is `m`, and `encode(decode(b))` is `b`.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut bytes = Reader::open::<Self>("mesh", bytes)?;
        let radius = bytes.f32()?;
        let bones = bytes.u32()?;
        let [levels, parts, clusters, materials, vertices, triangles] =
            [bytes.u32()?, bytes.u32()?, bytes.u32()?, bytes.u32()?, bytes.u32()?, bytes.u32()?];
        let skin = if bones == 0 { 0 } else { vertices };
        let sizes = [(levels, 8), (parts, 8), (clusters, 12), (materials, 8), (vertices, 32)];
        let body = (sizes.into_iter().chain([(triangles, 3), (skin, 8)]))
            .map(|(count, size)| u64::from(count) * size)
            .sum();
        // Every count is now bounded by the bytes given, so nothing below allocates more
        // than they hold.
        bytes.rest(body)?;
        let mesh = Self {
            radius,
            bones,
            levels: bytes.list(levels, |bytes| {
                Ok(MeshLevel { switch: bytes.f32()?, parts: bytes.u32()? })
            })?,
            parts: bytes.list(parts, |bytes| {
                let index = bytes.u32()?;
                let pipeline = Pipeline::new(index)
                    .ok_or_else(|| refuse("mesh", "pipeline", format!("the index {index}")))?;
                Ok(MeshPart { pipeline, clusters: bytes.u32()? })
            })?,
            clusters: bytes.list(clusters, |bytes| {
                let [vertices, triangles, material] = [bytes.u32()?, bytes.u32()?, bytes.u32()?];
                Ok(MeshCluster { vertices, triangles, material })
            })?,
            materials: bytes.list(materials, Reader::asset)?,
            vertices: bytes.list(vertices, |bytes| Ok(Vertex::from_bytes(&bytes.take()?)))?,
            indices: bytes.slice(3 * triangles as usize)?.to_vec(),
            skin: bytes.list(skin, |bytes| {
                Ok(SkinVertex { joints: bytes.take()?, weights: bytes.take()? })
            })?,
        };
        mesh.validate()?;
        Ok(mesh)
    }
}

impl Asset for Mesh {
    const KIND: AssetKind = AssetKind::from_name("render::mesh");
    const FORMAT_VERSION: u32 = 1;
}

/// One level of detail of a [`Mesh`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MeshLevel {
    /// The projected size at and above which the level is drawn, zero or more, at most
    /// [`SWITCH_MAX`](Self::SWITCH_MAX), and less than the level before's
    /// ([`ViewData::cull`](crate::ViewData::cull)). An instance smaller than its coarsest
    /// level's switch is not drawn; a coarsest switch of zero draws it at any size.
    pub switch: f32,
    /// How many of the mesh's parts are the level's, at least one.
    pub parts: u32,
}

impl MeshLevel {
    /// The largest switch, a projected size of sixteen times half the view's height. 16 is
    /// a check of units, a projected size far past any level, which refuses a switch left
    /// in pixels; finiteness alone would allow about `2^23` (`README.md`, "The cull").
    pub const SWITCH_MAX: f32 = 16.0;
}

/// The clusters of one level that one pipeline draws.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct MeshPart {
    /// The pipeline. A level's parts are in ascending pipeline order and no two share
    /// one; [`Pipeline::SKINNED`] is set on every part of a mesh with bones and on none
    /// of a mesh without.
    pub pipeline: Pipeline,
    /// How many of the mesh's clusters are the part's, at least one.
    pub clusters: u32,
}

/// One cluster of a [`Mesh`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct MeshCluster {
    /// The cluster's vertices, from three to
    /// [`CLUSTER_VERTICES`](crate::shader::CLUSTER_VERTICES).
    pub vertices: u32,
    /// The cluster's triangles, from one to
    /// [`CLUSTER_TRIANGLES`](crate::shader::CLUSTER_TRIANGLES).
    pub triangles: u32,
    /// The cluster's material, an index into [`Mesh::materials`].
    pub material: u32,
}

/// The loader of [`Mesh`]: [`Mesh::decode`], then the declared dependencies held to the
/// set of the mesh's materials, in ascending order as a cooked header stores them
/// (`InvalidData` otherwise).
#[derive(Clone, Copy, Debug, Default)]
pub struct MeshLoader;

impl Loader for MeshLoader {
    type Asset = Mesh;

    fn load(&self, bytes: &[u8], dependencies: &[AssetId]) -> Result<Mesh> {
        let mesh = Mesh::decode(bytes)?;
        held("mesh", dependencies, mesh.materials.iter().map(|material| material.id()))?;
        Ok(mesh)
    }
}

/// What a material uses a texture for, in the order of a material's four texture words.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum TextureUse {
    /// The base colour, multiplied by its factor. An sRGB texture.
    BaseColour,
    /// The tangent-space normal. A linear texture. The default is the flat normal.
    Normal,
    /// Occlusion in red, roughness in green and metallic in blue, each multiplied by its
    /// factor. A linear texture.
    Surface,
    /// The emissive colour, multiplied by its factor. An sRGB texture.
    Emissive,
}

impl TextureUse {
    /// The uses, in order.
    pub const ALL: [Self; 4] = [Self::BaseColour, Self::Normal, Self::Surface, Self::Emissive];

    /// The use's index among a material's texture words.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// A texture a material samples, and how.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct MaterialTexture {
    /// The texture.
    pub texture: AssetRef<Texture>,
    /// The sampler it is read through.
    pub sampler: SamplerDesc,
}

/// A cooked material: the parameters of the standard surface, glTF's metallic-roughness
/// set. It carries no pipeline axis: whether a cluster is alpha-tested or two-sided is
/// its part's ([`MeshPart::pipeline`]), stated once, by the cook that read both from one
/// source.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Material {
    /// Which surface of the cooked switch evaluates the material. Zero is the standard
    /// surface, the only one milestone 3 has.
    pub surface: u32,
    /// The base colour's factor, linear, `r g b a`, each from zero to one.
    pub base_colour: [f32; 4],
    /// The emissive colour's factor, linear, each zero or more.
    pub emissive: [f32; 3],
    /// The alpha below which an alpha-tested pipeline discards, from zero to one.
    pub alpha_cutoff: f32,
    /// The metallic factor, from zero to one.
    pub metallic: f32,
    /// The roughness factor, from zero to one.
    pub roughness: f32,
    /// What the normal texture's `x` and `y` are multiplied by.
    pub normal_scale: f32,
    /// How far the occlusion texture darkens, from zero to one.
    pub occlusion: f32,
    /// The texture of each [`TextureUse`], by its index, or `None`. The material's
    /// dependencies are the textures present, as a set: two uses may name one texture.
    pub textures: [Option<MaterialTexture>; 4],
}

impl Material {
    /// Holds the material to `README.md`, "Cooked kinds": `InvalidData`, naming the field.
    pub fn validate(&self) -> Result<()> {
        let refuse = |field: &str, what: &str| refuse("material", field, what);
        // Each factor, and whether it lies in `[0, 1]`: all but the emissive colour and the
        // normal scale do.
        let base_colour = self.base_colour.map(|factor| ("base_colour", factor, true));
        let emissive = self.emissive.map(|factor| ("emissive", factor, false));
        let single = [
            ("alpha_cutoff", self.alpha_cutoff, true),
            ("metallic", self.metallic, true),
            ("roughness", self.roughness, true),
            ("normal_scale", self.normal_scale, false),
            ("occlusion", self.occlusion, true),
        ];
        let factors = || base_colour.into_iter().chain(emissive).chain(single);
        if let Some((field, ..)) = factors().find(|(_, factor, _)| !factor.is_finite()) {
            return Err(refuse(field, "not finite"));
        }
        let outside =
            |(_, factor, unit): &(&str, f32, bool)| *unit && !(0.0..=1.0).contains(factor);
        if let Some((field, ..)) = factors().find(outside) {
            return Err(refuse(field, "outside zero to one"));
        }
        if self.emissive.iter().any(|&factor| factor < 0.0) {
            return Err(refuse("emissive", "below zero"));
        }
        let none = |texture: &MaterialTexture| texture.texture.id().is_none();
        if self.textures.iter().flatten().any(none) {
            return Err(refuse("textures", "a texture present with `AssetId::NONE`"));
        }
        Ok(())
    }

    /// The bytes of every material: the version and the surface, twelve factors, and for
    /// each use a texture's id and five sampler bytes.
    const BYTES: usize = 4 + 4 + 12 * 4 + 4 * (8 + 5);

    /// The material's cooked bytes.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(Self::BYTES);
        let factors = self.base_colour.into_iter().chain(self.emissive).chain([
            self.alpha_cutoff,
            self.metallic,
            self.roughness,
            self.normal_scale,
            self.occlusion,
        ]);
        put(&mut out, [Self::FORMAT_VERSION, self.surface]);
        put(&mut out, factors.map(f32::to_bits));
        for texture in &self.textures {
            let (id, sampler) = match texture {
                Some(texture) => (texture.texture.id().to_bits(), sampler_bytes(texture.sampler)),
                None => (0, [0; 5]),
            };
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&sampler);
        }
        out
    }

    /// The material `bytes` hold, as [`Mesh::decode`] reads a mesh.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut bytes = Reader::open::<Self>("material", bytes)?;
        bytes.rest(Self::BYTES as u64 - 4)?;
        let surface = bytes.u32()?;
        let mut factors = [0.0; 12];
        for factor in &mut factors {
            *factor = bytes.f32()?;
        }
        let mut textures = [None; 4];
        for texture in &mut textures {
            let id = bytes.u64()?;
            let sampler = bytes.take()?;
            *texture = if id == 0 {
                // The one byte string: no texture has the five bytes zero.
                if sampler != [0; 5] {
                    return Err(refuse("material", "textures", "a sampler for no texture"));
                }
                None
            } else {
                let texture = AssetRef::new(AssetId::from_bits(id));
                Some(MaterialTexture { texture, sampler: sampler_desc(sampler)? })
            };
        }
        let [r, g, b, a, emissive @ .., alpha_cutoff, metallic, roughness, normal_scale, occlusion] =
            factors;
        let material = Self {
            surface,
            base_colour: [r, g, b, a],
            emissive,
            alpha_cutoff,
            metallic,
            roughness,
            normal_scale,
            occlusion,
            textures,
        };
        material.validate()?;
        Ok(material)
    }
}

impl Asset for Material {
    const KIND: AssetKind = AssetKind::from_name("render::material");
    const FORMAT_VERSION: u32 = 1;
}

/// The loader of [`Material`]: [`Material::decode`], then the declared dependencies held
/// to the set of the material's textures, as [`MeshLoader`] holds a mesh's.
#[derive(Clone, Copy, Debug, Default)]
pub struct MaterialLoader;

impl Loader for MaterialLoader {
    type Asset = Material;

    fn load(&self, bytes: &[u8], dependencies: &[AssetId]) -> Result<Material> {
        let material = Material::decode(bytes)?;
        let textures = material.textures.iter().flatten().map(|texture| texture.texture.id());
        held("material", dependencies, textures)?;
        Ok(material)
    }
}

/// The texel format of a cooked [`Texture`]. Uncompressed: block-compressed formats are
/// milestone 5's (D170).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TextureFormat {
    /// Four bytes a texel, read as they are.
    Rgba8Unorm,
    /// Four bytes a texel, the colour channels decoded from sRGB.
    Rgba8Srgb,
}

impl TextureFormat {
    /// The device format an image of the texture is made with.
    #[must_use]
    pub const fn device(self) -> Format {
        match self {
            Self::Rgba8Unorm => Format::Rgba8Unorm,
            Self::Rgba8Srgb => Format::Rgba8Srgb,
        }
    }
}

/// A cooked texture: one layer, its mips, uncompressed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Texture {
    /// The texel format.
    pub format: TextureFormat,
    /// The width of mip zero, from one to [`SIDE_MAX`](Self::SIDE_MAX).
    pub width: u32,
    /// The height of mip zero, from one to [`SIDE_MAX`](Self::SIDE_MAX).
    pub height: u32,
    /// The mips, from one to the full chain's count, which is at most
    /// [`MIPS_MAX`](Self::MIPS_MAX). Mip `n` is `max(1, width >> n)` by
    /// `max(1, height >> n)`.
    pub mips: u32,
    /// The texels of every mip, mip zero first, each mip's rows from the first, four
    /// bytes a texel with no padding.
    pub texels: Vec<u8>,
}

impl Texture {
    /// The longest side of a texture: Vulkan's least `maxImageDimension2D`, so no device
    /// refuses an image for its side. `lactose-rhi-api` reports no limit of its own.
    pub const SIDE_MAX: u32 = 4096;

    /// The most mips a texture has: the full chain of a side of [`SIDE_MAX`](Self::SIDE_MAX).
    pub const MIPS_MAX: u32 = 13;

    /// The bytes of the texture's texels, over every mip: what its image takes of the
    /// texture pool's budget, and what an arrival carries for it. Defined for any header:
    /// a count past `u64::MAX` saturates to `u64::MAX`, which no texels match.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        let side = |side: u32, mip: u32| u128::from((side >> mip).max(1));
        // Past the 32nd mip of any side every mip is one texel, so a count `validate`
        // refuses costs no loop of its length. In `u128`, which holds the sum of any
        // header's chain.
        let shifted = self.mips.min(u32::BITS);
        let chain = (0..shifted).map(|mip| side(self.width, mip) * side(self.height, mip));
        let bytes = 4 * (chain.sum::<u128>() + u128::from(self.mips - shifted));
        u64::try_from(bytes).unwrap_or(u64::MAX)
    }

    /// Holds the texture to `README.md`, "Cooked kinds": `InvalidData`, naming the field.
    pub fn validate(&self) -> Result<()> {
        let refuse = |field: &str, what: &str| refuse("texture", field, what);
        for (field, side) in [("width", self.width), ("height", self.height)] {
            if side == 0 || side > Self::SIDE_MAX {
                return Err(refuse(field, "zero, or above `SIDE_MAX`"));
            }
        }
        // `floor(log2(max(width, height))) + 1`, at most `MIPS_MAX` (`src/lib.rs`).
        let chain = self.width.max(self.height).ilog2() + 1;
        if self.mips == 0 || self.mips > chain {
            return Err(refuse("mips", "none, or more than the full chain's count"));
        }
        if u64::try_from(self.texels.len()).ok() != Some(self.bytes()) {
            return Err(refuse("texels", "not `Texture::bytes` of them"));
        }
        Ok(())
    }

    /// The texture's cooked bytes.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(20 + self.texels.len());
        let format = match self.format {
            TextureFormat::Rgba8Unorm => 0,
            TextureFormat::Rgba8Srgb => 1,
        };
        put(&mut out, [Self::FORMAT_VERSION, format, self.width, self.height, self.mips]);
        out.extend_from_slice(&self.texels);
        out
    }

    /// The texture `bytes` hold, as [`Mesh::decode`] reads a mesh.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut bytes = Reader::open::<Self>("texture", bytes)?;
        let format = match bytes.u32()? {
            0 => TextureFormat::Rgba8Unorm,
            1 => TextureFormat::Rgba8Srgb,
            other => return Err(refuse("texture", "format", format!("the number {other}"))),
        };
        let [width, height, mips] = [bytes.u32()?, bytes.u32()?, bytes.u32()?];
        let mut texture = Self { format, width, height, mips, texels: Vec::new() };
        // `Texture::bytes` is defined for any header, saturating, and costs no loop of the
        // mip count's length.
        bytes.rest(texture.bytes())?;
        texture.texels = bytes.into_rest().to_vec();
        texture.validate()?;
        Ok(texture)
    }
}

impl Asset for Texture {
    const KIND: AssetKind = AssetKind::from_name("render::texture");
    const FORMAT_VERSION: u32 = 1;
}

/// The loader of [`Texture`]: [`Texture::decode`], with no dependency.
#[derive(Clone, Copy, Debug, Default)]
pub struct TextureLoader;

impl Loader for TextureLoader {
    type Asset = Texture;

    fn load(&self, bytes: &[u8], dependencies: &[AssetId]) -> Result<Texture> {
        let texture = Texture::decode(bytes)?;
        held("texture", dependencies, [])?;
        Ok(texture)
    }
}

/// One static instance of a [`StaticBlock`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct StaticInstance {
    /// Where the instance is, in render space, as the cook converted it from the scene's
    /// source (`RenderTransform::from_sim`).
    pub transform: RenderTransform,
    /// The instance's mesh, an index into [`StaticBlock::meshes`].
    pub mesh: u32,
    /// The uniform scale, above zero and at most [`SCALE_MAX`](Self::SCALE_MAX).
    pub scale: f32,
}

impl StaticInstance {
    /// The largest scale, `2^10`: with [`Mesh::RADIUS_MAX`] and the least field of view,
    /// it keeps every product of the cull's rule finite (`README.md`, "The cull").
    pub const SCALE_MAX: f32 = 1024.0;
}

/// A region's static cooked instances (architecture section 5.3): what reaches the GPU
/// scene from IO as one run of slots and never passes through a world, extract or
/// [`Renderer::prepare`](crate::Renderer::prepare) (decision 5.7).
#[derive(Clone, PartialEq, Debug)]
pub struct StaticBlock {
    /// The meshes an instance names by its index here, in ascending id order with no two
    /// equal, each named by at least one instance: the block's dependencies, as a cooked
    /// header lists them. None has bones, which the block cannot know and
    /// [`Renderer::admit`](crate::Renderer::admit) refuses.
    pub meshes: Vec<AssetRef<Mesh>>,
    /// The instances, in the order of the scene's source. An instance's slot is the run's
    /// first plus its index here.
    pub instances: Vec<StaticInstance>,
}

impl StaticBlock {
    /// Holds the block to `README.md`, "Cooked kinds": `InvalidData`, naming the field.
    pub fn validate(&self) -> Result<()> {
        let refuse = |field: &str, what: &str| refuse("static block", field, what);
        if self.meshes.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(refuse("meshes", "not in strictly ascending id order"));
        }
        if self.meshes.iter().any(|mesh| mesh.id().is_none()) {
            return Err(refuse("meshes", "`AssetId::NONE`"));
        }
        let half = RenderPosition::CELL_SIZE / 2.0;
        let mut named = vec![false; self.meshes.len()];
        for instance in &self.instances {
            let Some(named) = named.get_mut(instance.mesh as usize) else {
                return Err(refuse("instances", "a mesh the block does not list"));
            };
            *named = true;
            let scale = instance.scale;
            if !scale.is_finite() || scale <= 0.0 || scale > StaticInstance::SCALE_MAX {
                return Err(refuse("scale", "not finite, not above zero, or above `SCALE_MAX`"));
            }
            // A NaN or an infinity lies in no range.
            let offset = instance.transform.position.offset;
            if !offset.iter().all(|axis| (-half..=half).contains(axis)) {
                return Err(refuse("offset", "not finite, or outside half a cell"));
            }
            // A component that is not finite gives a NaN or an infinity, refused alike.
            let rotation = instance.transform.rotation.map(f64::from);
            let length = rotation.iter().map(|component| component * component).sum::<f64>();
            if length.is_nan() || (length - 1.0).abs() > ROTATION_SLACK {
                return Err(refuse("rotation", "a squared length not within a thousandth of one"));
            }
        }
        if named.contains(&false) {
            return Err(refuse("meshes", "one no instance names"));
        }
        Ok(())
    }

    /// The block's cooked bytes: what a cooked region's block and a test-side builder's
    /// are compared by, byte for byte.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let count = |count: usize| u32::try_from(count).expect("a count `validate` holds");
        let mut out = Vec::with_capacity(12 + 8 * self.meshes.len() + 48 * self.instances.len());
        put(
            &mut out,
            [Self::FORMAT_VERSION, count(self.meshes.len()), count(self.instances.len())],
        );
        for mesh in &self.meshes {
            out.extend_from_slice(&mesh.id().to_bits().to_le_bytes());
        }
        for instance in &self.instances {
            let RenderTransform { position, rotation } = instance.transform;
            put(&mut out, position.cell.map(i32::cast_unsigned));
            put(&mut out, position.offset.map(f32::to_bits));
            put(&mut out, rotation.map(f32::to_bits));
            put(&mut out, [instance.mesh, instance.scale.to_bits()]);
        }
        out
    }

    /// The block `bytes` hold, as [`Mesh::decode`] reads a mesh.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut bytes = Reader::open::<Self>("static block", bytes)?;
        let [meshes, instances] = [bytes.u32()?, bytes.u32()?];
        bytes.rest(u64::from(meshes) * 8 + u64::from(instances) * 48)?;
        let block = Self {
            meshes: bytes.list(meshes, Reader::asset)?,
            instances: bytes.list(instances, |bytes| {
                let cell = [bytes.u32()?, bytes.u32()?, bytes.u32()?].map(u32::cast_signed);
                let offset = [bytes.f32()?, bytes.f32()?, bytes.f32()?];
                let rotation = [bytes.f32()?, bytes.f32()?, bytes.f32()?, bytes.f32()?];
                let transform =
                    RenderTransform { position: RenderPosition { cell, offset }, rotation };
                Ok(StaticInstance { transform, mesh: bytes.u32()?, scale: bytes.f32()? })
            })?,
        };
        block.validate()?;
        Ok(block)
    }
}

impl Asset for StaticBlock {
    const KIND: AssetKind = AssetKind::from_name("render::static_block");
    const FORMAT_VERSION: u32 = 1;
}

/// The loader of [`StaticBlock`]: [`StaticBlock::decode`], then the declared dependencies
/// held to the block's meshes, which are already in a header's order.
#[derive(Clone, Copy, Debug, Default)]
pub struct StaticBlockLoader;

impl Loader for StaticBlockLoader {
    type Asset = StaticBlock;

    fn load(&self, bytes: &[u8], dependencies: &[AssetId]) -> Result<StaticBlock> {
        let block = StaticBlock::decode(bytes)?;
        held("static block", dependencies, block.meshes.iter().map(|mesh| mesh.id()))?;
        Ok(block)
    }
}

/// How far a static instance's rotation's squared length may lie from one, in 64-bit
/// floats: one part in a thousand.
const ROTATION_SLACK: f64 = 1.0e-3;

/// A refusal of a kind's `validate`: `InvalidData`, naming the kind and the field.
fn refuse(kind: &str, field: &str, what: impl Display) -> Error {
    Error::new(ErrorKind::InvalidData, format!("the {kind}'s {field}: {what}"))
}

/// The sum of `counts` in 64 bits, where no count of a value in memory wraps.
fn sum(counts: impl IntoIterator<Item = u32>) -> u64 {
    counts.into_iter().map(u64::from).sum()
}

/// Appends `words`, four little-endian bytes each.
fn put(out: &mut Vec<u8>, words: impl IntoIterator<Item = u32>) {
    for word in words {
        out.extend_from_slice(&word.to_le_bytes());
    }
}

/// A sampler's five bytes: the three filters, 0 for `Nearest` and 1 for `Linear`, then the
/// two address modes, 0 for `Repeat` and 1 for `ClampToEdge`.
fn sampler_bytes(sampler: SamplerDesc) -> [u8; 5] {
    let filter = |filter| u8::from(filter == Filter::Linear);
    let address = |address| u8::from(address == AddressMode::ClampToEdge);
    [
        filter(sampler.magnify),
        filter(sampler.minify),
        filter(sampler.mip),
        address(sampler.address_u),
        address(sampler.address_v),
    ]
}

/// The sampler [`sampler_bytes`] gives `bytes`: `InvalidData` for a byte that names no
/// filter or mode.
fn sampler_desc(bytes: [u8; 5]) -> Result<SamplerDesc> {
    let invalid = |byte| refuse("material", "textures", format!("the sampler byte {byte}"));
    let filter = |byte| match byte {
        0 => Ok(Filter::Nearest),
        1 => Ok(Filter::Linear),
        other => Err(invalid(other)),
    };
    let address = |byte| match byte {
        0 => Ok(AddressMode::Repeat),
        1 => Ok(AddressMode::ClampToEdge),
        other => Err(invalid(other)),
    };
    let [magnify, minify, mip, address_u, address_v] = bytes;
    Ok(SamplerDesc {
        magnify: filter(magnify)?,
        minify: filter(minify)?,
        mip: filter(mip)?,
        address_u: address(address_u)?,
        address_v: address(address_v)?,
    })
}

/// Refuses `declared`, a cooked header's dependencies in ascending order, unless it is the
/// set of `named`, the assets the value names: a dependency missing from the header would
/// be missing from every table the store pins from it.
fn held(kind: &str, declared: &[AssetId], named: impl IntoIterator<Item = AssetId>) -> Result<()> {
    let mut named: Vec<AssetId> = named.into_iter().collect();
    named.sort_unstable();
    named.dedup();
    if named == declared {
        return Ok(());
    }
    let what = format!("{} declared, not the {} the bytes name", declared.len(), named.len());
    Err(refuse(kind, "dependencies", what))
}

/// A cursor over one kind's cooked bytes: a read of a field the bytes end inside is
/// `InvalidData`.
struct Reader<'a> {
    kind: &'static str,
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    /// A reader past the format version, which must be `T`'s, `VersionMismatch` otherwise.
    /// The version is read before any count, so bytes of another version are never
    /// refused for their length.
    fn open<T: Asset>(kind: &'static str, bytes: &'a [u8]) -> Result<Self> {
        let mut reader = Self { kind, bytes };
        let version = reader.u32()?;
        if version != T::FORMAT_VERSION {
            let what = format!("the {kind}'s format version: {version}, not {}", T::FORMAT_VERSION);
            return Err(Error::new(ErrorKind::VersionMismatch, what));
        }
        Ok(reader)
    }

    /// `InvalidData` unless exactly `length` bytes remain: bytes shorter or longer than
    /// their header's counts say.
    fn rest(&self, length: u64) -> Result<()> {
        if self.bytes.len() as u64 == length {
            return Ok(());
        }
        let what = format!("{} bytes after the header, not {length}", self.bytes.len());
        Err(refuse(self.kind, "bytes", what))
    }

    /// The bytes not yet read.
    fn into_rest(self) -> &'a [u8] {
        self.bytes
    }

    fn slice(&mut self, length: usize) -> Result<&'a [u8]> {
        let Some((head, rest)) = self.bytes.split_at_checked(length) else {
            return Err(refuse(self.kind, "bytes", "an end inside a field"));
        };
        self.bytes = rest;
        Ok(head)
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let Some((head, rest)) = self.bytes.split_first_chunk::<N>() else {
            return Err(refuse(self.kind, "bytes", "an end inside a field"));
        };
        self.bytes = rest;
        Ok(*head)
    }

    fn u32(&mut self) -> Result<u32> {
        self.take().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Result<u64> {
        self.take().map(u64::from_le_bytes)
    }

    /// An `f32` from its bits as they are: no float is parsed, so a decode is the same on
    /// every host.
    fn f32(&mut self) -> Result<f32> {
        self.u32().map(f32::from_bits)
    }

    fn asset<T>(&mut self) -> Result<AssetRef<T>> {
        self.u64().map(|bits| AssetRef::new(AssetId::from_bits(bits)))
    }

    /// `count` elements, each read by `read`.
    fn list<T>(&mut self, count: u32, read: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        let mut read = read;
        (0..count).map(|_| read(self)).collect()
    }
}
