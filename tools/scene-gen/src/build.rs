//! The builder (`README.md`, "The builder"): a field's mesh sources cooked by the cook's own
//! code, the static block of the placements a test hands it, and a station's count by the
//! cull's rule.

use std::collections::{BTreeMap, BTreeSet};

use lactose_asset_api::{Asset, AssetId, AssetRef, CookedAsset, Loader, UntypedHandle};
use lactose_cook::{Published, cook_in_memory};
use lactose_core::{Error, ErrorKind, Result};
use lactose_math::render::RenderPosition;
use lactose_present_api::RenderTransform;
use lactose_renderer::{
    InstancePlace, Material, MaterialLoader, Mesh, MeshLoader, StaticBlock, StaticInstance,
    ViewData,
};

use crate::field::{Field, MESHES, Placement, mesh_stem};

/// A field's mesh sources, cooked.
#[derive(Clone)]
pub struct CookedField {
    /// What the cook returned, in byte order of the names.
    assets: Vec<(Published, CookedAsset)>,
    /// Each asset loaded, in the same order.
    handles: Vec<UntypedHandle>,
    /// Each mesh's ID and the triangles of each of its levels, by the field's mesh index.
    meshes: Vec<CookedMesh>,
}

/// What a station's count reads of one mesh.
#[derive(Clone)]
struct CookedMesh {
    id: AssetId,
    radius: f32,
    switches: Vec<f32>,
    triangles: Vec<u64>,
}

/// What the cull's rule draws of a field from one station.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StationCount {
    /// The instances drawn.
    pub survivors: u32,
    /// The triangles of the level each is drawn at, summed.
    pub triangles: u64,
}

impl Field {
    /// The field's mesh sources cooked by `lactose_cook::cook_in_memory`, the code RICOTTA
    /// runs on the directory `cargo xtask scene` writes: each mesh and its one material, with
    /// the cook's names, IDs and versions, and each loaded through its kind's loader. The
    /// scene source is left out, so no region is cooked here.
    pub fn cook(&self) -> Result<CookedField> {
        let sources = self.mesh_sources()?;
        let held: BTreeMap<String, Vec<u8>> =
            sources.into_iter().map(|source| (source.path, source.bytes)).collect();
        let assets = cook_in_memory(&held)?;
        let mut handles = Vec::with_capacity(assets.len());
        let mut meshes = BTreeMap::new();
        for (published, cooked) in &assets {
            let Published { id, version, .. } = *published;
            let kind = cooked.header.kind();
            let dependencies = cooked.header.dependencies();
            if kind == Mesh::KIND {
                let mesh = MeshLoader.load(&cooked.bytes, dependencies)?;
                meshes.insert(id, counted(id, &mesh));
                handles.push(UntypedHandle::new(id, version, mesh));
            } else if kind == Material::KIND {
                let material = MaterialLoader.load(&cooked.bytes, dependencies)?;
                handles.push(UntypedHandle::new(id, version, material));
            } else {
                unreachable!("{}: a field's source cooks to a mesh and a material", published.name);
            }
        }
        let meshes = (0..MESHES)
            .map(|index| {
                let id = AssetId::from_name(&format!("{}.mesh", mesh_stem(index)));
                meshes.remove(&id).expect("each source cooks to its mesh")
            })
            .collect();
        Ok(CookedField { assets, handles, meshes })
    }

    /// Every source of the field cooked by `lactose_cook::cook_in_memory`, the scene source
    /// among them: what a pack of the scene holds, the mesh sources' assets with each region's
    /// baseline and the region layout, each with the cook's name, ID and version, in the
    /// cook's order. For a test that streams the scene's regions and may not name the cook.
    pub fn cook_scene(&self) -> Result<Vec<(Published, CookedAsset)>> {
        let held: BTreeMap<String, Vec<u8>> =
            self.sources()?.into_iter().map(|source| (source.path, source.bytes)).collect();
        cook_in_memory(&held)
    }
}

impl CookedField {
    /// What the cook returned for the field's sources: each asset's name, ID and version
    /// with its cooked bytes, in byte order of the names.
    #[must_use]
    pub fn assets(&self) -> &[(Published, CookedAsset)] {
        &self.assets
    }

