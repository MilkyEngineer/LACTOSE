//! A cooked field's world as the measurements that stream it share it (`memory-m3`, `io-pool`):
//! its cook and its pack, a scene with room for all of it, the player's walk over its regions
//! and the regions a world should hold for where the player stands.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use lactose_app::{Finished, PresentReport, PresentSide};
use lactose_app_client::{ClientScene, INSTANCES};
use lactose_asset::{PackBuilder, Storage};
use lactose_asset_api::{AssetId, CookedAsset};
use lactose_core::Result;
use lactose_ecs::{RegionId, World};
use lactose_renderer::{Pipeline, SceneDesc};
use lactose_scene_gen::Field;
use lactose_sim::StreamingAnchor;

/// A region's cell in the atlas, (x, z).
pub type At = (i32, i32);

/// Every asset of `field`, cooked in memory from its sources.
pub fn cook_field(field: &Field) -> BTreeMap<AssetId, CookedAsset> {
    let sources = field.sources().expect("the field's sources");
    let sources = sources.into_iter().map(|source| (source.path, source.bytes)).collect();
    let cooked = lactose_cook::cook_in_memory(&sources).expect("the field cooks");
    cooked.into_iter().map(|(at, asset)| (at.id, asset)).collect()
}

/// Writes a raw pack of `assets` at `path`, and returns its bytes.
pub fn write_pack<'a>(
    path: &Path,
    assets: impl Iterator<Item = (&'a AssetId, &'a CookedAsset)>,
) -> usize {
    let mut pack = PackBuilder::new();
    for (id, asset) in assets {
        pack.add(*id, asset, Storage::Raw).expect("an asset once");
    }
    let bytes = pack.finish().expect("a pack");
    std::fs::write(path, &bytes).expect("the pack is written");
    bytes.len()
}

/// A field's scene, generous: every static instance of the whole field and every moving one
/// has a slot, and each other pool holds the field's 64 meshes, their materials and what its
/// frames draw several times over, so that nothing is refused and no peak is a capacity's.
/// The terrain is the client's own; no field has any.
pub fn generous(field: &Field) -> ClientScene<'static> {
    let mut triangles = [0; Pipeline::COUNT];
    // The pipelines without a skin, which are a field's.
    triangles[..Pipeline::SKINNED as usize].fill(1 << 19);
    ClientScene {
        instances: field.moving + INSTANCES,
        capacities: SceneDesc {
            static_instances: field.instances - field.moving,
            mesh_records: 1 << 10,
            clusters: 1 << 14,
            vertices: 1 << 20,
            index_bytes: 1 << 22,
            skin_vertices: 0,
            materials: 1 << 8,
            entries: 1 << 17,
            triangles,
            skinned_vertices: 0,
            palette_bones: 0,
            ..ClientScene::PACKS.capacities
        },
        ..ClientScene::PACKS
    }
}

/// The closed square of sixteen region borders a player who joined in (-2, -2) walks, every
/// ring of it inside `field-500k`: the cell after each border.
pub fn square() -> impl Iterator<Item = At> {
    (-1..=2)
        .map(|x| (x, -2))
        .chain((-1..=2).map(|z| (2, z)))
        .chain((-2..=1).rev().map(|x| (x, 2)))
        .chain((-2..=1).rev().map(|z| (-2, z)))
}

/// Moves the player's row from region `from` into `into` between two steps, as a system's
/// command would at the step's apply.
pub fn move_player(world: &mut World, from: RegionId, into: RegionId) {
    let mut anchors =
        world.entities_in(from).filter(|&key| world.get::<StreamingAnchor>(key).is_some());
    let player = anchors.next().expect("the player's row in its region");
    assert!(anchors.next().is_none(), "one anchor");
    drop(anchors);
    world.move_to_region(player, into).unwrap();
}

/// The regions the world should hold for where the player stands, counted by the test and not
/// read from the driver: those within two cells of the player, those held before within three,
/// and the pinned one (`WorldConfig::shown`'s radii).
pub struct Expected {
    pub cells: BTreeMap<RegionId, At>,
    pinned: RegionId,
    pub loaded: BTreeSet<RegionId>,
    /// Every region loaded at some time.
    pub ever: BTreeSet<RegionId>,
    /// Loads, and of them those of a region held before.
    pub admissions: u64,
    pub again: u64,
    pub releases: u64,
    /// The admissions of a region whose set widened or whose table moved.
    #[allow(dead_code, reason = "`memory` alone widens a region")]
    pub readmitted: u64,
}

impl Expected {
    pub fn new(cells: BTreeMap<RegionId, At>, pinned: RegionId) -> Self {
        let held = BTreeSet::from([pinned]);
        let (loaded, ever) = (held.clone(), held);
        Self { cells, pinned, loaded, ever, admissions: 1, again: 0, releases: 0, readmitted: 0 }
    }

    /// The player stands at `at`.
    pub fn stand(&mut self, at: At) {
        let within = |region: &RegionId, cells: i32| {
            let (x, z) = self.cells[region];
            (x - at.0).abs().max((z - at.1).abs()) <= cells
        };
        let mut loaded: BTreeSet<_> =
            self.cells.keys().copied().filter(|region| within(region, 2)).collect();
        loaded.extend(self.loaded.iter().copied().filter(|region| within(region, 3)));
        loaded.insert(self.pinned);
        self.releases += self.loaded.difference(&loaded).count() as u64;
        for region in loaded.difference(&self.loaded) {
            self.admissions += 1;
            self.again += u64::from(!self.ever.insert(*region));
        }
        self.loaded = loaded;
    }

    /// The regions loaded once and let go: the session keeps the records of each.
    #[allow(dead_code, reason = "`memory` alone reads what a session keeps")]
    pub fn let_go(&self) -> usize {
        self.ever.len() - self.loaded.len()
    }

    pub fn region(&self, at: At) -> RegionId {
        let mut here = self.cells.iter().filter(|&(_, &cell)| cell == at);
        *here.next().expect("a region at the cell").0
    }
}

/// The present side of a run with no window: it reads no target and shows none.
pub struct Unshown;

impl PresentSide for Unshown {
    fn present(&mut self, _finished: Finished) -> Result<PresentReport> {
        Ok(PresentReport { read: None, shown: false, waiting: None })
    }

    fn close(&mut self) {}
}
