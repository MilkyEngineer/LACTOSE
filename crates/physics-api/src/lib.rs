//! The physics interface (architecture sections 4 and 16): the components that describe a
//! body, its collider and its joints and the two the write-back writes; the command channel
//! a kernel writes through a `ChannelWriter<PhysicsCommands>` parameter; contact and trigger
//! events; queries over the stepped state; the trait a backend implements; and the snapshot
//! and restore the prediction world rolls back with. `lactose-physics-rapier` is the backend
//! behind it.
//!
//! Foundation tier, inside the determinism boundary. `README.md` is the contract: it
//! states what the signatures cannot, and what a caller and a backend may rely on.
//!
//! # Status
//!
//! Implemented against the naive ECS and tested against a test backend (`tests/common`);
//! the surface is frozen once `lactose-physics-rapier` passes [`conformance`]. A region's
//! collision ([`CollisionMesh`] and what binds it, D174) is built: a world binds the mesh
//! its region's table names, and one whose tables name none has the hashes it had before.
//!
//! # Where to start
//!
//! - A row is a body when it has a [`Transform`] and a [`RigidBody`] or a [`Collider`];
//!   a [`Joint`] is a row of its own. The write-back writes [`Transform`], [`Velocity`]
//!   and [`Teleported`] at the sync point that begins `Stage::Post`.
//! - A kernel moves a body through the [`PhysicsExt`] methods on a
//!   `ChannelWriter<PhysicsCommands>` parameter in `Stage::Input` or `Stage::Simulation`,
//!   or by writing the body's rows; it reads contacts through `Events<ContactEvent>` in
//!   `Stage::Post` and queries through `Res<Physics>` anywhere.
//! - A backend implements [`PhysicsBackend`]; `app` hands it to [`setup`] with the solver
//!   pool built outside the boundary, and adds [`register_systems`] and
//!   [`register_types`].
//! - `lactose-predict` takes [`snapshot`] beside `World::snapshot`, gives it back to
//!   [`restore`] after `World::restore`, and names what it corrected with [`corrected`].
//! - Every value a backend is handed has a `validate` ([`Transform::validate`],
//!   [`Collider::validate`], [`Joint::validate`], [`BodyDesc::validate`], ..) that says
//!   whether every backend accepts it and names the field and [`Rule`] otherwise, as an
//!   [`Invalid`]; a backend applies them and a crate that authors bodies calls them at
//!   load (`README.md`, "Validity").
//! - [`conformance`] is the run a backend passes before this surface is frozen, and
//!   [`conformance::validity`] holds it to the rules above on the rows that run lists.
//! - A region's static collision is one cooked [`CollisionMesh`], the asset
//!   [`collision_asset`] of the region in the region's pinned table. The sync binds it into
//!   the solver under [`collision_key`] while the region is loaded and its table reads it;
//!   no row describes it. The boom reads the same asset through
//!   [`CollisionMesh::cast_sphere`], never through a world.
//!
//! ```no_run
//! use lactose_ecs::WorldKind;
//! use lactose_physics_api::{PhysicsBackend, PhysicsConfig};
//! use lactose_sim::{SimulationBuilder, TypeTable};
//!
//! # fn backend_with_pool() -> Box<dyn PhysicsBackend> { unimplemented!() }
//! # fn main() -> lactose_core::Result<()> {
//! // In `app`: the backend crate builds its solver pool outside the boundary and wraps it.
//! let backend: Box<dyn PhysicsBackend> = backend_with_pool();
//! let config = PhysicsConfig { reserved_workers: 2, ..PhysicsConfig::default() };
//! let mut types = TypeTable::new();
//! lactose_physics_api::register_types(&mut types)?;
//! let simulation = SimulationBuilder::new(WorldKind::Server, types)
//!     .setup(move |world| lactose_physics_api::setup(world, backend, config))
//!     .systems(lactose_physics_api::register_systems)
//!     .build()?;
//! # let _ = simulation;
//! # Ok(()) }
//! ```

#![forbid(unsafe_code)]
#![deny(clippy::modulo_arithmetic)]

mod backend;
mod checkpoint;
mod collision;
mod command;
mod components;
pub mod conformance;
mod density;
mod event;
mod query;
mod service;
mod sync;
mod systems;
mod validity;

pub use backend::{BackendCopy, BodyDesc, BodyState, PhysicsBackend, StepInput, StepOutput};
pub use checkpoint::{SNAPSHOT_NAME, checkpoint, restore_checkpoint};
pub use collision::{
    BoundCollision, BuiltMesh, CollisionMesh, CollisionMeshLoader, CollisionRefusal,
    CollisionStats, MeshBuilder, MeshHit, MeshSource, MeshSurface, MeshVersion, collision_asset,
    collision_key, collision_name,
};
pub use command::{PhysicsCommand, PhysicsCommands, PhysicsExt};
pub use components::{
    BodyHandle, BodyType, Collider, CollisionGroups, Joint, JointHandle, JointKind, RigidBody,
    Shape, ShapeKind, Teleported, Transform, Velocity, locked_axes,
};
pub use density::{
    DENSITY_EDGE, DENSITY_LIMIT, DensityCount, REGION_COLLISION_BYTES, density_count,
};
pub use event::{ContactEvent, ContactPhase, TriggerEvent};
pub use query::{QueryFilter, Ray, RayHit, ShapeHit};
pub use service::{
    Physics, PhysicsConfig, PhysicsSnapshot, corrected, register_types, restore, setup, snapshot,
};
pub use systems::{register_systems, sets};
pub use validity::{Invalid, Rule, UNIT_TOLERANCE};

