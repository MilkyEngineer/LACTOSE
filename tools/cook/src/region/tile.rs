//! A region's height tile, the third part (`crates/terrain/README.md`, "The two parts"): the
//! region's square of the scene's heights, cut from the one file the scene source's
//! `terrain` key names, and the check of that file, made once for the scene before any region
//! cooks.

use std::collections::BTreeSet;

use lactose_asset_api::CookedAsset;
use lactose_core::{Error, Result};
use lactose_terrain::{HeightSource, HeightTile, HeightTileLoader, region_side, tile_name};

use super::Region;
use crate::cook::checked;
use crate::gltf::invalid;
use crate::scene::Scene;

/// The scene's heights, `bytes`, read from the file `file` its `terrain` key names, held to
/// the terrain's rules once for the scene: the name ends in `HeightSource::ENDING`, the
/// bytes decode, the scene's side is a region side (`region_side`), the heights cover whole
/// cells of it (`HeightSource::cells`), and every cell they cover is a region the scene
/// source lists. Each refusal keeps its kind and is prefixed `the terrain`, and the first
/// cell found with no region, in rows of ascending z and each row in ascending x, is named.
pub(crate) fn heights(scene: &Scene, file: &str, bytes: &[u8]) -> Result<HeightSource> {
    if !file.ends_with(HeightSource::ENDING) {
        return Err(invalid(format!(
            "the terrain: its heights file `{file}` does not end in `{}`",
            HeightSource::ENDING
        )));
    }
    let heights = HeightSource::decode(bytes).map_err(terrain)?;
    let cells = heights.cells(region_side(scene.side).map_err(terrain)?).map_err(terrain)?;
    let listed: BTreeSet<[i32; 2]> = scene.regions.iter().map(|region| region.cell).collect();
    for z in 0..cells.count[1] {
        for x in 0..cells.count[0] {
            // In an `i32`: the heights lie inside `COORDINATE_MAX`, and a cell is at least a
            // metre.
            let cell = [cells.first[0] + x as i32, cells.first[1] + z as i32];
            if !listed.contains(&cell) {
                return Err(invalid(format!(
                    "the terrain: its heights cover the cell ({}, {}), and no region of the \
                     scene is at it",
                    cell[0], cell[1]
                )));
            }
        }
    }
    Ok(heights)
}

/// The region's tile, cut from the scene's heights, or `None` for a region of a scene with no
/// terrain, or one the heights do not cover.
pub(super) fn cut(region: &Region<'_>) -> Result<Option<HeightTile>> {
    let Some(heights) = region.heights else { return Ok(None) };
    heights.tile(region.cell, region_side(region.side)?)
}

/// The tile's part: the region's tile under `tile_name(region)`, of no dependency, loaded
/// back through `HeightTileLoader` before it is returned; `None` where [`cut`] gives none.
pub(super) fn cook(region: &Region<'_>) -> Result<Option<(String, CookedAsset)>> {
    let Some(tile) = cut(region)? else { return Ok(None) };
    let cooked = checked(HeightTileLoader, &tile, tile.encode(), [])?;
    Ok(Some((tile_name(region.id), cooked)))
}

/// `error` as a refusal of the scene's terrain.
pub(crate) fn terrain(error: Error) -> Error {
    Error::new(error.kind(), format!("the terrain: {}", error.message()))
}
