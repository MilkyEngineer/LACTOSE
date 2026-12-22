//! Compile-only: what each lane written against the terrain's surface writes, type-checked
//! and never called; no test is here, and the behaviour is the other tests'. One section for
//! each consumer of `README.md`, "What each consumer needs". They pin the surface: a change
//! that breaks one is a signature change to list.

#![allow(dead_code, unused_variables, missing_docs)]

// --- The cook (`terrain-impl`): the region step's part and the collision's part ----------

/// The two functions `terrain-impl` adds to `lactose-cook`, in the shapes its tables
/// take: `tools/cook/src/region/mod.rs`'s `PARTS` and `region/collision.rs`'s.
mod cook {
    use std::collections::BTreeSet;

    use lactose_asset_api::CookedAsset;
    use lactose_core::{Error, ErrorKind, Result};
    use lactose_ecs::RegionId;
    use lactose_math::Scalar;
    use lactose_physics_api::MeshSource;
    use lactose_terrain::{HeightSource, HeightTile, region_side, tile_name};

    /// The cook's `Region`, which is `pub(crate)` there, with the fields a terrain reads
    /// and the one `terrain-impl` adds: the scene's heights, decoded once for the scene
    /// from the file its `terrain` key names, or `None` for a scene with no terrain.
    struct Region<'a> {
        id: RegionId,
        cell: [i32; 2],
        side: Scalar,
        heights: Option<&'a HeightSource>,
    }

    /// The region step's part: the named asset a region cooks to.
    type Part = fn(&Region<'_>) -> Result<Option<(String, CookedAsset)>>;

    /// The collision's part: the pieces a region's mesh takes.
    type CollisionPart = fn(&Region<'_>) -> Result<Option<Vec<MeshSource>>>;

    /// The entries `terrain-impl` adds: the tile after the block and the collision, and
    /// the terrain's pieces after the scenery's.
    const PARTS: [Part; 1] = [tile];
    const COLLISION_PARTS: [CollisionPart; 1] = [collision];

    /// The region's tile, cut from the scene's heights, or `None` for a region they do
    /// not cover.
    fn cut(region: &Region<'_>) -> Result<Option<HeightTile>> {
        let Some(heights) = region.heights else { return Ok(None) };
        heights.tile(region.cell, region_side(region.side)?)
    }

    /// The tile part: the region's tile under the region's name, with no dependency.
    fn tile(region: &Region<'_>) -> Result<Option<(String, CookedAsset)>> {
        let Some(tile) = cut(region)? else { return Ok(None) };
        let cooked = CookedAsset::new::<HeightTile>(tile.encode(), []);
        Ok(Some((tile_name(region.id), cooked)))
    }

    /// The collision part: the tile's export, one piece, after the scenery's.
    fn collision(region: &Region<'_>) -> Result<Option<Vec<MeshSource>>> {
        Ok(cut(region)?.map(|tile| vec![tile.collision()]))
    }

    /// What the step checks once for the scene, before any region cooks: the heights file
    /// is read because the scene source names it, its name ends as the format's does, and
    /// every cell it covers is a region the source lists.
    fn scene(path: &str, bytes: &[u8], side: Scalar, listed: &BTreeSet<[i32; 2]>) -> Result<()> {
        if !path.ends_with(HeightSource::ENDING) {
            return Err(Error::new(ErrorKind::InvalidData, "the heights file's ending"));
        }
        let heights = HeightSource::decode(bytes)?;
        let cells = heights.cells(region_side(side)?)?;
        for z in 0..cells.count[1] {
            for x in 0..cells.count[0] {
                // In an `i32`: the heights lie inside `COORDINATE_MAX`.
                let cell = [cells.first[0] + x as i32, cells.first[1] + z as i32];
                if !listed.contains(&cell) {
                    return Err(Error::new(ErrorKind::InvalidData, "a covered cell is no region"));
                }
            }
        }
        Ok(())
    }
}

// --- `cargo xtask scene` (`terrain-impl`): the heights' writer --------------------------

/// The generator's terrain module writes the heights file through the crate, so the
/// writer and the cook's reader are one format.
mod scene {
    use lactose_core::Result;
    use lactose_terrain::HeightSource;

    /// The file's bytes for heights the generator computed in `Scalar` and narrowed once.
    fn written(origin: [i32; 2], extent: [u32; 2], samples: Vec<f32>) -> Result<Vec<u8>> {
        Ok(HeightSource::new(origin, extent, samples)?.encode())
    }
}

// --- The client (`characters`): the registration and what it forwards -------------------

/// What `lactose-app-client` writes: the provider made on the renderer's device and
/// registered, then reached through the renderer for each call the render side's job
/// makes. The client and the provider share nothing: the renderer owns the terrain, and
/// every call below goes through the renderer's own `&mut`.
mod client {
    use std::sync::Arc;

    use lactose_asset_api::{ErasedLoader, UntypedHandle};
    use lactose_core::Result;
    use lactose_ecs::RegionId;
    use lactose_renderer::{HeapLayout, RegionArrival, Renderer};
    use lactose_rhi_api::TimelinePoint;
    use lactose_terrain::{HeightTileLoader, Terrain, TerrainDesc, TileStatus};

    /// The store the client loads a region's assets through is given the tile's loader.
    fn the_loader() -> ErasedLoader {
        ErasedLoader::new(HeightTileLoader)
    }

    /// The slots the client gives the terrain of `HeapLayout::caller`: none, so the
    /// caller's range is the present side's as before.
    fn the_heap(present: u32, transients: u32) -> HeapLayout {
        HeapLayout { caller: present + Terrain::HEAP_SLOTS, transients }
    }

    /// At start, and again after a lost device on the renderer made for the new one.
    fn register(renderer: &mut Renderer, desc: &TerrainDesc<'_>) -> Result<()> {
        let terrain = Terrain::new(Arc::clone(renderer.device()), desc)?;
        renderer.add_feature(Box::new(terrain));
        Ok(())
    }

    /// `RegionScene::admit`: the terrain first, and let go again if the renderer
    /// refuses, so that a refusal is whole.
    fn admit(renderer: &mut Renderer, region: RegionId, assets: &[UntypedHandle]) -> Result<u64> {
        let arrival = RegionArrival { region, assets };
        let tile = match renderer.feature_mut::<Terrain>() {
            Some(terrain) => terrain.admit(&arrival)?,
            None => 0,
        };
        match renderer.admit(&arrival) {
            Ok(admission) => Ok(admission.bytes + tile),
            Err(error) => {
                if let Some(terrain) = renderer.feature_mut::<Terrain>() {
                    terrain.release(region);
                }
                Err(error)
            }
        }
    }

    /// `RegionScene::release`: the renderer's answer is the scene's; the terrain's says
    /// only whether the region had a tile.
    fn release(renderer: &mut Renderer, region: RegionId) -> Result<()> {
        renderer.release(region)?;
        if let Some(terrain) = renderer.feature_mut::<Terrain>() {
            terrain.release(region);
        }
        Ok(())
    }

    /// After the frame's submit, beside `Renderer::submitted`.
    fn submitted(renderer: &mut Renderer, point: TimelinePoint) {
        renderer.submitted(point);
        if let Some(terrain) = renderer.feature_mut::<Terrain>() {
            terrain.submitted(point);
        }
    }

    /// For a frame that was not submitted, beside `Renderer::torn`.
    fn torn(renderer: &mut Renderer) {
        renderer.torn();
        if let Some(terrain) = renderer.feature_mut::<Terrain>() {
            terrain.torn();
        }
    }

    /// Whether a region's terrain is drawn by every frame from now on: a read, through
    /// `&Renderer`.
    fn drawn(renderer: &Renderer, region: RegionId) -> bool {
        let status: Option<TileStatus> =
            renderer.feature::<Terrain>().and_then(|terrain| terrain.region(region));
        status.is_some_and(|status| status.pending == 0)
    }
}

// --- `characters`: a body's height against the cooked heights ---------------------------

/// Criterion 5(a)'s assertion, in `lactose-app`'s `integration` binary: the cooked tile's
/// bytes decoded, and a root's height held to the surface under it.
mod characters {
    use lactose_core::Result;
    use lactose_math::{Scalar, Vec3};
    use lactose_terrain::HeightTile;

    /// How far `root` is above the terrain's collision, or `None` where it is over no
    /// sample of this region's tile.
    fn above(cooked: &[u8], root: Vec3) -> Result<Option<Scalar>> {
        let tile = HeightTile::decode(cooked)?;
        Ok(tile.height(root.x, root.z).map(|surface| root.y - surface))
    }
}

// --- `terrain-impl`, `scene-frame`: the reference from the cooked heights ----------------

/// The drawn mesh on the host: every triangle of the terrain's draw, from the latched
/// camera and the tiles, as the reference ray-casts it.
mod reference {
    use lactose_math::Vec3;
    use lactose_math::render::RenderPosition;
    use lactose_terrain::{HeightTile, clipmap};

    /// The centre converts through the render-space type: a simulation position reaches
    /// the clipmap by `RenderPosition::from_sim` and by nothing else.
    fn centred(eye: Vec3) -> Option<[i32; 2]> {
        clipmap::centre(RenderPosition::from_sim(eye))
    }

    /// Triangle `k` of the draw, in metres from the centre of the camera's cell, or
    /// `None` where it is not drawn: its quad is covered by the finer level, or its
    /// region has no tile.
    fn triangle<'t>(
        eye: RenderPosition,
        k: u32,
        side: u32,
        tile_of: impl Fn([i32; 2]) -> Option<&'t HeightTile>,
    ) -> Option<[[f32; 3]; 3]> {
        assert!(k < clipmap::VERTICES / 3);
        let centre = clipmap::centre(eye)?;
        let mut corners = [[0.0; 3]; 3];
        for (at, corner) in corners.iter_mut().enumerate() {
            let vertex = clipmap::vertex(centre, 3 * k + at as u32)?;
            let tile = tile_of(clipmap::cell_of(vertex.quad, side))?;
            let [x, z] = vertex.point;
            // The stitched point is in the quad's own tile.
            let height = tile.at(x, z)?;
            *corner = clipmap::relative(vertex.point, height, eye.cell);
        }
        Some(corners)
    }
}

