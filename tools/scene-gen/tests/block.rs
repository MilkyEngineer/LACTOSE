//! A block the builder makes passes `StaticBlock::validate` and holds the static placements in
//! their order (`README.md`, "The builder"); and the builder's time on `field-500k`.

use std::time::Instant;

use lactose_asset_api::AssetId;
use lactose_core::ErrorKind;
use lactose_present_api::RenderTransform;
use lactose_scene_gen::{Field, MESHES, Placement};

/// The block's instances are the static placements in order, each naming its own mesh, and
/// its meshes are those named, ascending by the cook's IDs.
fn check(field: &Field, placements: &[Placement]) -> usize {
    let cooked = field.cook().unwrap();
    let block = cooked.block(placements).expect("the block validates");
    block.validate().unwrap();
    let fixed: Vec<&Placement> = placements.iter().filter(|p| !p.moving).collect();
    assert_eq!(block.instances.len(), fixed.len());
    let ids: Vec<AssetId> = block.meshes.iter().map(|mesh| mesh.id()).collect();
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]), "ascending");
    for (at, (instance, placement)) in block.instances.iter().zip(&fixed).enumerate() {
        assert_eq!(instance.transform, RenderTransform::from_sim(&placement.transform), "{at}");
        assert_eq!(instance.scale.to_bits(), placement.scale.to_f32().to_bits(), "{at}");
        let name = format!("field/mesh-{:02}.mesh", placement.mesh);
        assert_eq!(ids[instance.mesh as usize], AssetId::from_name(&name), "{at}");
    }
    block.meshes.len()
}

#[test]
fn a_block_holds_the_static_placements_in_order_and_validates() {
    let field = Field::field_5k();
    let placements = field.placements().unwrap();
    assert_eq!(check(&field, &placements), MESHES as usize);
    // A few placements name a few meshes, and the block lists those alone.
    let few = &placements[..7];
    let named = check(&field, few);
    assert!((1..=7).contains(&named), "{named}");
    // A block of moving placements alone has no instance and no mesh.
    let moving: Vec<Placement> = placements.iter().filter(|p| p.moving).copied().collect();
    assert_eq!(check(&field, &moving), 0);
}

/// A static placement or a moving one, which the block leaves out, of a mesh the field lacks.
#[test]
fn a_placement_of_a_mesh_the_field_lacks_is_refused() {
    let field = Field::field_5k();
    let cooked = field.cook().unwrap();
    let placements = field.placements().unwrap();
    for moving in [false, true] {
        let at = placements.iter().position(|p| p.moving == moving).unwrap();
        let mut placements = placements.clone();
        placements[at].mesh = MESHES;
        let error = cooked.block(&placements).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData, "moving {moving}: {error}");
        assert!(error.message().contains("mesh 64"), "moving {moving}: {error}");
    }
}

/// The whole field, as `cull`'s tests build it: its placements, its meshes cooked and its
/// block, with each step's time printed (seen with `--no-capture`).
#[test]
fn the_full_field_builds() {
    let field = Field::field_500k();
    let start = Instant::now();
    let placements = field.placements().unwrap();
    let placed = start.elapsed();
    let cooked = field.cook().unwrap();
    let cooked_at = start.elapsed();
    let block = cooked.block(&placements).unwrap();
    let built = start.elapsed();
    assert_eq!(placements.len(), 500_000);
    assert_eq!(block.instances.len(), 450_000);
    assert_eq!(block.meshes.len(), MESHES as usize);
    eprintln!(
        "field-500k: placements {:.3} s, cook {:.3} s, block {:.3} s, total {:.3} s",
        placed.as_secs_f64(),
        (cooked_at - placed).as_secs_f64(),
        (built - cooked_at).as_secs_f64(),
        built.as_secs_f64(),
    );
}
