//! The physics backend over Rapier (`rapier3d-f64`, patched: `vendor/README.md`).
//!
//! Two public items. [`backend`] takes the solver pool `app` builds and returns the
//! [`PhysicsBackend`] the `physics-api` sync drives. [`mesh_builder`] returns the builder
//! `physics-api`'s `CollisionMeshLoader` turns a region's cooked collision into this
//! backend's structure with (D174), which the backend binds. Everything the trait's
//! documentation and `crates/physics-api/README.md` state of a backend holds here; what this
//! crate adds (where the mass comes from, how keys reach Rapier, the snapshot bytes) is in
//! `README.md`.
//!
//! Every call records into a bookkeeping keyed by `StableKey`, and the next step applies it
//! to the solver in ascending key order before it steps, so the solver's state, and with it
//! every step and snapshot byte, does not depend on the order of the body calls between two
//! steps. A region's collision is bound and unbound at its call, which the sync makes in
//! ascending region order (`README.md`, "A region's collision"). The state does depend on
//! the row history (every create, remove, write and command, in order): a body's results
//! depend on every body the world holds or held, far-away awake bodies that touch only each
//! other included, and bit equality holds only between worlds whose row histories are
//! identical.

#![forbid(unsafe_code)]
#![deny(clippy::modulo_arithmetic)]

mod backend;
mod book;
mod collision;
mod convert;
#[cfg(test)]
mod cost;
#[cfg(test)]
mod density;
mod mesh;
#[cfg(test)]
mod pairs;
#[cfg(test)]
mod parallel;
mod query;
mod snapshot;

use std::sync::Arc;

use lactose_core::ThreadClass;
use lactose_physics_api::{MeshBuilder, PhysicsBackend};

/// The backend, stepping on `pool`. Each of the pool's threads enters
/// [`ThreadClass::PhysicsSolver`], which sets its floating-point state, again here, for a
/// pool built without `app`'s start handler; a thread the operating system refuses the
/// scheduling class is logged and runs at its default priority. Rapier's parallel work runs
/// on the pool and on nothing else, and a step can wait for every thread of it: the pool is
/// the backend's alone, no job on it may block outside rayon, and it must not be built with
/// `use_current_thread`.
#[must_use]
pub fn backend(pool: rayon::ThreadPool) -> Box<dyn PhysicsBackend> {
    pool.broadcast(|context| {
        if let Err(error) = ThreadClass::PhysicsSolver.enter() {
            tracing::warn!(
                target: backend::BACKEND_TARGET,
                thread = context.index(),
                %error,
                "a solver thread runs without its scheduling class",
            );
        }
    });
    Box::new(backend::Rapier::new(Arc::new(pool)))
}

/// The builder of this backend's collision meshes: what `app` hands
/// `lactose_physics_api::CollisionMeshLoader::new` and registers the loader of with the
/// store, in every binary that steps a world or runs the boom. One builder serves every
/// world of the process, so a mesh is built once and each solver binds the same structure.
///
/// The structure it builds is the only one [`backend`]'s worlds bind; they refuse another
/// builder's with `InvalidData`. It takes no pool and starts no thread: a build runs on the
/// thread that calls the loader, a store's background worker, whose floating-point state
/// `ThreadClass::enter` set (D174; `README.md`, "A region's collision", states the
/// structure and its hash).
#[must_use]
pub fn mesh_builder() -> Box<dyn MeshBuilder> {
    Box::new(mesh::Builder)
}

/// What the contract promises of the builder at the type level (D174): it is shared with
/// the store's workers, and the loader made of it is one a store takes.
const _: () = {
    const fn send_sync<T: Send + Sync + 'static>() {}
    send_sync::<mesh::Builder>();
};