// --- `terrain-impl`: the provider's own test, on null with no renderer ------------------

/// The provider's draws collected and declared as a pass of their own, over ids the test
/// declared, as `crates/renderer/README.md`, "Providers in the geometry pass", has it.
mod provider {
    use lactose_renderer::graph::{FrameDecl, ImageId, PassId};
    use lactose_renderer::{FeatureView, GeometryDraws, RenderFeature};
    use lactose_terrain::Terrain;

    fn draws_alone<'f>(
        terrain: &'f Terrain,
        frame: &mut FrameDecl<'f>,
        view: FeatureView,
        targets: [ImageId; 5],
    ) -> PassId {
        let view = view.with_g_buffer(targets);
        let mut draws = GeometryDraws::new();
        terrain.geometry(frame, &view, &mut draws);
        // The terrain's copy, where one is owed, is declared by `geometry` and so is
        // before this pass.
        draws.declare(frame, &view, "terrain alone")
    }

    /// The label a renderer's events name the provider by.
    fn named(terrain: &Terrain) -> bool {
        terrain.label() == Terrain::LABEL
    }
}

// --- `memory-m3`, `budgets`, `measure-m3`: the numbers ----------------------------------

/// What a budget reads with no device, and a report with one.
mod memory {
    use lactose_renderer::{PoolUse, Renderer};
    use lactose_terrain::{
        HeightTile, Terrain, TerrainDesc, TerrainMemory, TerrainPool, TerrainStats,
    };

    /// A description's device and upload bytes, and a cooked tile's.
    fn planned(desc: &TerrainDesc<'_>) -> [u64; 3] {
        [desc.device_bytes(), desc.upload_bytes(), HeightTile::cooked_len(desc.side)]
    }

    /// The tiles on the device now, and the most there were, read through the renderer
    /// that owns the terrain.
    fn resident(renderer: &Renderer) -> Option<PoolUse> {
        let memory: TerrainMemory = renderer.feature::<Terrain>()?.memory();
        Some(memory.pools[TerrainPool::Tiles.index()])
    }

    /// The arrivals that waited for a staging slot.
    fn waited(terrain: &Terrain) -> u64 {
        let stats: TerrainStats = terrain.stats();
        stats.waited
    }

    /// The pipelines a client's count adds for the terrain.
    const PIPELINES: u32 = Terrain::PIPELINES;
}
