//! The scene sources cook to their regions (`README.md`, "The scene source"): each region's
//! cooked block is byte for byte `StaticBlock::encode` of the block the builder makes of the
//! region's placements, each region's sets cover its residents and every mover but the
//! migrant, and the migrant's mesh is named by no region.

use std::collections::{BTreeMap, BTreeSet};

use lactose_asset::RegionBaseline;
use lactose_asset_api::{AssetId, CookedAsset};
use lactose_bundle::{Baseline, LayoutEntry, RegionLayout};
use lactose_cook::cook_in_memory;
use lactose_math::Scalar;
use lactose_physics_api::Transform;
use lactose_reflect::Reflect;
use lactose_renderer::StaticBlock;
use lactose_scene_gen::{Field, MESHES, Placement};

/// A scene cooked whole, in memory, and what the cook made of it.
struct Cooked {
    field: Field,
    placements: Vec<Placement>,
    /// Each asset by its name.
    assets: BTreeMap<String, CookedAsset>,
    layout: RegionLayout,
}

impl Cooked {
    fn of(field: Field) -> Self {
        let held = field.sources().unwrap().into_iter().map(|s| (s.path, s.bytes)).collect();
        let cooked = cook_in_memory(&held).expect("the scene's sources cook");
        let assets: BTreeMap<String, CookedAsset> =
            cooked.into_iter().map(|(published, asset)| (published.name, asset)).collect();
        let layout = RegionLayout::decode(&assets[RegionLayout::NAME].bytes).unwrap();
        let placements = field.placements().unwrap();
        Self { field, placements, assets, layout }
    }

    fn cell(&self, placement: &Placement) -> [i32; 2] {
        cell(self.field.region, placement)
    }

    /// The placements of each cell, in the placements' order.
    fn regions(&self) -> BTreeMap<[i32; 2], Vec<Placement>> {
        let mut regions: BTreeMap<[i32; 2], Vec<Placement>> = BTreeMap::new();
        for placement in &self.placements {
            regions.entry(self.cell(placement)).or_default().push(*placement);
        }
        regions
    }

    fn entry(&self, cell: [i32; 2]) -> &LayoutEntry {
        let entries = self.layout.entries().iter();
        let mut at = entries.filter(|entry| [entry.x, entry.y] == cell);
        at.next().unwrap_or_else(|| panic!("no region at {cell:?}"))
    }

    fn baseline(&self, entry: &LayoutEntry) -> Baseline {
        let name = RegionBaseline::name(entry.baseline);
        let baseline = Baseline::decode(&self.assets[&name].bytes).unwrap();
        assert_eq!(baseline.content_hash(), entry.baseline);
        baseline
    }

    fn block(&self, entry: &LayoutEntry) -> &CookedAsset {
        &self.assets[&format!("regions/{:016x}.block", entry.region)]
    }
}

/// The region cell of `placement` in regions of `side`, by the cook's rule
/// (`tools/cook/README.md`), written here from its statement.
fn cell(side: Scalar, placement: &Placement) -> [i32; 2] {
    let axis = |value: Scalar| (value.to_f64() / side.to_f64()).floor() as i32;
    let translation = placement.transform.translation;
    [axis(translation.x), axis(translation.z)]
}

fn mesh(index: u32) -> AssetId {
    AssetId::from_name(&format!("field/mesh-{index:02}.mesh"))
}

/// Each region's cooked block equals `StaticBlock::encode` of the builder's block of the
/// region's placements, byte for byte, and its baseline holds a row for each of its moving
/// placements, whose transform holds the placement's bits; every occupied cell is a region of
/// the layout, and no other is.
fn blocks_equal_the_builders(field: Field) -> usize {
    let builder = field.cook().unwrap();
    let cooked = Cooked::of(field);
    let regions = cooked.regions();
    assert_eq!(cooked.layout.entries().len(), regions.len(), "a region at each occupied cell");
    for (&cell, placements) in &regions {
        let entry = cooked.entry(cell);
        let block = builder.block(placements).unwrap();
        let bytes = &cooked.block(entry).bytes;
        assert!(*bytes == block.encode(), "the block of the region at {cell:?}");
        assert_eq!(StaticBlock::decode(bytes).unwrap(), block, "{cell:?}");
        let baseline = cooked.baseline(entry);
        // The rows are in the baseline's order, by ID, so the transforms compare as sorted
        // byte strings.
        let mut rows: Vec<&[u8]> = (baseline.archetypes().iter())
            .flat_map(|archetype| {
                let column = archetype.column(Transform::KEY).expect("a row's transform");
                column.bytes.chunks_exact(column.element_size as usize)
            })
            .collect();
        let mut expected: Vec<&[u8]> = (placements.iter())
            .filter(|p| p.moving)
            .map(|p| bytemuck::bytes_of(&p.transform))
            .collect();
        rows.sort_unstable();
        expected.sort_unstable();
        assert_eq!(rows, expected, "{cell:?}: a row's transform holds its placement's bits");
    }
    regions.len()
}

