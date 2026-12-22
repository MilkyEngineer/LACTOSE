//! Test content generated from a seed (D178): the proof scenes' authored sources, byte for
//! byte the same on every host, the scenes as values, and the builder a test places them
//! with. The binary `scene-gen`, which `cargo xtask scene` runs, writes a scene's sources.
//!
//! Leaf tier, outside the determinism boundary, and a test-support crate: any crate may name
//! it as a dev-dependency, and a crate it reaches, `lactose-renderer` or `lactose-cook`,
//! calls it from integration tests alone. It registers nothing in a world. See `README.md`,
//! which states the scenes, the values and the rule that makes their bytes the same on
//! every host as the contract.

#![forbid(unsafe_code)]

mod build;
mod character;
mod draw;
mod field;
mod json;
mod mesh;
mod reduced;
mod scene;
mod terrain;
mod walkers;
mod wall;

use lactose_core::Result;

pub use build::{CookedField, StationCount};
pub use character::{Character, CharacterClip, CharacterJoint, ClipChannel, MarkedJoint};
pub use field::{Field, Level, MESHES, Placement, Station};
pub use walkers::Walkers;

/// The scenes by name, in byte order: `characters`, which is no field, `field-500k`, its
/// reduced form `field-5k`, `reduced`, `streaming`, and `terrain`, `walkers` and `wall`. Of
/// these only the two of `field` in their name and `streaming` are fields.
pub const SCENES: &[&str] =
    &["characters", "field-500k", "field-5k", "reduced", "streaming", "terrain", "walkers", "wall"];

/// One file of a scene: its path below the sources directory, `/`-separated, and its bytes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Source {
    /// The path, `/`-separated names below the sources directory.
    pub path: String,
    /// The file's bytes.
    pub bytes: Vec<u8>,
}

/// The sources of the scene `scene`, one of [`SCENES`], in byte order of the paths: what
/// `cargo xtask scene` writes. `NotFound` for another name.
pub fn sources(scene: &str) -> Result<Vec<Source>> {
    if scene == character::NAME {
        return Ok(Character::walker().sources());
    }
    if scene == reduced::NAME {
        return Ok(reduced::sources());
    }
    if scene == terrain::NAME {
        return Ok(terrain::sources());
    }
    if scene == walkers::NAME {
        return Ok(Walkers::sources());
    }
    if scene == wall::NAME {
        return Ok(wall::sources());
    }
    Field::named(scene)?.sources()
}

/// The digest of each source of the scene `scene`, files and values, in byte order of their
/// names (`README.md`, "Digests"). `NotFound` for a name not in [`SCENES`].
pub fn digests(scene: &str) -> Result<Vec<(String, u64)>> {
    if scene == character::NAME {
        return Ok(character::digests());
    }
    if scene == reduced::NAME {
        return Ok(reduced::digests());
    }
    if scene == terrain::NAME {
        return Ok(terrain::digests());
    }
    if scene == walkers::NAME {
        return Ok(walkers::digests());
    }
    if scene == wall::NAME {
        return Ok(wall::digests());
    }
    Field::named(scene)?.digests()
}
