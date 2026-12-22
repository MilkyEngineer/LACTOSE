//! The client's rig table (`README.md`, "The rigs"): which render skeleton and which render
//! clips pose the characters of a pair of a state machine and a mesh, by the assets' names. No
//! component names a row's render assets, and no region's asset set holds them, so the client
//! asks the store for them itself, once, when the packs are mounted.

use lactose_anim::StateMachine;
use lactose_asset::Store;
use lactose_asset_api::{
    Asset, AssetCatalog, AssetHandle, AssetId, AssetRef, LoadPriority, Readiness,
};
use lactose_core::{Error, ErrorKind, Result};
use lactose_presentation::{RenderRig, RenderRigs};
use lactose_task::Executor;

use crate::run::LOG_TARGET;

/// One character's rig, by its assets' names.
#[derive(Clone, Copy, Debug)]
pub struct CharacterRig {
    /// The state machine its rows' `AnimRig` names.
    pub machine: &'static str,
    /// The mesh its rows' `MeshInstance` names.
    pub mesh: &'static str,
    /// The mesh's render skeleton.
    pub skeleton: &'static str,
    /// The render clip of each state of the machine, by its `StateIndex`, as
    /// `RenderRig::clips` has them.
    pub clips: &'static [&'static str],
}

/// The walker of `tools/scene-gen`.
pub const WALKER: CharacterRig = CharacterRig {
    machine: "characters/walker.state-machine",
    mesh: "characters/walker.mesh",
    skeleton: "characters/walker.render-skeleton",
    clips: &[
        "characters/walker.idle.render-clip",
        "characters/walker.walk.render-clip",
        "characters/walker.wave.render-clip",
    ],
};

/// The rigs of `characters` from the packs mounted in `store`: each skeleton and clip asked for
/// at its newest version and waited for on the calling thread, off the workers, and each pair
/// inserted once.
///
/// # Errors
///
/// `NotFound` for an asset no pack publishes, the loader's for one that does not load, and
/// `RenderRigs::insert`'s, naming the pair, which is also logged.
pub fn load(executor: &Executor, store: &Store, characters: &[CharacterRig]) -> Result<RenderRigs> {
    for rig in characters {
        for name in core::iter::once(&rig.skeleton).chain(rig.clips) {
            store.request_newest(AssetId::from_name(name), LoadPriority(u8::MAX));
        }
    }
    executor.block_on(store.settled());
    let mut rigs = RenderRigs::new();
    for rig in characters {
        let clips = rig.clips.iter().map(|clip| published(store, clip).map(Some));
        let clips = clips.collect::<Result<_>>()?;
        let made = RenderRig { skeleton: published(store, rig.skeleton)?, clips };
        let machine = AssetRef::<StateMachine>::new(AssetId::from_name(rig.machine));
        let mesh = AssetRef::new(AssetId::from_name(rig.mesh));
        rigs.insert(machine, mesh, made).map_err(|error| {
            let pair = format!("the rig of {} and {}: {error}", rig.machine, rig.mesh);
            tracing::error!(target: LOG_TARGET, "{pair}");
            Error::new(error.kind(), pair)
        })?;
    }
    Ok(rigs)
}

/// The asset `name` as the store has published it.
fn published<T: Asset>(store: &Store, name: &str) -> Result<AssetHandle<T>> {
    match store.newest(AssetId::from_name(name)) {
        Readiness::Ready(handle) => handle.downcast::<T>(),
        Readiness::Failed(failure) => Err(failure),
        Readiness::Pending => {
            return Err(Error::new(ErrorKind::NotFound, format!("no pack publishes {name}")));
        }
    }
    .map_err(|failure| Error::new(failure.kind, format!("{name} cannot be loaded: {failure:?}")))
}