#[test]
fn each_region_of_field_500k_cooks_to_the_builders_block() {
    assert_eq!(blocks_equal_the_builders(Field::field_500k()), 144);
}

#[test]
fn each_region_of_the_streaming_scene_cooks_to_the_builders_block() {
    assert_eq!(blocks_equal_the_builders(Field::streaming()), 64);
}

/// Each region's asset set names its block and its residents' meshes, and its spawnable set
/// every other mover's mesh but the migrant's, so the two sets hold every mover's mesh but the
/// migrant's; the migrant's mesh, the last, is named by no region but its home, in its sets
/// or its block, so the migrant widens its destination's set.
fn the_sets_cover_every_mover_but_the_migrant(field: Field) {
    let migrant = field.migrant;
    let cooked = Cooked::of(field);
    let movers: BTreeSet<AssetId> = (cooked.placements.iter().enumerate())
        .filter(|&(index, p)| p.moving && migrant != Some(index as u32))
        .map(|(_, p)| mesh(p.mesh))
        .collect();
    for (&cell, placements) in &cooked.regions() {
        let entry = cooked.entry(cell);
        let baseline = cooked.baseline(entry);
        let block = AssetId::from_name(&format!("regions/{:016x}.block", entry.region));
        let residents = placements.iter().filter(|p| p.moving).map(|p| mesh(p.mesh));
        let expected: BTreeSet<AssetId> = residents.chain([block]).collect();
        assert!(baseline.assets().iter().eq(expected.iter().copied()), "{cell:?}: the asset set");
        let spawnable = movers.difference(&expected).copied();
        assert!(baseline.spawnable().iter().eq(spawnable), "{cell:?}: the spawnable set");
        if migrant.is_some() {
            let last = mesh(MESHES - 1);
            let block = StaticBlock::decode(&cooked.block(entry).bytes).unwrap();
            let named = baseline.assets().contains(last) || baseline.spawnable().contains(last);
            let drawn = block.meshes.iter().any(|mesh| mesh.id() == last);
            let home = migrant.map(|at| cooked.cell(&cooked.placements[at as usize]));
            assert_eq!(named, home == Some(cell), "{cell:?}: only the migrant's home names it");
            assert!(!drawn, "{cell:?}: no block draws the migrant's mesh");
        }
    }
    if let Some(migrant) = migrant {
        let placement = cooked.placements[migrant as usize];
        assert!(placement.moving);
        assert_eq!(placement.mesh, MESHES - 1);
        let others = cooked.placements.iter().enumerate().filter(|&(at, _)| at != migrant as usize);
        assert!(others.into_iter().all(|(_, p)| p.mesh != MESHES - 1), "the migrant's mesh alone");
        let [x, y] = cooked.cell(&placement);
        let destination = cooked.baseline(cooked.entry([x + 1, y]));
        assert!(!destination.assets().contains(mesh(MESHES - 1)));
        assert!(!destination.spawnable().contains(mesh(MESHES - 1)));
    }
}

#[test]
fn each_region_of_field_500k_covers_every_mover() {
    the_sets_cover_every_mover_but_the_migrant(Field::field_500k());
}

#[test]
fn the_streaming_scene_has_one_migrant_its_destination_does_not_name() {
    let field = Field::streaming();
    assert_eq!(field.migrant, Some(9));
    let placement = field.placements().unwrap()[9];
    assert_eq!(cell(field.region, &placement), [-3, -4], "the migrant's home, as README.md says");
    the_sets_cover_every_mover_but_the_migrant(field);
}

/// Two cooks of one scene source give equal bytes: every asset, by name.
#[test]
fn two_cooks_of_a_scene_source_are_equal() {
    let [first, second] = [0; 2].map(|_| Cooked::of(Field::streaming()).assets);
    assert!(first.len() > 2 * MESHES as usize);
    assert!(first == second, "two cooks differ");
}
