//! The trait a backend implements (architecture section 16): bodies, colliders and joints
//! keyed by `StableKey`, the step, snapshot and restore as bytes and as a copy, and the
//! queries. The backend never sees the world: the sync tells it what rows became, and the
//! step hands it the tick's commands and takes back what moved and what touched.

use std::any::Any;
use std::sync::Arc;

use lactose_core::{Error, ErrorKind, Result, StableKey, Tick};
use lactose_math::{Scalar, Vec3};

use crate::collision::{BuiltMesh, MeshSurface, MeshVersion};
use crate::command::PhysicsCommand;
use crate::components::{
    BodyHandle, Collider, Joint, JointHandle, RigidBody, Shape, Transform, Velocity,
};
use crate::event::{ContactEvent, TriggerEvent};
use crate::query::{QueryFilter, Ray, RayHit, ShapeHit};

/// What the sync gives the backend when a row becomes a body: the rows as they are at
/// that physics sync point. At least one of `body` and `collider` is `Some`.
#[derive(Clone, Copy, Debug)]
pub struct BodyDesc<'a> {
    /// The effective body, or `None` for a fixed collider. The row's `RigidBody` as the
    /// backend is to treat it: in a `Prediction` world a row without `ClaimedBy` is a proxy
    /// (architecture section 9.4), and the sync hands it with `body_type = Kinematic` unless
    /// the row says `Fixed`, here and in every later `set_body`; the backend holds no
    /// world-kind rule.
    pub body: Option<RigidBody>,
    /// The collider, or `None` for a body with no collider.
    pub collider: Option<&'a Collider>,
    /// Where it is.
    pub transform: &'a Transform,
    /// How it moves, or `None` for at rest. The row's, which a kinematic body's sweep
    /// replaces ([`PhysicsBackend::step`]).
    pub velocity: Option<&'a Velocity>,
    /// Whether its region is not `Simulated`, which makes it a fixed collider until
    /// [`PhysicsBackend::set_frozen`] says otherwise (architecture section 9.7).
    pub frozen: bool,
}

/// What one step is given.
#[derive(Clone, Copy, Debug)]
pub struct StepInput<'a> {
    /// The tick being simulated.
    pub tick: Tick,
    /// The fixed delta in seconds, `TickDelta`.
    pub dt: Scalar,
    /// The world's gravity, from [`PhysicsConfig`](crate::PhysicsConfig).
    pub gravity: Vec3,
    /// Every command the sync took this tick, in command order, keys resolved: a plain
    /// slice, so a backend's own test steps it without a world.
    pub commands: &'a [PhysicsCommand],
}

/// One body the step moved.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BodyState {
    /// The body.
    pub key: StableKey,
    /// Where it is after the step.
    pub transform: Transform,
    /// How it moves after the step.
    pub velocity: Velocity,
    /// Whether the body was placed without a sweep during this step (a `Teleport` command,
    /// or a `set_transform` on a dynamic or fixed body before it): the write-back writes
    /// the tick into [`Teleported`](crate::Teleported), the no-interpolate flag of
    /// architecture section 5.3.
    pub teleported: bool,
}

/// What one step reports: filled by [`PhysicsBackend::step`] into vectors the step system
/// keeps and clears between ticks, so a steady state allocates nothing.
#[derive(Default, Debug)]
pub struct StepOutput {
    /// Every body whose transform or velocity the step changed or that it placed: every
    /// awake dynamic body, every kinematic body that was moved, that stopped, that was made
    /// kinematic or whose row gave it a velocity ([`PhysicsBackend::step`]), every body
    /// teleported, and nothing sleeping or fixed. Any order, each key at most once; the
    /// write-back sorts by key before it writes.
    pub bodies: Vec<BodyState>,
    /// Every contact that started or stopped, for pairs with events enabled on either
    /// side, and every impact for a target with events enabled on its own side, once per
    /// (`target`, `other`, `phase`) at most. Any order; the step system sorts before it
    /// emits.
    pub contacts: Vec<ContactEvent>,
    /// Every sensor overlap that started or stopped, for pairs with events enabled, once
    /// per (`target`, `other`, `phase`) at most. Any order.
    pub triggers: Vec<TriggerEvent>,
}