/// What the contract promises at the type level, pinned so the implementation cannot lose
/// it without a compile error: kernels on every worker read `Physics` at once; a snapshot,
/// a command and the step's lists cross threads; the events and the channel are what the
/// ECS requires of them; a refusal is a plain error value a backend may return and a
/// loader may wrap; and no layout depends on the scalar's width (architecture section
/// 16): each component is its scalars, then a tail that is a multiple of eight bytes, so
/// the sizes below hold for a four-byte scalar as for an eight-byte one.
const _: () = {
    use lactose_ecs::{CommandChannel, Event};
    use lactose_math::Scalar;
    use lactose_reflect::Component;

    const fn send_sync<T: Send + Sync>() {}
    const fn event<E: Event>() {}
    const fn channel<C: CommandChannel>() {}
    const fn component<T: Component>() {}
    const fn error<E: std::error::Error + Copy + Send + Sync + 'static>() {}

    send_sync::<Physics>();
    // Only these two: holding the backend's copy (D143), a snapshot is neither `UnwindSafe`
    // nor `RefUnwindSafe`, since Rapier's shapes and workspaces are trait objects that are not.
    send_sync::<PhysicsSnapshot>();
    send_sync::<PhysicsCommand>();
    send_sync::<StepOutput>();
    send_sync::<Box<dyn PhysicsBackend>>();
    send_sync::<Box<dyn BackendCopy>>();
    send_sync::<conformance::ConformanceReport>();
    error::<Invalid>();

    event::<ContactEvent>();
    event::<TriggerEvent>();
    channel::<PhysicsCommands>();

    component::<Transform>();
    component::<Velocity>();
    component::<Teleported>();
    component::<RigidBody>();
    component::<Collider>();
    component::<Joint>();
    component::<BodyHandle>();
    component::<JointHandle>();

    const S: usize = Scalar::BYTES;
    assert!(size_of::<Transform>() == 7 * S);
    assert!(size_of::<Velocity>() == 6 * S);
    assert!(size_of::<Teleported>() == 4);
    assert!(size_of::<RigidBody>() == 4 * S + 8);
    assert!(size_of::<Shape>() == 4 * S + 8);
    assert!(size_of::<CollisionGroups>() == 8);
    assert!(size_of::<Collider>() == 15 * S + 24);
    assert!(size_of::<Joint>() == 11 * S + 40);
    assert!(size_of::<BodyHandle>() == 8);
    assert!(size_of::<JointHandle>() == 8);
};

/// What the contract promises of a region's collision at the type level (D174). The asset
/// and the structure a backend built are shared between threads: the store's workers that
/// load and drop them, each solver's threads, the kernels that query a world, and the
/// presentation schedule's boom. The kind is one a world reads through its pinned table and
/// its loader is one a store takes. The three functions that name a region's collision are
/// constants of the region. A `Collider` row's shape is one of the three primitives and
/// holds no mesh: the sizes above are unchanged, and no value of `ShapeKind` names one.
const _: () = {
    use std::sync::Arc;

    use lactose_asset_api::{AssetRef, Loader, SimulationAsset};
    use lactose_core::StableKey;
    use lactose_ecs::RegionId;

    const fn send_sync<T: Send + Sync + ?Sized>() {}
    const fn simulation_asset<T: SimulationAsset>() {}
    const fn loader<L: Loader>() {}
    const fn plain<T: Copy + Send + Sync + 'static>() {}

    send_sync::<CollisionMesh>();
    send_sync::<dyn BuiltMesh>();
    send_sync::<Arc<dyn BuiltMesh>>();
    send_sync::<dyn MeshBuilder>();
    send_sync::<CollisionMeshLoader>();
    send_sync::<MeshSource>();
    send_sync::<conformance::CollisionReport>();
    simulation_asset::<CollisionMesh>();
    loader::<CollisionMeshLoader>();

    plain::<MeshSurface>();
    plain::<MeshHit>();
    plain::<MeshVersion>();
    plain::<BoundCollision>();
    plain::<CollisionRefusal>();
    plain::<CollisionStats>();

    const _: AssetRef<CollisionMesh> = collision_asset(RegionId(1));
    const _: StableKey = collision_key(RegionId(1));
    assert!(MeshVersion::ENCODED_LEN == 16);

    // No mesh among a row's shapes: a fourth variant fails here, and with it the reader
    // learns what registering one would change (`README.md`, "Not in this crate yet").
    const fn primitive(kind: ShapeKind) -> u8 {
        match kind {
            ShapeKind::Sphere => 0,
            ShapeKind::Capsule => 1,
            ShapeKind::Cuboid => 2,
        }
    }
    assert!(primitive(ShapeKind::Cuboid) == 2);
};
