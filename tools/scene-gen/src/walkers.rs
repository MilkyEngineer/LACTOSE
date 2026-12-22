//! The scene `walkers` (`README.md`, "The walkers"): the terrain's sixteen regions under
//! GUIDs of its own, with the walker's mesh and simulation assets in one region's spawnable
//! set. It places nothing: the walk of `game-sim` spawns the walkers.

use std::collections::BTreeMap;

use lactose_asset_api::CookedAsset;
use lactose_cook::{Published, cook_in_memory};
use lactose_core::Result;

use crate::terrain::{self, Held};
use crate::{Character, Source};

/// The scene's name in `SCENES`.
pub(crate) const NAME: &str = "walkers";

/// The scene source's path below the sources.
const PATH: &str = "walkers.scene";

/// The scene's authored GUID, `walkers` in ASCII and a number.
const SCENE_GUID: &str = "77616c6b657273000000000000000001";

/// The scene's one mesh.
const MESH: &str = "characters/walker.gltf";

/// What a walker's row names that no mesh index reaches. The machine's clips are its
/// dependencies, which a region's set reaches without naming them.
const ASSETS: [&str; 2] = ["characters/walker.skeleton", "characters/walker.state-machine"];

/// The scene `walkers` for a test (`README.md`, "The walkers"): its sources, the assets they
/// cook to, the walker's simulation assets, which no source holds, and the ground the walkers
/// stand on. A store of [`cook`](Self::cook)'s assets and [`sim_assets`](Self::sim_assets)
/// answers everything the scene's regions name.
#[derive(Clone, Copy, Debug)]
pub struct Walkers;

impl Walkers {
    /// The cell of the walkers' region: the one region whose spawnable set holds the walker's
    /// mesh, its skeleton and its state machine.
    pub const CELL: [i32; 2] = [0, 0];

    /// The edge of a region's square cell, in metres.
    pub const SIDE: u32 = terrain::SIDE;

    /// The walkers' region's ID, as the cook gives it.
    #[must_use]
    pub fn region() -> u64 {
        terrain::region_id(SCENE_GUID, Self::CELL).expect("the walkers' cell is a region's")
    }

    /// The scene's sources, in byte order of the paths: the walker's two files, as
    /// `characters` writes them, the terrain's heights file, as `terrain` writes it, and the
    /// scene source.
    #[must_use]
    pub fn sources() -> Vec<Source> {
        let held = Held { cell: Self::CELL, spawnable: &[0], assets: &ASSETS };
        let mut sources = Character::walker().sources();
        sources.push(terrain::heights_file());
        sources.push(terrain::scene(PATH, SCENE_GUID, &[MESH], Some(&held)));
        sources
    }

    /// The scene's sources cooked by `lactose_cook::cook_in_memory`, the code RICOTTA runs on
    /// the directory `cargo xtask scene walkers` writes: each asset with the cook's name, ID
    /// and version, in the cook's order.
    pub fn cook() -> Result<Vec<(Published, CookedAsset)>> {
        let held: BTreeMap<String, Vec<u8>> =
            Self::sources().into_iter().map(|source| (source.path, source.bytes)).collect();
        cook_in_memory(&held)
    }

    /// The walker's simulation assets, [`Character::sim_assets`]: what the walkers' region
    /// names, or reaches, that [`cook`](Self::cook) does not hold.
    pub fn sim_assets() -> Result<Vec<(Published, CookedAsset)>> {
        Character::walker().sim_assets()
    }
}

/// The digest of each source, by its path, in byte order (`README.md`, "Digests"). The scene
/// has no values.
pub(crate) fn digests() -> Vec<(String, u64)> {
    terrain::digests_of(Walkers::sources())
}