impl StepOutput {
    /// Empties every list, keeping their capacity.
    pub fn clear(&mut self) {
        self.bodies.clear();
        self.contacts.clear();
        self.triggers.clear();
    }
}

/// A copy of a backend's world, taken by [`PhysicsBackend::copy`] and put back by
/// [`PhysicsBackend::restore_copy`]: what a prediction slot holds (D143). The backend
/// that took it recognises it by upcasting to `&dyn Any` and downcasting, so only that
/// backend type restores it.
pub trait BackendCopy: Any + Send + Sync {
    /// Appends the bytes [`PhysicsBackend::snapshot`] would have written of the world this
    /// copy was taken of, without the backend. The copy was refused when taken if the
    /// backend's write would refuse its world, so this cannot fail; it panics on a broken
    /// invariant (an encoder the build gets wrong), and panics abort.
    fn encode(&self, out: &mut Vec<u8>);
}

/// The copy of a backend with nothing cheaper: its bytes.
struct SnapshotBytes(Vec<u8>);

impl BackendCopy for SnapshotBytes {
    fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.0);
    }
}

/// A physics backend: what `lactose-physics-rapier` implements and `app` hands to
/// [`setup`](crate::setup) with the solver pool built outside the boundary.
///
/// # What the backend is told, and when
///
/// Every call is made by this crate from the systems it registers, in one fixed order per
/// tick (`README.md`, "The tick"): at the physics sync point the sync applies region mode
/// changes, the structural log and the rows that changed, body by body in log order and
/// then key order, and takes the commands; then the step applies the commands and steps;
/// at the sync point that begins `Stage::Post` the write-back writes what moved. Keys are
/// origin `StableKey`s; the backend keeps its own key-to-handle map, which its snapshot
/// bytes include, and the handles it returns are what the sync writes into the derived
/// [`BodyHandle`] and [`JointHandle`] rows.
///
/// # Validation
///
/// The backend validates every [`Transform`], [`Velocity`], [`RigidBody`], [`Shape`],
/// [`Collider`], [`Joint`], [`BodyDesc`] and [`PhysicsCommand`](crate::PhysicsCommand) it
/// is given by this crate's predicates and adds no rule of its own on them (`README.md`,
/// "Validity"; D135): [`BodyDesc::validate`] at `create_body`, [`Joint::validate`] at
/// `create_joint`, the value's own `validate` at every `set_*`, and
/// [`PhysicsCommand::validate`](crate::PhysicsCommand::validate) on each command of a step.
/// A refused value is logged at target `physics` and the call does nothing: `create_body`
/// and `create_joint` return the [`Invalid`](crate::Invalid) as an `InvalidData` error
/// whose message is the `Invalid`'s, and the sync retries the row when it changes; a
/// `set_*` is ignored; a command is dropped and the step goes on with the next one.
///
/// Three rules on what the predicates do not see, every backend applies alike:
///
/// - `create_joint` refuses a joint whose two ends are one key first, before it reads the
///   value, with `InvalidData` and the message `a joint between a body and itself`.
/// - `step` does nothing, and reports nothing, unless `dt` is finite and above zero and
///   `gravity` is finite.
/// - A query answers nothing (`None`, or no key appended) unless a ray's `origin` is
///   finite, the direction normalises ([`Vec3::try_normalize`]), `max_distance` is finite
///   and not negative, and a probe's shape and pose pass [`Shape::validate`] and
///   [`Transform::validate`]. A query's direction is unit by contract: one
///   `try_normalize` refuses answers nothing, and any other non-unit direction is the
///   caller's error, with an unspecified answer.
///
/// A backend therefore never aborts the process on a row's bytes.
/// [`conformance::validity`](crate::conformance::validity) holds a backend to these rules
/// on the rows it runs, which its documentation lists; it cannot hold one on every value.
///
/// # A region's collision
///
/// Beside the bodies the rows describe, the sync binds each loaded region's static
/// collision, a cooked [`CollisionMesh`](crate::CollisionMesh), through
/// [`bind_collision`](Self::bind_collision) and takes it out through
/// [`unbind_collision`](Self::unbind_collision) (`README.md`, "A region's collision";
/// D174). A bound collision is a fixed collider at the origin, unrotated, that no row
/// describes: no method that names a body is called for its key, it is never frozen or
/// thawed, never moved, never reported among a [`StepOutput`]'s bodies, and never the
/// target of an event. It is among the colliders a body touches and a query answers, under
/// its key. The backend holds the structure it is handed by a clone of the `Arc`, never by
/// a copy of the mesh, and so does every [`copy`](Self::copy) of its world. Both methods
/// are provided: a backend that binds no mesh implements neither, the bind is refused, and
/// the sync records the refusal.
///
/// # Equal values
///
/// Every `set_*` method compares with what the body holds and does nothing when equal:
/// a full diff after a stale cursor pushes every row, and an equal value must not wake a
/// body, bump the solver's active-set epoch or rebuild its graph (Rapier's `get_mut`
/// does; compare first). A differing value wakes the body.
///
/// # Determinism (architecture sections 1, 2 and 8.2)
///
/// The backend is inside the determinism boundary. For one sequence of calls with equal
/// arguments it produces equal [`StepOutput`]s (as sets: the order of each list is free),
/// equal query answers and equal [`snapshot`](Self::snapshot) bytes under any thread count
/// of its solver pool and whatever ran before on those threads, and identical on x86-64
/// and aarch64: the obligation is section 2's. The verification items name the two known
/// gaps of the pinned Rapier (platform-libm `sin_cos` on limited joints, the sign of zero
/// in SIMD min/max): the first is patched (D123); the second showed no difference in the
/// scenes SOUR's architecture mode records across the three CI platforms, which is
/// evidence, not a proof (`docs/verification.md`). It reads no clock, no thread or
/// worker identity and no thread-local state; its pool's threads enter
/// `lactose_core::ThreadClass::PhysicsSolver` at start, which sets their floating-point
/// state; solver threads number the frame worker count minus the reservation, at least
/// one. `step` returns with the calling thread's floating-point control state as it found
/// it; `lactose-physics-api` asserts this in debug builds. Every number it computes goes
/// through its pinned math crates, and what reaches a row or an event is converted to
/// [`Scalar`] exactly. A method called for a key it does not hold does nothing and logs at
/// target `physics`; it never panics on a key.
pub trait PhysicsBackend: Send + Sync + 'static {
    /// Creates the body or fixed collider for `key` from `desc`. The sync calls it once per
    /// row that becomes a body, never for a key it already holds.
    fn create_body(&mut self, key: StableKey, desc: &BodyDesc<'_>) -> Result<BodyHandle>;

    /// Removes the body of `key`, and with it every joint attached to it; the sync removes
    /// those joints' handles and keeps the joints waiting.
    fn remove_body(&mut self, key: StableKey);

    /// Replaces the body's effective [`RigidBody`]: `Some` with the new value (a type
    /// change included: a ragdoll going limp, or a prediction-world row claimed or
    /// released, which the sync hands as kinematic while unclaimed, unless it is `Fixed`, and
    /// as the row's type while claimed), `None` when the row lost the component and the entity
    /// is a fixed collider now. The handle stays. The next step reports a body this makes
    /// kinematic, unless it is frozen ([`step`](Self::step)).
    fn set_body(&mut self, key: StableKey, body: Option<&RigidBody>);

    /// Replaces the body's [`Collider`] likewise; `None` when the row lost the component.
    fn set_collider(&mut self, key: StableKey, collider: Option<&Collider>);

    /// A [`Transform`] row write: places a dynamic or fixed body there with no sweep (the
    /// next [`BodyState`] of the body reports `teleported`), and sets where a kinematic
    /// body sweeps to during the next step.
    fn set_transform(&mut self, key: StableKey, transform: &Transform);

    /// A [`Velocity`] row write. Ignored for a kinematic body, whose velocity the sweep
    /// gives, but for the row's velocity after a thaw ([`step`](Self::step)).
    fn set_velocity(&mut self, key: StableKey, velocity: &Velocity);

    /// Makes the body a fixed collider at its current pose, or makes it its declared type
    /// again, keeping its velocity (the sync restores the row's velocity afterwards).
    fn set_frozen(&mut self, key: StableKey, frozen: bool);

    /// Creates the joint `key` between the bodies `body_a` and `body_b`, both of which the
    /// backend holds, from the row's [`Joint`].
    fn create_joint(
        &mut self,
        key: StableKey,
        joint: &Joint,
        body_a: StableKey,
        body_b: StableKey,
    ) -> Result<JointHandle>;

    /// Removes the joint `key`.
    fn remove_joint(&mut self, key: StableKey);

    /// Binds a region's collision as the fixed collider `key`: `mesh` placed at the
    /// origin, unrotated, with `surface`'s friction, restitution and groups, solid, with
    /// no density and no mass of its own. The backend keeps exactly one clone of `mesh`
    /// for its world, and `version`, which its snapshot bytes carry in place of the mesh.
    /// The sync calls it at the physics sync point at which the region's table first reads
    /// the mesh, before it looks at a row, and again after it has restored the empty
    /// world's bytes; never for a key the backend holds as a body or as a collision. A
    /// bind the backend accepted it accepts again whenever the key is free.
    ///
    /// The backend computes nothing from the mesh's shape that enters a body's mass, centre
    /// of mass or inertia: the collider's mass properties are stated zero, never derived
    /// from the shape, and a bound collision is attached to nothing whose mass is summed
    /// (`README.md`, "The route to `acos`"). A pair of a body and a bound collision reports
    /// `Started`, `Stopped` and `Impact` to the body under the rules of
    /// [`Collider::events`], as a collider whose own `events` is false; a sensor that
    /// overlaps it reports its trigger events likewise; and nothing is reported with the
    /// collision as the target.
    ///
    /// Fails with `Unsupported` if the backend binds no mesh, which is what the provided
    /// body answers; with `InvalidData` if `mesh` is not a structure this backend's builder
    /// made, or if the backend holds `key` already. A failure changes nothing.
    ///
    /// A backend that wraps another forwards this, [`unbind_collision`](Self::unbind_collision),
    /// [`copy`](Self::copy) and [`restore_copy`](Self::restore_copy) to it: the provided
    /// bodies answer for a wrapper that does not, and never reach the backend inside
    /// (`README.md`, "A region's collision", the wrapper rule).
    fn bind_collision(
        &mut self,
        key: StableKey,
        version: MeshVersion,
        surface: MeshSurface,
        mesh: &Arc<dyn BuiltMesh>,
    ) -> Result<()> {
        let _ = (key, version, surface, mesh);
        Err(Error::new(ErrorKind::Unsupported, "the backend binds no collision mesh"))
    }

    /// Takes out the collision `key` and lets go of its mesh: every contact pair it was in
    /// ends as a pair with a removed fixed collider ends, what it reports included, and a
    /// body that rested on it is awake at the next step. The sync calls it at
    /// the physics sync point at which the region is no longer loaded, or its table no
    /// longer reads the version bound, before it looks at a row. For a key the backend
    /// holds no collision under, it does nothing and logs at target `physics`; the
    /// provided body, of a backend that binds none, does nothing.
    fn unbind_collision(&mut self, key: StableKey) {
        let _ = key;
    }

    /// Applies `input.commands` in order, then advances the world by `input.dt`, and
    /// reports what moved and what touched into `output`, which arrives cleared. A command
    /// for a key it does not hold, or an impulse or force on a kinematic, fixed or frozen
    /// body, is dropped and logged at target `physics`. An input whose `dt` or `gravity`
    /// the step-input rule refuses steps nothing (see "Validation" above).
    ///
    /// A kinematic body's velocity is the one its sweep gives, zero but for the rounding of
    /// its pose where it stands, and never one it is given. So a step reports a kinematic
    /// body whose row may hold another, moved or not, with the velocity it has:
    ///
    /// - The first step after [`set_body`](Self::set_body) makes a dynamic body, a fixed one
    ///   or a collider alone kinematic, whatever velocity it was given: the backend is not
    ///   told what its row holds. In a frozen region the thaw's rule holds instead.
    /// - The first step after a kinematic body is put in with a velocity that is not zero
    ///   ([`BodyDesc::velocity`]), or is thawed and the [`set_velocity`](Self::set_velocity)
    ///   that follows the [`set_frozen`](Self::set_frozen) gives one.
    ///
    /// Such a velocity is another solver's, or this one's from before the freeze or the
    /// change: a row that kept it would differ, until the body moves, from the row of the
    /// world it was saved from or of one loaded from its own save. No other velocity a body
    /// is given is reported for its own sake: not one put in with a fixed body, a collider
    /// alone or a frozen body, which the solver holds at rest, nor one written to a
    /// kinematic body the solver steps.
    ///
    /// [`conformance::kinematic_velocity`](crate::conformance::kinematic_velocity) holds a
    /// backend to this.
    ///
    /// Called inside the step system's `block_in_place`, the one sanctioned blocking wait
    /// (architecture section 16): the solver pool may be used freely here, and the
    /// executor's workers beyond the reservation are parked meanwhile.
    fn step(&mut self, input: &StepInput<'_>, output: &mut StepOutput);

    /// What wrote this backend's bytes: its name, the version of the solver behind it and
    /// whatever that solver was patched with; nothing of the machine or of how the backend
    /// was built, such as its pool's size. A checkpoint carries it, and restores only into a
    /// backend that gives the same ([`checkpoint`](crate::checkpoint)). A backend that wraps
    /// another forwards it.
    ///
    /// It is the identity of the solver's source and of nothing around it: two builds that
    /// give one text can hold other versions of what the solver is built from, or other code
    /// of the backend's own, and read the bytes or step what they restore otherwise. A
    /// journal's build ID covers those. A caller of
    /// [`restore_checkpoint`](crate::restore_checkpoint) with bytes from anywhere else has no
    /// such cover, and answers for their build itself.
    fn identity(&self) -> String;

    /// Appends the physics world to `out`. The bytes are the backend's whole world, with
    /// each collider's [`Shape`] value in place of the backend's shape serialisation, and
    /// each bound collision's [`MeshVersion`], its sixteen bytes, in place of its mesh:
    /// every body, fixed collider, bound collision and joint with its solver state, and
    /// the key-to-handle map, so that [`restore`](Self::restore) of the bytes rebuilds a
    /// world that steps on identically. No vertex, triangle or node of a bound mesh is
    /// written. A body's contact state against a mesh is written, as against any collider,
    /// and a backend holds that a triangle within the body's reach: so that part of the
    /// bytes grows with how finely a mesh is cut under the bodies, and not with the mesh's
    /// extent (`README.md`, "A region's collision", what it costs). The bytes are a
    /// function of the state; whether they are stable enough to hash across equal states
    /// reached by different operation orders is a milestone 1 verification item, not a
    /// contract.
    /// [`setup`](crate::setup) takes the bytes of the empty world once, and the sync
    /// restores them whenever it has removed every body, so the empty world's bytes must
    /// restore to a world that steps as a newly built one does. They are also what a
    /// journal checkpoint carries and what [`PhysicsSnapshot::hash`](crate::PhysicsSnapshot::hash)
    /// hashes; a prediction slot holds a [`copy`](Self::copy) instead (D143).
    fn snapshot(&self, out: &mut Vec<u8>) -> Result<()>;

    /// Replaces the whole physics world with one taken by [`snapshot`](Self::snapshot) of
    /// this backend type, rebuilding each collider's shape from the carried [`Shape`]
    /// value while deserialising, with no change flag, wake or mass update: nothing of
    /// this crate replays `set_collider` afterwards, and nothing reconciles fixed
    /// colliders. `InvalidData` leaves the world unchanged.
    ///
    /// Bytes carry a bound collision's reference and not its mesh, so the mesh comes from
    /// the world being replaced: each collision the bytes name must be bound in this
    /// backend, under the same key with an equal [`MeshVersion`], when the call is made,
    /// and the restored world holds that structure by the same `Arc`. Bytes that name one
    /// the backend does not hold so are refused with `NotFound`, and the world is
    /// unchanged. A collision the backend holds and the bytes do not name is unbound by
    /// the restore: the empty world's bytes restore to a world with nothing bound, and the
    /// sync binds again what its regions hold.
    fn restore(&mut self, bytes: &[u8]) -> Result<()>;

    /// A copy of the physics world, which [`restore_copy`](Self::restore_copy) puts back
    /// and whose [`BackendCopy::encode`] writes the bytes [`snapshot`](Self::snapshot)
    /// writes now. Refuses what `snapshot` refuses of the world's data, with the same
    /// error, so that encoding the copy later cannot fail. A backend that binds a collision
    /// overrides `copy` and [`restore_copy`](Self::restore_copy) with a copy that holds
    /// each bound mesh by a clone of its `Arc`: taking it copies no mesh, and putting it
    /// back needs nothing bound in the world it replaces, so a rollback across a region's
    /// unload or reload restores the collision from the slot alone. The default copies the
    /// bytes, and so restores a bound collision only into a world that holds it; a
    /// backend overrides it with a copy that is cheaper to take and to drop than the bytes
    /// are to write, which holds only of the worlds it is measured on: a whole clone keeps
    /// what the bytes leave out. Rapier's copy clones the narrow phase's pool of up to 2,048
    /// retired contact pairs, which a restore from bytes empties and a restore from a copy
    /// keeps, and each arena's freed slots at full size, so on a churned world it weighs the
    /// world's history (1.88 MB against 138 kB of bytes in the first review's probe
    /// `slot_copy_review_history`, taken in 189 µs and dropped in 111 µs where the write took
    /// 179 µs, at a one-minute load of 10; `lactose-physics-rapier`'s README, "The copy";
    /// D143).
    fn copy(&self) -> Result<Box<dyn BackendCopy>> {
        let mut bytes = Vec::new();
        self.snapshot(&mut bytes)?;
        Ok(Box::new(SnapshotBytes(bytes)))
    }

    /// Replaces the whole physics world with `copy`, as [`restore`](Self::restore) of its
    /// bytes would: the world afterwards steps, reports and writes bytes exactly as one
    /// restored from them does, so nothing of the world it replaces (a solver cache, a
    /// workspace) survives. A refusal leaves the world unchanged. The default accepts any
    /// copy whose bytes this backend's `restore` accepts, whichever backend took it: it
    /// restores the default copy's bytes, and encodes any other copy and restores those. An
    /// override may refuse every copy it did not take, so a wrapper forwards both `copy`
    /// and `restore_copy` or neither; and neither only where its worlds name no region's
    /// collision, since the bytes restore a bound collision only into a world that holds
    /// it (`README.md`, "A region's collision", the wrapper rule).
    fn restore_copy(&mut self, copy: &dyn BackendCopy) -> Result<()> {
        let any: &dyn Any = copy;
        if let Some(SnapshotBytes(bytes)) = any.downcast_ref::<SnapshotBytes>() {
            return self.restore(bytes);
        }
        let mut bytes = Vec::new();
        copy.encode(&mut bytes);
        self.restore(&bytes)
    }

    /// The first hit along `ray` among the colliders `filter` admits, with the lowest
    /// `StableKey` among hits at exactly equal distance. A query the query-parameter rule
    /// refuses answers nothing, here and in the two below (see "Validation" above). A
    /// bound collision is among the colliders, here and in the two below, under its key:
    /// solid, admitted by `filter.groups` against its surface's groups as a collider is,
    /// and skipped when `filter.exclude` is its key.
    fn cast_ray(&self, ray: &Ray, filter: &QueryFilter) -> Option<RayHit>;

    /// The first hit of `shape`, placed at `pose` and swept along the unit vector
    /// `direction` for `max_distance`, among the colliders `filter` admits; ties as
    /// [`cast_ray`](Self::cast_ray).
    fn cast_shape(
        &self,
        shape: &Shape,
        pose: &Transform,
        direction: Vec3,
        max_distance: Scalar,
        filter: &QueryFilter,
    ) -> Option<ShapeHit>;

    /// Appends to `hits` the key of every collider `filter` admits that `shape` at `pose`
    /// overlaps, in ascending key order, each key once.
    fn overlap(
        &self,
        shape: &Shape,
        pose: &Transform,
        filter: &QueryFilter,
        hits: &mut Vec<StableKey>,
    );
}
