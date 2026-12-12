//! A region's static block, the first part (`README.md`, "The step from a scene source to
//! its regions"): every static placement of the region as an instance, in the scene
//! source's order.

use std::collections::{BTreeMap, BTreeSet};

use lactose_asset_api::{AssetId, AssetRef, CookedAsset};
use lactose_core::Result;
use lactose_ecs::RegionId;
use lactose_present_api::RenderTransform;
use lactose_renderer::{StaticBlock, StaticBlockLoader, StaticInstance};

use super::Region;
use crate::cook::checked;
use crate::gltf::invalid;

/// The name a region's block is published under: `regions/`, the region's ID as sixteen
/// lowercase hexadecimal digits, `.block`, beside its collision's
/// (`lactose_physics_api::collision_name`).
pub(super) fn name(region: RegionId) -> String {
    format!("regions/{:016x}.block", region.0)
}

/// The region's block: its meshes those its static placements name, in ascending ID order,
/// and an instance for each static placement in the source's order, its transform
/// `RenderTransform::from_sim` of the placement's and its scale narrowed once. A region with
/// no static placement has the block with no instance and no mesh. Refused (`InvalidData`)
/// for a static placement of a mesh with bones, and for a block `StaticBlock::validate`
/// refuses.
pub(super) fn cook(region: &Region<'_>) -> Result<Option<(String, CookedAsset)>> {
    let fixed: Vec<_> = region.placements.iter().filter(|(_, p)| p.guid.is_none()).collect();
    let mut named = BTreeSet::new();
    for &&(index, placement) in &fixed {
        let mesh = region.meshes[placement.mesh as usize];
        if mesh.skinned {
            return Err(invalid(format!(
                "placement {index}: a static placement of mesh {}, which has bones",
                placement.mesh
            )));
        }
        named.insert(mesh.id);
    }
    let slot: BTreeMap<AssetId, u32> = named.iter().zip(0..).map(|(&id, at)| (id, at)).collect();
    let instances = fixed
        .iter()
        .map(|&&(_, placement)| StaticInstance {
            transform: RenderTransform::from_sim(&placement.transform),
            mesh: slot[&region.meshes[placement.mesh as usize].id],
            scale: placement.scale.to_f32(),
        })
        .collect();
    let block =
        StaticBlock { meshes: named.iter().copied().map(AssetRef::new).collect(), instances };
    block.validate()?;
    let cooked = checked(StaticBlockLoader, &block, block.encode(), named)?;
    Ok(Some((name(region.id), cooked)))
}
