//! The asset cooker: a directory of authored sources cooked into one pack of the store's
//! format. From glTF sources, read by the cooker's own glTF reader over serde_json, it cooks
//! a sim skeleton and, at milestone 3, a mesh, its materials and their textures from PNG
//! images, by one rule from a source to its kinds; and at milestone 2 a shader for each
//! entry point of a Slang source and each target, compiled by the pinned `slangc` and on
//! macOS Apple's `metal`, and checked on what they emitted. From a scene source, at
//! milestone 3, it cooks each region's static block and baseline and the world's region
//! layout, after the meshes the scene names. A source's collision export, the triangles of
//! its mesh's finest level as a `MeshSource`, is a function of the cooked mesh and no asset.
//!
//! Leaf tier, outside the determinism boundary; the binary is `ricotta`. See `README.md`,
//! which states the command line and the source schema as the contract, and `SAFETY.md`.
//! Which packs a process mounts, and in which order, is `lactose_asset::pack_set`.

#![forbid(unsafe_code)]

mod anim;
mod assets;
mod codec;
mod collision;
mod cook;
mod geometry;
mod gltf;
mod json;
mod material;
mod mesh;
mod msl;
mod region;
mod render_clip;
mod render_skeleton;
mod scene;
mod semantics;
mod shader;
mod skeleton;
mod space;
mod spirv;
mod texture;

pub use anim::{clip_asset, clip_samples, state_machine_asset};
pub use collision::collision_export;
pub use cook::{Published, SHADER_KIND, Shaders, cook, cook_in_memory};
pub use shader::Slang;
pub use skeleton::SkeletonProcessor;