    /// Each mesh and material loaded, in [`assets`](Self::assets)' order: what a
    /// `RegionArrival` hands the renderer beside the block.
    #[must_use]
    pub fn handles(&self) -> &[UntypedHandle] {
        &self.handles
    }

    /// The static block of `placements`: the meshes the static ones name, in ascending ID
    /// order, and an instance for each static placement in the placements' order, its
    /// transform `RenderTransform::from_sim` of the placement's and its scale narrowed
    /// once. Moving placements are left out. The block has passed `StaticBlock::validate`.
    /// Fails with `InvalidData` for a placement, moving or not, whose mesh is not below
    /// [`MESHES`](crate::MESHES), and for a block `validate` refuses.
    pub fn block(&self, placements: &[Placement]) -> Result<StaticBlock> {
        for placement in placements {
            self.mesh(placement.mesh)?;
        }
        let fixed: Vec<&Placement> = placements.iter().filter(|p| !p.moving).collect();
        let mut named = BTreeSet::new();
        for placement in &fixed {
            named.insert(self.mesh(placement.mesh)?.id);
        }
        let index: BTreeMap<AssetId, u32> =
            named.iter().zip(0..).map(|(&id, at)| (id, at)).collect();
        let instances = fixed
            .iter()
            .map(|placement| StaticInstance {
                transform: RenderTransform::from_sim(&placement.transform),
                mesh: index[&self.meshes[placement.mesh as usize].id],
                scale: placement.scale.to_f32(),
            })
            .collect();
        let meshes = named.into_iter().map(AssetRef::new).collect();
        let block = StaticBlock { meshes, instances };
        block.validate()?;
        Ok(block)
    }

    /// What `view` draws of `placements`, static and moving alike, each at its transform
    /// with no motion: the survivors of `ViewData::cull` at fraction zero, each placement's
    /// position through `RenderTransform::from_sim` and its scale narrowed once, and the
    /// triangles of the level the cull chose for each. Fails with `InvalidData` for a
    /// placement whose mesh is not below [`MESHES`](crate::MESHES).
    pub fn count(&self, placements: &[Placement], view: &ViewData) -> Result<StationCount> {
        let mut count = StationCount { survivors: 0, triangles: 0 };
        for placement in placements {
            let mesh = self.mesh(placement.mesh)?;
            let position: RenderPosition = RenderTransform::from_sim(&placement.transform).position;
            let place = InstancePlace {
                previous: position,
                current: position,
                scale: placement.scale.to_f32(),
                mesh: placement.mesh,
                flags: InstancePlace::LIVE,
                skin: InstancePlace::NO_SKIN,
            };
            if let Some(level) = view.cull(&place, 0.0, mesh.radius, &mesh.switches) {
                count.survivors += 1;
                count.triangles += mesh.triangles[level as usize];
            }
        }
        Ok(count)
    }

    /// The cooked mesh of the field's mesh `index`.
    fn mesh(&self, index: u32) -> Result<&CookedMesh> {
        self.meshes.get(index as usize).ok_or_else(|| {
            Error::new(
                ErrorKind::InvalidData,
                format!("a placement of mesh {index}, where a field has {MESHES}"),
            )
        })
    }
}

/// What a count reads of `mesh`: its radius, its switches, and each level's triangles, the
/// sum over the clusters of the level's parts.
fn counted(id: AssetId, mesh: &Mesh) -> CookedMesh {
    let mut parts = mesh.parts.iter();
    let mut clusters = mesh.clusters.iter();
    let triangles = mesh
        .levels
        .iter()
        .map(|level| {
            let level_parts = parts.by_ref().take(level.parts as usize);
            let level_clusters: u32 = level_parts.map(|part| part.clusters).sum();
            let level_triangles = clusters.by_ref().take(level_clusters as usize);
            level_triangles.map(|cluster| u64::from(cluster.triangles)).sum()
        })
        .collect();
    let switches = mesh.levels.iter().map(|level| level.switch).collect();
    CookedMesh { id, radius: mesh.radius, switches, triangles }
}
