//! The kinds of asset a client's store loads, by name, and the loaders of [`client_loaders`]
//! with each call timed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lactose_anim::{ClipLoader, SkeletonLoader, StateMachineLoader};
use lactose_app_client::client_loaders;
use lactose_asset::RegionBaselineLoader;
use lactose_asset_api::{Asset, AssetId, AssetKind, ErasedLoader, Loader};
use lactose_bundle::RegionLayoutLoader;
use lactose_core::Result;
use lactose_physics_api::CollisionMeshLoader;
use lactose_presentation::{RenderClipLoader, RenderSkeletonLoader};
use lactose_renderer::{MaterialLoader, MeshLoader, StaticBlockLoader, TextureLoader};
use lactose_terrain::HeightTileLoader;

use crate::support::lock;

/// The kind the store adds a loader for itself.
const BASELINE: &str = "region_baseline";

/// The kinds a client's store loads, by the names their `AssetKind`s are made from.
pub const KINDS: [&str; 13] = [
    "anim::clip",
    "anim::skeleton",
    "anim::state_machine",
    "physics::collision_mesh",
    "presentation::render_clip",
    "presentation::render_skeleton",
    BASELINE,
    "region_layout",
    "render::material",
    "render::mesh",
    "render::static_block",
    "render::texture",
    "terrain::height_tile",
];

/// The name of `kind`, one of [`KINDS`].
pub fn name(kind: AssetKind) -> &'static str {
    KINDS
        .into_iter()
        .find(|name| AssetKind::from_name(name) == kind)
        .unwrap_or_else(|| panic!("a kind the table lacks: {kind:?}"))
}

/// The loader of every kind, by its name, the store's own of a region's baseline among them.
pub fn loaders() -> BTreeMap<&'static str, ErasedLoader> {
    let own = [ErasedLoader::new(RegionBaselineLoader)];
    let loaders: BTreeMap<_, _> = client_loaders()
        .into_iter()
        .chain(own)
        .map(|loader| (name(loader.kind()), loader))
        .collect();
    assert_eq!(loaders.len(), KINDS.len(), "a loader of every kind");
    loaders
}

/// The calls of a kind's loader: how many, and the longest with its cooked bytes.
#[derive(Clone, Copy, Default)]
pub struct Calls {
    pub count: u64,
    pub longest: Duration,
    pub longest_bytes: usize,
}

/// The calls of each kind's loader, by the kind's name.
pub type Loads = Arc<Mutex<BTreeMap<&'static str, Calls>>>;

/// A kind's loader that times each call the store makes, on the worker the store makes it on:
/// the time inside `load`, and nothing before it.
struct Clocked<L> {
    kind: &'static str,
    inner: L,
    loads: Loads,
}

impl<L: Loader> Loader for Clocked<L> {
    type Asset = L::Asset;

    fn load(&self, bytes: &[u8], dependencies: &[AssetId]) -> Result<L::Asset> {
        let start = Instant::now();
        let asset = self.inner.load(bytes, dependencies);
        let took = start.elapsed();
        let mut loads = lock(&self.loads);
        let calls = loads.get_mut(self.kind).expect("every kind has its calls");
        calls.count += 1;
        if took > calls.longest {
            (calls.longest, calls.longest_bytes) = (took, bytes.len());
        }
        asset
    }
}

fn clocked<L: Loader>(loads: &Loads, inner: L) -> ErasedLoader {
    let kind = name(L::Asset::KIND);
    ErasedLoader::new(Clocked { kind, inner, loads: Arc::clone(loads) })
}

/// [`client_loaders`], each one [`Clocked`]. The store adds the baseline's itself, so that
/// one is not timed.
pub fn clocked_loaders() -> (Vec<ErasedLoader>, Loads) {
    let timed = KINDS.into_iter().filter(|&kind| kind != BASELINE);
    let loads: Loads = Arc::new(Mutex::new(timed.map(|kind| (kind, Calls::default())).collect()));
    let collision = CollisionMeshLoader::new(lactose_physics_rapier::mesh_builder());
    let clocked = vec![
        clocked(&loads, ClipLoader),
        clocked(&loads, SkeletonLoader),
        clocked(&loads, StateMachineLoader),
        clocked(&loads, collision),
        clocked(&loads, RenderClipLoader),
        clocked(&loads, RenderSkeletonLoader),
        clocked(&loads, RegionLayoutLoader),
        clocked(&loads, MaterialLoader),
        clocked(&loads, MeshLoader),
        clocked(&loads, StaticBlockLoader),
        clocked(&loads, TextureLoader),
        clocked(&loads, HeightTileLoader),
    ];
    let kinds =
        |loaders: &[ErasedLoader]| loaders.iter().map(ErasedLoader::kind).collect::<BTreeSet<_>>();
    assert_eq!(kinds(&clocked), kinds(&client_loaders()), "the loaders a client registers");
    (clocked, loads)
}
