//! The cooked kinds the GPU scene is filled from (architecture section 14; the milestone 3
//! plan, decisions 5.7 and 5.8): a mesh as pool-ready streams, clusters and authored levels
//! of detail, a material, an uncompressed texture, and a region's static instance block.
//! `lactose-present-api` cannot name the runtime mesh type and gives it to this crate
//! (D157); `tools/cook` and a client binary are leaf crates and name it here.
//!
//! **Status: facade.** `README.md`, "Cooked kinds", states each kind's bytes and every
//! refusal. The `validate` bodies are `scene-impl`'s; `encode`, `decode`, the loaders and
//! the golden bytes are `cook-mesh`'s for the mesh, the material and the texture, and
//! `cook-region`'s for the block.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: every deciding body is `todo!()`; `scene-impl`, `cook-mesh` and \
              `cook-region` remove this with the module's last one"
)]

use lactose_asset_api::{Asset, AssetId, AssetKind, AssetRef, Loader};
use lactose_core::Result;
use lactose_present_api::RenderTransform;
use lactose_rhi_api::{Format, SamplerDesc};

use crate::records::{Pipeline, SkinVertex, Vertex};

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
        todo!()
    }

    /// The mesh's cooked bytes: the one byte string of a mesh that passes
    /// [`validate`](Self::validate).
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        todo!()
    }

    /// The mesh `bytes` hold. `VersionMismatch` for bytes of another format version;
    /// `InvalidData` for bytes shorter or longer than their header's counts say, and for a
    /// mesh [`validate`](Self::validate) refuses.
    /// `decode(encode(m))` is `m`, and `encode(decode(b))` is `b`.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        todo!()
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
        todo!()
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
        todo!()
    }

    /// The material's cooked bytes.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        todo!()
    }

    /// The material `bytes` hold, as [`Mesh::decode`] reads a mesh.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        todo!()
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
        todo!()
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
    /// texture pool's budget, and what an arrival carries for it.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        todo!()
    }

    /// Holds the texture to `README.md`, "Cooked kinds": `InvalidData`, naming the field.
    pub fn validate(&self) -> Result<()> {
        todo!()
    }

    /// The texture's cooked bytes.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        todo!()
    }

    /// The texture `bytes` hold, as [`Mesh::decode`] reads a mesh.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        todo!()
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
        todo!()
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
        todo!()
    }

    /// The block's cooked bytes: what a cooked region's block and a test-side builder's
    /// are compared by, byte for byte.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        todo!()
    }

    /// The block `bytes` hold, as [`Mesh::decode`] reads a mesh.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        todo!()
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
        todo!()
    }
}
