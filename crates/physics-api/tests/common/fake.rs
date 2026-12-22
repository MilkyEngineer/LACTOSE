//! The test backend: a `PhysicsBackend` small enough to be obviously correct, and the
//! backend lane's model of what the trait asks.
//!
//! It records every call in order ([`CallLog`]), so a test asserts on exactly what the
//! sync and the step told it. It integrates dynamic bodies by explicit Euler (impulses,
//! forces and gravity, no collision response), sweeps kinematic bodies to the transform a
//! row write set, places a body without a sweep on a teleport or a row write, and reports
//! every awake dynamic body, every moved kinematic body and every placed body, so the
//! write-back has rows to write. Contacts are between bounding spheres: a pair that starts
//! or stops overlapping is `Started` or `Stopped` to both sides when either collider has
//! `events`, a touching pair whose relative speed exceeds a target's threshold is an
//! `Impact` to that target when its collider has `events`, and sensor pairs are triggers.
//! It reports each list in an order that depends on its "pool size", so the crate's sort is
//! what makes the emission order. Its snapshot is its whole state as bytes, written and
//! read field by field in canonical form, so a restore is a real decode.
//!
//! It binds a region's collision built by [`Listed`], the test builder, and no other
//! structure: a bound mesh is a fixed collider that a body's bounding sphere touches where
//! the sphere touches a triangle, which reports to the body alone, and which the queries
//! hit under its key. Its snapshot bytes carry each bound mesh's key and `MeshVersion`
//! after the state, and nothing when none is bound, so a world that binds none writes the
//! bytes it wrote before the fake bound meshes. Its copy holds each bound mesh by a clone
//! of its `Arc` (`README.md`, "A region's collision").

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use lactose_core::{
    Error, ErrorKind, NetId, PlayerId, PredictionKey, Result, StableKey, Tick, xxh64,
};
use lactose_math::{Canonical, Quat, Scalar, Vec3};
use lactose_physics_api::{
    BackendCopy, BodyDesc, BodyHandle, BodyState, BodyType, BuiltMesh, Collider, CollisionGroups,
    ContactEvent, ContactPhase, Invalid, Joint, JointHandle, JointKind, MeshBuilder, MeshHit,
    MeshSource, MeshSurface, MeshVersion, PhysicsBackend, PhysicsCommand, QueryFilter, Ray, RayHit,
    RigidBody, Shape, ShapeHit, ShapeKind, StepInput, StepOutput, Transform, TriggerEvent,
    Velocity,
};

/// One call the backend received.
#[derive(Clone, PartialEq, Debug)]
pub enum Call {
    CreateBody {
        key: StableKey,
        body: Option<RigidBody>,
        collider: Option<Collider>,
        transform: Transform,
        velocity: Option<Velocity>,
        frozen: bool,
    },
    RemoveBody(StableKey),
    SetBody(StableKey, Option<RigidBody>),
    SetCollider(StableKey, Option<Collider>),
    SetTransform(StableKey, Transform),
    SetVelocity(StableKey, Velocity),
    SetFrozen(StableKey, bool),
    CreateJoint {
        key: StableKey,
        body_a: StableKey,
        body_b: StableKey,
    },
    RemoveJoint(StableKey),
    Step {
        tick: Tick,
        commands: Vec<PhysicsCommand>,
    },
    Snapshot,
    Restore,
    BindCollision {
        key: StableKey,
        version: MeshVersion,
    },
    UnbindCollision(StableKey),
}

impl Call {
    /// The key a body or joint call names; `None` for a step, snapshot or restore.
    pub fn key(&self) -> Option<StableKey> {
        match *self {
            Call::CreateBody { key, .. }
            | Call::CreateJoint { key, .. }
            | Call::BindCollision { key, .. } => Some(key),
            Call::RemoveBody(key)
            | Call::SetBody(key, _)
            | Call::SetCollider(key, _)
            | Call::SetTransform(key, _)
            | Call::SetVelocity(key, _)
            | Call::SetFrozen(key, _)
            | Call::RemoveJoint(key)
            | Call::UnbindCollision(key) => Some(key),
            Call::Step { .. } | Call::Snapshot | Call::Restore => None,
        }
    }
}

/// The calls a [`Fake`] received, shared with the test that built it: the backend itself
/// is boxed inside `Physics`, which hands nothing of it out.
#[derive(Clone, Default)]
pub struct CallLog(Arc<Mutex<Vec<Call>>>);

impl CallLog {
    fn push(&self, call: Call) {
        self.0.lock().unwrap().push(call);
    }

    /// Every call so far.
    pub fn all(&self) -> Vec<Call> {
        self.0.lock().unwrap().clone()
    }

    /// Every call so far, and forgets them.
    pub fn take(&self) -> Vec<Call> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }

    /// How many calls so far.
    pub fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

/// What the fake holds of one body.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Body {
    handle: u32,
    body: Option<RigidBody>,
    collider: Option<Collider>,
    transform: Transform,
    velocity: Velocity,
    frozen: bool,
    /// Where a kinematic body sweeps to in the next step.
    target: Option<Transform>,
    /// Placed without a sweep since the last step.
    placed: bool,
    awake: bool,
}

impl Body {
    /// What the solver does with it now: a frozen body or a collider alone is fixed.
    fn kind(&self) -> BodyType {
        match self.body {
            Some(body) if !self.frozen => body.body_type,
            _ => BodyType::Fixed,
        }
    }

    /// Called when what [`kind`](Self::kind) answers may have changed from `was`: a body
    /// made kinematic sweeps to where it stands, so the next step reports it whatever
    /// velocity it was given.
    fn turned(&mut self, was: BodyType) {
        if was != BodyType::Kinematic && self.kind() == BodyType::Kinematic {
            self.target.get_or_insert(self.transform);
        }
    }

    fn inverse_mass(&self) -> Scalar {
        let mass = self.body.map_or(Scalar::ZERO, |body| body.mass);
        if mass > Scalar::ZERO { Scalar::ONE / mass } else { Scalar::ONE }
    }
}

/// What the fake holds of one joint.
#[derive(Clone, Copy, PartialEq, Debug)]
struct JointRow {
    handle: u32,
    kind: JointKind,
    body_a: StableKey,
    body_b: StableKey,
}

/// The fake's whole state: what its snapshot bytes encode.
#[derive(Clone, Default, PartialEq, Debug)]
struct State {
    next_handle: u32,
    bodies: BTreeMap<StableKey, Body>,
    joints: BTreeMap<StableKey, JointRow>,
    /// Solid pairs overlapping after the last step, the lower key first.
    touching: BTreeSet<(StableKey, StableKey)>,
    /// Sensor pairs overlapping after the last step, likewise.
    sensing: BTreeSet<(StableKey, StableKey)>,
    /// Pairs of a body and a bound mesh touching after the last step, the body first: a
    /// sensor's among them. Empty while no mesh is bound.
    on_mesh: BTreeSet<(StableKey, StableKey)>,
}

/// A bound mesh: the reference the bytes carry, the surface, and the structure.
#[derive(Clone)]
struct Bound {
    version: MeshVersion,
    surface: MeshSurface,
    mesh: Arc<dyn BuiltMesh>,
}

/// The fake's copy: its state, and each bound mesh by a clone of its `Arc`.
struct FakeCopy {
    state: State,
    collisions: BTreeMap<StableKey, Bound>,
}

impl BackendCopy for FakeCopy {
    fn encode(&self, out: &mut Vec<u8>) {
        encode(&self.state, &self.collisions, out);
    }
}

/// The test backend.
pub struct Fake {
    state: State,
    /// The bound meshes, by key.
    collisions: BTreeMap<StableKey, Bound>,
    calls: CallLog,
    /// What a real backend's pool size would be: it changes the order the lists are
    /// reported in and nothing else.
    threads: u32,
    /// Whether the step looks for contacts at all (quadratic in the colliders; the cost
    /// scene turns it off).
    contacts: bool,
}

impl Fake {
    pub fn new(calls: CallLog) -> Self {
        Self {
            state: State::default(),
            collisions: BTreeMap::new(),
            calls,
            threads: 1,
            contacts: true,
        }
    }

    /// The same fake with a "pool" of `threads` threads.
    pub fn with_threads(mut self, threads: u32) -> Self {
        self.threads = threads;
        self
    }

    /// The same fake without contact detection.
    pub fn without_contacts(mut self) -> Self {
        self.contacts = false;
        self
    }

    fn handle(&mut self) -> u32 {
        self.state.next_handle += 1;
        self.state.next_handle
    }

    /// The body of `key`, or `None` and a log line, as the trait asks of an unknown key.
    fn body_mut(&mut self, key: StableKey) -> Option<&mut Body> {
        let body = self.state.bodies.get_mut(&key);
        if body.is_none() {
            tracing::debug!(target: "physics", ?key, "the fake holds no such body");
        }
        body
    }

    /// Puts each list in a "pool"-dependent order: reversed for one thread, rotated by the
    /// thread count otherwise.
    fn scramble<T>(&self, list: &mut [T]) {
        if self.threads <= 1 {
            list.reverse();
        } else if !list.is_empty() {
            let by = self.threads as usize % list.len();
            list.rotate_left(by);
        }
    }
}

fn invalid(message: &'static str) -> Error {
    Error::new(ErrorKind::InvalidData, message)
}

/// What every `set_*` does with a value the rules refuse: logs it and ignores the call.
/// The rules are `lactose_physics_api`'s predicates, its step-input and query-parameter
/// rules, and nothing of the fake's own (`README.md`, "Validity").
fn ignored(call: &'static str, key: StableKey, invalid: Invalid) {
    tracing::debug!(target: "physics", %invalid, ?key, "ignored {call}");
}

/// Whether a query's direction and reach are ones every backend answers for
/// (`README.md`, "Validity"): the direction finite with a positive finite length, the
/// distance finite and zero or positive.
fn usable_sweep(direction: Vec3, max_distance: Scalar) -> bool {
    direction.is_finite()
        && direction.try_normalize().is_some()
        && max_distance.is_finite()
        && max_distance >= Scalar::ZERO
}

/// Whether a query's probe is one every backend answers for: a shape and a pose the
/// predicates accept.
fn usable_probe(shape: &Shape, pose: &Transform) -> bool {
    shape.validate().is_ok() && pose.validate().is_ok()
}

/// The radius of a sphere around the shape's centre that holds it.
fn bounding_radius(shape: &Shape) -> Scalar {
    match shape.kind {
        ShapeKind::Sphere => shape.radius,
        ShapeKind::Capsule => shape.radius + shape.half_extents.y,
        ShapeKind::Cuboid => shape.half_extents.length(),
    }
}

/// Where a collider's bounding sphere is, and its radius.
fn bounds(body: &Body) -> Option<(Vec3, Scalar)> {
    let collider = body.collider?;
    let centre = body.transform.transform_point(collider.offset);
    Some((centre, bounding_radius(&collider.shape)))
}

/// Whether two colliders' groups let them interact.
fn interacts(a: CollisionGroups, b: CollisionGroups) -> bool {
    a.membership & b.filter != 0 && b.membership & a.filter != 0
}

/// Whether a query admits the collider of `key`.
fn admits(filter: &QueryFilter, key: StableKey, collider: &Collider) -> bool {
    filter.exclude != Some(key)
        && (filter.sensors || !collider.sensor)
        && interacts(filter.groups, collider.groups)
}

/// Where along the ray the sphere is first met, if within `max`.
fn ray_sphere(
    origin: Vec3,
    direction: Vec3,
    max: Scalar,
    centre: Vec3,
    radius: Scalar,
) -> Option<Scalar> {
    let offset = origin - centre;
    let b = offset.dot(direction);
    let c = offset.dot(offset) - radius * radius;
    if c <= Scalar::ZERO {
        return Some(Scalar::ZERO);
    }
    let discriminant = b * b - c;
    if discriminant < Scalar::ZERO {
        return None;
    }
    let t = -b - discriminant.sqrt();
    (t >= Scalar::ZERO && t <= max).then_some(t)
}

impl PhysicsBackend for Fake {
    fn create_body(&mut self, key: StableKey, desc: &BodyDesc<'_>) -> Result<BodyHandle> {
        self.calls.push(Call::CreateBody {
            key,
            body: desc.body,
            collider: desc.collider.copied(),
            transform: *desc.transform,
            velocity: desc.velocity.copied(),
            frozen: desc.frozen,
        });
        assert!(!self.state.bodies.contains_key(&key), "create_body for a key the backend holds");
        assert!(desc.body.is_some() || desc.collider.is_some(), "a body with neither part");
        if let Err(invalid) = desc.validate() {
            tracing::debug!(target: "physics", %invalid, ?key, "refused body");
            return Err(invalid.into());
        }
        let handle = self.handle();
        let body = Body {
            handle,
            body: desc.body,
            collider: desc.collider.copied(),
            transform: *desc.transform,
            velocity: desc.velocity.copied().unwrap_or(Velocity::ZERO),
            frozen: desc.frozen,
            target: None,
            placed: false,
            awake: true,
        };
        self.state.bodies.insert(key, body);
        Ok(BodyHandle::new(handle, 1))
    }

    fn remove_body(&mut self, key: StableKey) {
        self.calls.push(Call::RemoveBody(key));
        if self.state.bodies.remove(&key).is_none() {
            tracing::debug!(target: "physics", ?key, "the fake holds no such body");
            return;
        }
        self.state.joints.retain(|_, joint| joint.body_a != key && joint.body_b != key);
        self.state.touching.retain(|&(a, b)| a != key && b != key);
        self.state.sensing.retain(|&(a, b)| a != key && b != key);
        self.state.on_mesh.retain(|&(body, _)| body != key);
    }

    fn set_body(&mut self, key: StableKey, body: Option<&RigidBody>) {
        self.calls.push(Call::SetBody(key, body.copied()));
        if let Some(invalid) = body.and_then(|body| body.validate().err()) {
            return ignored("set_body", key, invalid);
        }
        if let Some(held) = self.body_mut(key)
            && held.body.as_ref() != body
        {
            let was = held.kind();
            held.body = body.copied();
            held.turned(was);
            held.awake = true;
        }
    }

    fn set_collider(&mut self, key: StableKey, collider: Option<&Collider>) {
        self.calls.push(Call::SetCollider(key, collider.copied()));
        if let Some(invalid) = collider.and_then(|collider| collider.validate().err()) {
            return ignored("set_collider", key, invalid);
        }
        if let Some(held) = self.body_mut(key)
            && held.collider.as_ref() != collider
        {
            held.collider = collider.copied();
            held.awake = true;
        }
    }

    fn set_transform(&mut self, key: StableKey, transform: &Transform) {
        self.calls.push(Call::SetTransform(key, *transform));
        if let Err(invalid) = transform.validate() {
            return ignored("set_transform", key, invalid);
        }
        if let Some(held) = self.body_mut(key)
            && held.transform != *transform
        {
            if held.kind() == BodyType::Kinematic {
                held.target = Some(*transform);
            } else {
                held.transform = *transform;
                held.target = None;
                held.placed = true;
            }
            held.awake = true;
        }
    }

    fn set_velocity(&mut self, key: StableKey, velocity: &Velocity) {
        self.calls.push(Call::SetVelocity(key, *velocity));
        if let Err(invalid) = velocity.validate() {
            return ignored("set_velocity", key, invalid);
        }
        if let Some(held) = self.body_mut(key)
            && held.velocity != *velocity
            && held.kind() != BodyType::Kinematic
        {
            held.velocity = *velocity;
            held.awake = true;
        }
    }

    fn set_frozen(&mut self, key: StableKey, frozen: bool) {
        self.calls.push(Call::SetFrozen(key, frozen));
        if let Some(held) = self.body_mut(key)
            && held.frozen != frozen
        {
            let was = held.kind();
            held.frozen = frozen;
            held.turned(was);
            held.awake = true;
        }
    }

    fn create_joint(
        &mut self,
        key: StableKey,
        joint: &Joint,
        body_a: StableKey,
        body_b: StableKey,
    ) -> Result<JointHandle> {
        self.calls.push(Call::CreateJoint { key, body_a, body_b });
        assert!(!self.state.joints.contains_key(&key), "create_joint for a key the backend holds");
        assert!(
            self.state.bodies.contains_key(&body_a) && self.state.bodies.contains_key(&body_b),
            "create_joint between bodies the backend does not hold"
        );
        // The rule on keys first: it needs no value.
        if body_a == body_b {
            return Err(invalid("a joint between a body and itself"));
        }
        if let Err(invalid) = joint.validate() {
            tracing::debug!(target: "physics", %invalid, ?key, "refused joint");
            return Err(invalid.into());
        }
        let handle = self.handle();
        self.state.joints.insert(key, JointRow { handle, kind: joint.kind, body_a, body_b });
        Ok(JointHandle::new(handle, 1))
    }

    fn remove_joint(&mut self, key: StableKey) {
        self.calls.push(Call::RemoveJoint(key));
        self.state.joints.remove(&key);
    }

    fn step(&mut self, input: &StepInput<'_>, output: &mut StepOutput) {
        self.calls.push(Call::Step { tick: input.tick, commands: input.commands.to_vec() });
        assert!(
            output.bodies.is_empty() && output.contacts.is_empty() && output.triggers.is_empty()
        );
        if !input.dt.is_finite() || input.dt <= Scalar::ZERO || !input.gravity.is_finite() {
            tracing::debug!(target: "physics", tick = input.tick.0, "skipped step: not a valid dt or gravity");
            return;
        }
        let dt = input.dt;
        for command in input.commands {
            if let Err(invalid) = command.validate() {
                tracing::debug!(target: "physics", %invalid, key = ?command.body(), "dropped command");
                continue;
            }
            let Some(body) = self.body_mut(command.body()) else { continue };
            if let PhysicsCommand::Teleport { transform, .. } = *command {
                body.transform = transform;
                body.target = None;
                body.placed = true;
                body.awake = true;
                continue;
            }
            if body.kind() != BodyType::Dynamic {
                tracing::debug!(target: "physics", key = ?command.body(), "a push on a body that is not dynamic");
                continue;
            }
            let inverse_mass = body.inverse_mass();
            let velocity = &mut body.velocity;
            match *command {
                PhysicsCommand::ApplyImpulse { impulse, .. } => {
                    velocity.linear += impulse * inverse_mass;
                }
                PhysicsCommand::ApplyImpulseAt { impulse, point, .. } => {
                    velocity.linear += impulse * inverse_mass;
                    let arm = point - body.transform.translation;
                    velocity.angular += arm.cross(impulse);
                }
                PhysicsCommand::ApplyTorqueImpulse { torque, .. } => {
                    velocity.angular += torque;
                }
                PhysicsCommand::ApplyForce { force, .. } => {
                    velocity.linear += force * inverse_mass * dt;
                }
                PhysicsCommand::ApplyTorque { torque, .. } => {
                    velocity.angular += torque * dt;
                }
                PhysicsCommand::Teleport { .. } => unreachable!("handled above"),
            }
            body.awake = true;
        }
        for (&key, body) in &mut self.state.bodies {
            let mut moved = false;
            match body.kind() {
                BodyType::Dynamic if body.awake => {
                    let scale = body.body.map_or(Scalar::ONE, |rigid| rigid.gravity_scale);
                    let velocity = body.velocity.linear + input.gravity * scale * dt;
                    body.velocity.linear = velocity;
                    body.transform.translation += velocity * dt;
                    let at_rest = body.velocity == Velocity::ZERO;
                    body.awake = !(at_rest && body.body.is_some_and(|rigid| rigid.can_sleep));
                    moved = true;
                }
                BodyType::Kinematic => {
                    if let Some(target) = body.target.take() {
                        let travel = target.translation - body.transform.translation;
                        body.velocity = Velocity { linear: travel / dt, angular: Vec3::ZERO };
                        body.transform = target;
                        moved = true;
                    } else if body.velocity != Velocity::ZERO {
                        body.velocity = Velocity::ZERO;
                        moved = true;
                    }
                }
                _ => {}
            }
            if moved || body.placed {
                output.bodies.push(BodyState {
                    key,
                    transform: body.transform,
                    velocity: body.velocity,
                    teleported: body.placed,
                });
                body.placed = false;
            }
        }
        if self.contacts {
            self.find_contacts(output);
        }
        let mut bodies = std::mem::take(&mut output.bodies);
        let mut contacts = std::mem::take(&mut output.contacts);
        let mut triggers = std::mem::take(&mut output.triggers);
        self.scramble(&mut bodies);
        self.scramble(&mut contacts);
        self.scramble(&mut triggers);
        output.bodies = bodies;
        output.contacts = contacts;
        output.triggers = triggers;
    }

    fn snapshot(&self, out: &mut Vec<u8>) -> Result<()> {
        self.calls.push(Call::Snapshot);
        encode(&self.state, &self.collisions, out);
        Ok(())
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<()> {
        self.calls.push(Call::Restore);
        self.restore_bytes(bytes)
    }

    fn copy(&self) -> Result<Box<dyn BackendCopy>> {
        self.calls.push(Call::Snapshot);
        Ok(Box::new(FakeCopy { state: self.state.clone(), collisions: self.collisions.clone() }))
    }

    fn restore_copy(&mut self, copy: &dyn BackendCopy) -> Result<()> {
        self.calls.push(Call::Restore);
        let any: &dyn Any = copy;
        if let Some(copy) = any.downcast_ref::<FakeCopy>() {
            self.state = copy.state.clone();
            self.collisions = copy.collisions.clone();
            return Ok(());
        }
        let mut bytes = Vec::new();
        copy.encode(&mut bytes);
        self.restore_bytes(&bytes)
    }

    fn bind_collision(
        &mut self,
        key: StableKey,
        version: MeshVersion,
        surface: MeshSurface,
        mesh: &Arc<dyn BuiltMesh>,
    ) -> Result<()> {
        self.calls.push(Call::BindCollision { key, version });
        let structure: &dyn Any = &**mesh;
        if structure.downcast_ref::<ListedMesh>().is_none() {
            return Err(invalid("a structure the test builder did not make"));
        }
        if self.state.bodies.contains_key(&key) || self.collisions.contains_key(&key) {
            return Err(invalid("a collision bound under a key the fake holds"));
        }
        self.collisions.insert(key, Bound { version, surface, mesh: Arc::clone(mesh) });
        Ok(())
    }

    fn unbind_collision(&mut self, key: StableKey) {
        self.calls.push(Call::UnbindCollision(key));
        if self.collisions.remove(&key).is_none() {
            tracing::debug!(target: "physics", ?key, "the fake holds no such collision");
            return;
        }
        // Its pairs end as a removed collider's do, and what rested on it wakes.
        let (ended, kept) =
            std::mem::take(&mut self.state.on_mesh).into_iter().partition(|&(_, mesh)| mesh == key);
        self.state.on_mesh = kept;
        for (body, _) in ended {
            if let Some(held) = self.state.bodies.get_mut(&body) {
                held.awake = true;
            }
        }
    }

    fn cast_ray(&self, ray: &Ray, filter: &QueryFilter) -> Option<RayHit> {
        if !ray.origin.is_finite() || !usable_sweep(ray.direction, ray.max_distance) {
            return None;
        }
        let mut best: Option<RayHit> = None;
        for (&key, body) in &self.state.bodies {
            let (Some(collider), Some((centre, radius))) = (body.collider, bounds(body)) else {
                continue;
            };
            if !admits(filter, key, &collider) {
                continue;
            }
            let Some(distance) =
                ray_sphere(ray.origin, ray.direction, ray.max_distance, centre, radius)
            else {
                continue;
            };
            // Ascending keys and a strict comparison: a tie goes to the lowest key.
            if best.is_none_or(|hit| distance < hit.distance) {
                let point = ray.origin + ray.direction * distance;
                let normal = (point - centre).try_normalize().unwrap_or(-ray.direction);
                best = Some(RayHit { body: key, distance, point, normal });
            }
        }
        for (&key, bound) in &self.collisions {
            if !admits_mesh(filter, key, bound) {
                continue;
            }
            let Some(hit) = bound.mesh.cast_ray(ray) else { continue };
            if best.is_none_or(|best| (hit.distance, key) < (best.distance, best.body)) {
                best = Some(RayHit {
                    body: key,
                    distance: hit.distance,
                    point: hit.point,
                    normal: hit.normal,
                });
            }
        }
        best
    }

    fn cast_shape(
        &self,
        shape: &Shape,
        pose: &Transform,
        direction: Vec3,
        max_distance: Scalar,
        filter: &QueryFilter,
    ) -> Option<ShapeHit> {
        if !usable_probe(shape, pose) || !usable_sweep(direction, max_distance) {
            return None;
        }
        let inflate = bounding_radius(shape);
        let mut best: Option<ShapeHit> = None;
        for (&key, body) in &self.state.bodies {
            let (Some(collider), Some((centre, radius))) = (body.collider, bounds(body)) else {
                continue;
            };
            if !admits(filter, key, &collider) {
                continue;
            }
            let Some(distance) =
                ray_sphere(pose.translation, direction, max_distance, centre, radius + inflate)
            else {
                continue;
            };
            if best.is_none_or(|hit| distance < hit.distance) {
                let reached = pose.translation + direction * distance;
                let normal = (reached - centre).try_normalize().unwrap_or(-direction);
                best =
                    Some(ShapeHit { body: key, distance, point: centre + normal * radius, normal });
            }
        }
        for (&key, bound) in &self.collisions {
            if !admits_mesh(filter, key, bound) {
                continue;
            }
            let Some(hit) =
                bound.mesh.cast_sphere(pose.translation, inflate, direction, max_distance)
            else {
                continue;
            };
            if best.is_none_or(|best| (hit.distance, key) < (best.distance, best.body)) {
                best = Some(ShapeHit {
                    body: key,
                    distance: hit.distance,
                    point: hit.point,
                    normal: hit.normal,
                });
            }
        }
        best
    }

    fn overlap(
        &self,
        shape: &Shape,
        pose: &Transform,
        filter: &QueryFilter,
        hits: &mut Vec<StableKey>,
    ) {
        if !usable_probe(shape, pose) {
            return;
        }
        let reach = bounding_radius(shape);
        let mut found = Vec::new();
        for (&key, body) in &self.state.bodies {
            let (Some(collider), Some((centre, radius))) = (body.collider, bounds(body)) else {
                continue;
            };
            if admits(filter, key, &collider) && pose.translation.distance(centre) < radius + reach
            {
                found.push(key);
            }
        }
        for (&key, bound) in &self.collisions {
            if admits_mesh(filter, key, bound) && touches(bound, pose.translation, reach) {
                found.push(key);
            }
        }
        found.sort_unstable();
        // With a "pool", out of order, which `Physics::overlap` puts right; alone, as the
        // trait asks.
        if self.threads > 1 {
            self.scramble(&mut found);
        }
        hits.extend(found);
    }
}

impl Fake {
    /// Pairs of bounding spheres that overlap now against those that overlapped after the
    /// last step.
    fn find_contacts(&mut self, output: &mut StepOutput) {
        let colliders: Vec<(StableKey, Body, Collider, Vec3, Scalar)> = self
            .state
            .bodies
            .iter()
            .filter_map(|(&key, body)| {
                let (centre, radius) = bounds(body)?;
                Some((key, *body, body.collider?, centre, radius))
            })
            .collect();
        let mut touching = BTreeSet::new();
        let mut sensing = BTreeSet::new();
        for (i, a) in colliders.iter().enumerate() {
            for b in &colliders[i + 1..] {
                let both_fixed = a.1.kind() == BodyType::Fixed && b.1.kind() == BodyType::Fixed;
                if both_fixed
                    || !interacts(a.2.groups, b.2.groups)
                    || a.3.distance(b.3) >= a.4 + b.4
                {
                    continue;
                }
                if a.2.sensor || b.2.sensor {
                    sensing.insert((a.0, b.0));
                } else {
                    touching.insert((a.0, b.0));
                }
            }
        }
        let find = |key: StableKey| colliders.iter().find(|entry| entry.0 == key).copied();
        for (phase, pairs) in [
            (
                ContactPhase::Started,
                touching.difference(&self.state.touching).copied().collect::<Vec<_>>(),
            ),
            (ContactPhase::Stopped, self.state.touching.difference(&touching).copied().collect()),
        ] {
            for (a, b) in pairs {
                let events_a = self
                    .state
                    .bodies
                    .get(&a)
                    .and_then(|body| body.collider)
                    .is_some_and(|c| c.events);
                let events_b = self
                    .state
                    .bodies
                    .get(&b)
                    .and_then(|body| body.collider)
                    .is_some_and(|c| c.events);
                if !(events_a || events_b) {
                    continue;
                }
                for (target, other) in [(a, b), (b, a)] {
                    let (point, normal) = match (phase, find(target), find(other)) {
                        (ContactPhase::Started, Some(t), Some(o)) => {
                            let normal = (t.3 - o.3).try_normalize().unwrap_or(Vec3::Y);
                            ((t.3 + o.3) * Scalar::HALF, normal)
                        }
                        _ => (Vec3::ZERO, Vec3::ZERO),
                    };
                    output.contacts.push(ContactEvent {
                        target,
                        other,
                        phase,
                        point,
                        normal,
                        impulse: Scalar::ZERO,
                    });
                }
            }
        }
        for &(a, b) in &touching {
            let (Some(ea), Some(eb)) = (find(a), find(b)) else { continue };
            let impulse = (ea.1.velocity.linear - eb.1.velocity.linear).length();
            for (target, other) in [(ea, eb), (eb, ea)] {
                if target.2.events && impulse > target.2.impact_threshold {
                    let normal = (target.3 - other.3).try_normalize().unwrap_or(Vec3::Y);
                    let point = (target.3 + other.3) * Scalar::HALF;
                    output.contacts.push(ContactEvent {
                        target: target.0,
                        other: other.0,
                        phase: ContactPhase::Impact,
                        point,
                        normal,
                        impulse,
                    });
                }
            }
        }
        for (phase, pairs) in [
            (
                ContactPhase::Started,
                sensing.difference(&self.state.sensing).copied().collect::<Vec<_>>(),
            ),
            (ContactPhase::Stopped, self.state.sensing.difference(&sensing).copied().collect()),
        ] {
            for (a, b) in pairs {
                output.triggers.push(TriggerEvent { target: a, other: b, phase });
                output.triggers.push(TriggerEvent { target: b, other: a, phase });
            }
        }
        self.state.touching = touching;
        self.state.sensing = sensing;
        self.mesh_contacts(&colliders, output);
    }

    /// Pairs of a body's bounding sphere and a bound mesh, reported to the body alone: a
    /// sensor's as triggers, a solid collider's under its own `events` and threshold, with
    /// the mesh's key as `other`. A fixed collider and a mesh are no pair.
    fn mesh_contacts(
        &mut self,
        colliders: &[(StableKey, Body, Collider, Vec3, Scalar)],
        output: &mut StepOutput,
    ) {
        let mut on_mesh = BTreeSet::new();
        for &(key, body, collider, centre, radius) in colliders {
            if body.kind() == BodyType::Fixed {
                continue;
            }
            for (&mesh, bound) in &self.collisions {
                if interacts(collider.groups, bound.surface.groups)
                    && touches(bound, centre, radius)
                {
                    on_mesh.insert((key, mesh));
                }
            }
        }
        let find = |key: StableKey| colliders.iter().find(|entry| entry.0 == key).copied();
        for (phase, pairs) in [
            (
                ContactPhase::Started,
                on_mesh.difference(&self.state.on_mesh).copied().collect::<Vec<_>>(),
            ),
            (ContactPhase::Stopped, self.state.on_mesh.difference(&on_mesh).copied().collect()),
        ] {
            for (body, mesh) in pairs {
                let Some(collider) = self.state.bodies.get(&body).and_then(|held| held.collider)
                else {
                    continue;
                };
                if collider.sensor {
                    output.triggers.push(TriggerEvent { target: body, other: mesh, phase });
                    continue;
                }
                if !collider.events {
                    continue;
                }
                let (point, normal) = match (phase, find(body), self.collisions.get(&mesh)) {
                    (ContactPhase::Started, Some(entry), Some(bound)) => bound
                        .mesh
                        .cast_sphere(entry.3, entry.4, Vec3::Y, Scalar::ZERO)
                        .map_or((Vec3::ZERO, Vec3::Y), |hit| {
                            (hit.point, (entry.3 - hit.point).try_normalize().unwrap_or(Vec3::Y))
                        }),
                    _ => (Vec3::ZERO, Vec3::ZERO),
                };
                output.contacts.push(ContactEvent {
                    target: body,
                    other: mesh,
                    phase,
                    point,
                    normal,
                    impulse: Scalar::ZERO,
                });
            }
        }
        for &(body, mesh) in &on_mesh {
            let Some(entry) = find(body) else { continue };
            let impulse = entry.1.velocity.linear.length();
            if !entry.2.sensor && entry.2.events && impulse > entry.2.impact_threshold {
                output.contacts.push(ContactEvent {
                    target: body,
                    other: mesh,
                    phase: ContactPhase::Impact,
                    point: entry.3,
                    normal: Vec3::Y,
                    impulse,
                });
            }
        }
        self.state.on_mesh = on_mesh;
    }

    /// Replaces the state with the one `bytes` hold, each bound mesh they name taken from
    /// this fake under the same key with an equal version, or `NotFound` and nothing
    /// changed (`PhysicsBackend::restore`).
    fn restore_bytes(&mut self, bytes: &[u8]) -> Result<()> {
        let mut reader = Reader { bytes };
        let mut state = decode(&mut reader)?;
        let mut named = Vec::new();
        if !reader.bytes.is_empty() {
            for _ in 0..reader.u32()? {
                let key = reader.key()?;
                let version = MeshVersion::decode(reader.take()?)
                    .ok_or_else(|| invalid("not a mesh version"))?;
                named.push((key, version));
            }
            for _ in 0..reader.u32()? {
                state.on_mesh.insert((reader.key()?, reader.key()?));
            }
        }
        if !reader.bytes.is_empty() {
            return Err(invalid("trailing bytes after the fake's state"));
        }
        let mut collisions = BTreeMap::new();
        for (key, version) in named {
            match self.collisions.get(&key) {
                Some(bound) if bound.version == version => {
                    collisions.insert(key, bound.clone());
                }
                _ => {
                    return Err(Error::new(
                        ErrorKind::NotFound,
                        "the bytes name a collision the fake does not hold",
                    ));
                }
            }
        }
        self.state = state;
        self.collisions = collisions;
        Ok(())
    }
}

/// Whether a query admits the bound mesh of `key`: not excluded, and its groups interact
/// with the filter's. A mesh is solid, so `sensors` plays no part.
fn admits_mesh(filter: &QueryFilter, key: StableKey, bound: &Bound) -> bool {
    filter.exclude != Some(key) && interacts(filter.groups, bound.surface.groups)
}

/// Whether a sphere at `centre` of `radius` touches a triangle of the mesh.
fn touches(bound: &Bound, centre: Vec3, radius: Scalar) -> bool {
    bound.mesh.cast_sphere(centre, radius, Vec3::Y, Scalar::ZERO).is_some()
}

// ---- The test builder ----

/// The test builder: the triangles kept as a list, every cast a walk of it in order, the
/// hash over the list as given. The fake binds its structure and no other.
pub struct Listed;

impl MeshBuilder for Listed {
    fn build(&self, source: MeshSource) -> Result<Arc<dyn BuiltMesh>> {
        let mut bytes = Vec::new();
        for vertex in &source.vertices {
            bytes.extend_from_slice(vertex.to_canonical_bytes().as_ref());
        }
        for corner in source.triangles.iter().flatten() {
            bytes.extend_from_slice(&corner.to_le_bytes());
        }
        let triangles = source
            .triangles
            .iter()
            .map(|triangle| triangle.map(|corner| source.vertices[corner as usize]))
            .collect();
        Ok(Arc::new(ListedMesh { triangles, hash: xxh64(&bytes, 0) }))
    }
}

/// What [`Listed`] builds: each triangle's three points, in the source's order.
pub struct ListedMesh {
    triangles: Vec<[Vec3; 3]>,
    hash: u64,
}

/// How far outside a triangle's edges a hit still counts, in the units of the test: a ray
/// onto a shared edge or vertex hits one of the triangles that share it.
const EDGE: Scalar = Scalar::from_f64(1e-12);

impl BuiltMesh for ListedMesh {
    fn cast_ray(&self, ray: &Ray) -> Option<MeshHit> {
        let mut best: Option<MeshHit> = None;
        for &triangle in &self.triangles {
            let Some((distance, normal)) = ray_triangle(ray.origin, ray.direction, triangle) else {
                continue;
            };
            if distance <= ray.max_distance && best.is_none_or(|hit| distance < hit.distance) {
                let point = ray.origin + ray.direction * distance;
                best = Some(MeshHit { distance, point, normal });
            }
        }
        best
    }

    fn cast_sphere(
        &self,
        center: Vec3,
        radius: Scalar,
        direction: Vec3,
        max_distance: Scalar,
    ) -> Option<MeshHit> {
        let mut best: Option<(Scalar, Vec3)> = None;
        for &triangle in &self.triangles {
            let Some((distance, point)) = sphere_triangle(center, radius, direction, triangle)
            else {
                continue;
            };
            if distance <= max_distance && best.is_none_or(|(least, _)| distance < least) {
                best = Some((distance, point));
            }
        }
        best.map(|(distance, point)| {
            let normal =
                (center + direction * distance - point).try_normalize().unwrap_or(-direction);
            MeshHit { distance, point, normal }
        })
    }

    fn structure_hash(&self) -> u64 {
        self.hash
    }
}

/// Where along the unit `direction` from `origin` the triangle is hit, from either side,
/// and its unit normal on the ray's side (Moller and Trumbore).
fn ray_triangle(origin: Vec3, direction: Vec3, [a, b, c]: [Vec3; 3]) -> Option<(Scalar, Vec3)> {
    let (e1, e2) = (b - a, c - a);
    let p = direction.cross(e2);
    let det = e1.dot(p);
    if det == Scalar::ZERO {
        return None;
    }
    let s = origin - a;
    let u = s.dot(p) / det;
    let q = s.cross(e1);
    let v = direction.dot(q) / det;
    if u < -EDGE || v < -EDGE || u + v > Scalar::ONE + EDGE {
        return None;
    }
    let t = e2.dot(q) / det;
    if t < Scalar::ZERO {
        return None;
    }
    let normal = e1.cross(e2).try_normalize()?;
    Some((t, if normal.dot(direction) > Scalar::ZERO { -normal } else { normal }))
}

/// The point of the triangle nearest `p` (Ericson, "Real-Time Collision Detection", 5.1.5).
fn closest_point(p: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= Scalar::ZERO && d2 <= Scalar::ZERO {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= Scalar::ZERO && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= Scalar::ZERO && d1 >= Scalar::ZERO && d3 <= Scalar::ZERO {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= Scalar::ZERO && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= Scalar::ZERO && d2 >= Scalar::ZERO && d6 <= Scalar::ZERO {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= Scalar::ZERO && d4 - d3 >= Scalar::ZERO && d5 - d6 >= Scalar::ZERO {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let scale = Scalar::ONE / (va + vb + vc);
    a + ab * (vb * scale) + ac * (vc * scale)
}

/// The first contact of a sphere of `radius` at `center` moving along the unit
/// `direction` with the triangle, as (distance, point): zero if it starts touching,
/// otherwise the least over the face, the three edges and the three corners.
fn sphere_triangle(
    center: Vec3,
    radius: Scalar,
    direction: Vec3,
    triangle: [Vec3; 3],
) -> Option<(Scalar, Vec3)> {
    let nearest = closest_point(center, triangle);
    if (center - nearest).length_squared() <= radius * radius {
        return Some((Scalar::ZERO, nearest));
    }
    let [a, b, c] = triangle;
    let mut found = Vec::new();
    if let Some(normal) = (b - a).cross(c - a).try_normalize() {
        let side = normal.dot(center - a);
        let normal = if side < Scalar::ZERO { -normal } else { normal };
        let approach = -normal.dot(direction);
        if approach > Scalar::ZERO {
            let distance = (side.abs() - radius) / approach;
            let point = center + direction * distance - normal * radius;
            let inside = [(a, b), (b, c), (c, a)]
                .iter()
                .all(|&(from, to)| (to - from).cross(point - from).dot(normal) >= -EDGE);
            if distance >= Scalar::ZERO && inside {
                found.push((distance, point));
            }
        }
    }
    for (from, to) in [(a, b), (b, c), (c, a)] {
        found.extend(sphere_segment(center, radius, direction, from, to));
    }
    for corner in triangle {
        found.extend(sphere_point(center, radius, direction, corner));
    }
    found.into_iter().reduce(|best, next| if next.0 < best.0 { next } else { best })
}

/// The first contact of the moving sphere with the segment's inside, if any.
fn sphere_segment(
    center: Vec3,
    radius: Scalar,
    direction: Vec3,
    from: Vec3,
    to: Vec3,
) -> Option<(Scalar, Vec3)> {
    let axis = to - from;
    let length_squared = axis.length_squared();
    let across = |v: Vec3| v - axis * (v.dot(axis) / length_squared);
    let (start, moving) = (across(center - from), across(direction));
    let a = moving.dot(moving);
    if a == Scalar::ZERO {
        return None;
    }
    let b = start.dot(moving);
    let c = start.dot(start) - radius * radius;
    let discriminant = b * b - a * c;
    if discriminant < Scalar::ZERO {
        return None;
    }
    let distance = (-b - discriminant.sqrt()) / a;
    let along = (center + direction * distance - from).dot(axis) / length_squared;
    (distance >= Scalar::ZERO && along >= Scalar::ZERO && along <= Scalar::ONE)
        .then(|| (distance, from + axis * along))
}

/// The first contact of the moving sphere with a point, if any.
fn sphere_point(
    center: Vec3,
    radius: Scalar,
    direction: Vec3,
    point: Vec3,
) -> Option<(Scalar, Vec3)> {
    let offset = center - point;
    let b = offset.dot(direction);
    let c = offset.dot(offset) - radius * radius;
    let discriminant = b * b - c;
    if discriminant < Scalar::ZERO {
        return None;
    }
    let distance = -b - discriminant.sqrt();
    (distance >= Scalar::ZERO).then_some((distance, point))
}

// ---- The snapshot bytes: the state, field by field, canonical little-endian ----

fn encode(state: &State, collisions: &BTreeMap<StableKey, Bound>, out: &mut Vec<u8>) {
    let mut w = Writer { out };
    w.u32(state.next_handle);
    w.u32(state.bodies.len() as u32);
    for (&key, body) in &state.bodies {
        w.key(key);
        w.u32(body.handle);
        w.flag(body.body.is_some());
        if let Some(rigid) = &body.body {
            w.rigid_body(rigid);
        }
        w.flag(body.collider.is_some());
        if let Some(collider) = &body.collider {
            w.collider(collider);
        }
        w.transform(&body.transform);
        w.velocity(&body.velocity);
        w.flag(body.frozen);
        w.flag(body.target.is_some());
        if let Some(target) = &body.target {
            w.transform(target);
        }
        w.flag(body.placed);
        w.flag(body.awake);
    }
    w.u32(state.joints.len() as u32);
    for (&key, joint) in &state.joints {
        w.key(key);
        w.u32(joint.handle);
        w.u8(joint.kind as u8);
        w.key(joint.body_a);
        w.key(joint.body_b);
    }
    for pairs in [&state.touching, &state.sensing] {
        w.u32(pairs.len() as u32);
        for &(a, b) in pairs {
            w.key(a);
            w.key(b);
        }
    }
    // Nothing while no mesh is bound, so such a world's bytes are what they were before
    // the fake bound meshes.
    if collisions.is_empty() {
        return;
    }
    w.u32(collisions.len() as u32);
    for (&key, bound) in collisions {
        w.key(key);
        w.out.extend_from_slice(&bound.version.encode());
    }
    w.u32(state.on_mesh.len() as u32);
    for &(body, mesh) in &state.on_mesh {
        w.key(body);
        w.key(mesh);
    }
}

fn decode(r: &mut Reader<'_>) -> Result<State> {
    let mut state = State { next_handle: r.u32()?, ..State::default() };
    for _ in 0..r.u32()? {
        let key = r.key()?;
        let handle = r.u32()?;
        let body = if r.flag()? { Some(r.rigid_body()?) } else { None };
        let collider = if r.flag()? { Some(r.collider()?) } else { None };
        let transform = r.transform()?;
        let velocity = r.velocity()?;
        let frozen = r.flag()?;
        let target = if r.flag()? { Some(r.transform()?) } else { None };
        let placed = r.flag()?;
        let awake = r.flag()?;
        let body =
            Body { handle, body, collider, transform, velocity, frozen, target, placed, awake };
        state.bodies.insert(key, body);
    }
    for _ in 0..r.u32()? {
        let key = r.key()?;
        let handle = r.u32()?;
        let kind = match r.u8()? {
            0 => JointKind::Fixed,
            1 => JointKind::Spherical,
            2 => JointKind::Revolute,
            3 => JointKind::Prismatic,
            _ => return Err(invalid("not a joint kind")),
        };
        let joint = JointRow { handle, kind, body_a: r.key()?, body_b: r.key()? };
        state.joints.insert(key, joint);
    }
    for pairs in [&mut state.touching, &mut state.sensing] {
        for _ in 0..r.u32()? {
            pairs.insert((r.key()?, r.key()?));
        }
    }
    Ok(state)
}

struct Writer<'a> {
    out: &'a mut Vec<u8>,
}

impl Writer<'_> {
    fn u8(&mut self, value: u8) {
        self.out.push(value);
    }

    fn flag(&mut self, value: bool) {
        self.u8(u8::from(value));
    }

    fn u32(&mut self, value: u32) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }

    fn scalar(&mut self, value: Scalar) {
        self.out.extend_from_slice(&value.to_canonical_bytes());
    }

    fn vec3(&mut self, value: Vec3) {
        self.out.extend_from_slice(value.to_canonical_bytes().as_ref());
    }

    fn quat(&mut self, value: Quat) {
        self.out.extend_from_slice(value.to_canonical_bytes().as_ref());
    }

    fn key(&mut self, key: StableKey) {
        match key {
            StableKey::Net(net) => {
                self.u8(1);
                self.out.extend_from_slice(&net.to_bits().to_le_bytes());
            }
            StableKey::Predicted(predicted) => {
                self.u8(2);
                self.u32(predicted.player.0);
                self.u32(predicted.input_tick.0);
                self.u32(predicted.ordinal);
            }
            StableKey::Placeholder(_) => unreachable!("a placeholder never reaches the backend"),
        }
    }

    fn transform(&mut self, value: &Transform) {
        self.vec3(value.translation);
        self.quat(value.rotation);
    }

    fn velocity(&mut self, value: &Velocity) {
        self.vec3(value.linear);
        self.vec3(value.angular);
    }

    fn rigid_body(&mut self, value: &RigidBody) {
        for scalar in [value.mass, value.linear_damping, value.angular_damping, value.gravity_scale]
        {
            self.scalar(scalar);
        }
        self.u8(value.body_type as u8);
        self.u8(value.locked_axes);
        self.flag(value.can_sleep);
    }

    fn collider(&mut self, value: &Collider) {
        self.vec3(value.shape.half_extents);
        self.scalar(value.shape.radius);
        self.u8(value.shape.kind as u8);
        self.vec3(value.offset);
        self.quat(value.rotation);
        for scalar in [value.friction, value.restitution, value.density, value.impact_threshold] {
            self.scalar(scalar);
        }
        self.u32(value.groups.membership);
        self.u32(value.groups.filter);
        self.flag(value.sensor);
        self.flag(value.events);
        self.out.extend_from_slice(&value.material.to_le_bytes());
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        if self.bytes.len() < N {
            return Err(invalid("the fake's snapshot ends early"));
        }
        let (head, rest) = self.bytes.split_at(N);
        self.bytes = rest;
        Ok(head.try_into().expect("N bytes"))
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take::<1>()?[0])
    }

    fn flag(&mut self) -> Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(invalid("not a flag")),
        }
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take()?))
    }

    fn scalar(&mut self) -> Result<Scalar> {
        Ok(Scalar::from_canonical_bytes(self.take()?))
    }

    fn vec3(&mut self) -> Result<Vec3> {
        Ok(Vec3::new(self.scalar()?, self.scalar()?, self.scalar()?))
    }

    fn quat(&mut self) -> Result<Quat> {
        Ok(Quat::new(self.scalar()?, self.scalar()?, self.scalar()?, self.scalar()?))
    }

    fn key(&mut self) -> Result<StableKey> {
        match self.u8()? {
            1 => {
                let bits = u64::from_le_bytes(self.take()?);
                NetId::from_bits(bits).map(StableKey::Net).ok_or_else(|| invalid("not a NetId"))
            }
            2 => Ok(StableKey::Predicted(PredictionKey {
                player: PlayerId(self.u32()?),
                input_tick: Tick(self.u32()?),
                ordinal: self.u32()?,
            })),
            _ => Err(invalid("not a key")),
        }
    }

    fn transform(&mut self) -> Result<Transform> {
        Ok(Transform::new(self.vec3()?, self.quat()?))
    }

    fn velocity(&mut self) -> Result<Velocity> {
        Ok(Velocity { linear: self.vec3()?, angular: self.vec3()? })
    }

    fn body_type(&mut self) -> Result<BodyType> {
        match self.u8()? {
            0 => Ok(BodyType::Dynamic),
            1 => Ok(BodyType::Kinematic),
            2 => Ok(BodyType::Fixed),
            _ => Err(invalid("not a body type")),
        }
    }

    fn rigid_body(&mut self) -> Result<RigidBody> {
        let mut body = RigidBody::dynamic();
        body.mass = self.scalar()?;
        body.linear_damping = self.scalar()?;
        body.angular_damping = self.scalar()?;
        body.gravity_scale = self.scalar()?;
        body.body_type = self.body_type()?;
        body.locked_axes = self.u8()?;
        body.can_sleep = self.flag()?;
        Ok(body)
    }

    fn collider(&mut self) -> Result<Collider> {
        let half_extents = self.vec3()?;
        let radius = self.scalar()?;
        let mut shape = match self.u8()? {
            0 => Shape::sphere(radius),
            1 => Shape::capsule(half_extents.y, radius),
            2 => Shape::cuboid(half_extents),
            _ => return Err(invalid("not a shape kind")),
        };
        shape.half_extents = half_extents;
        shape.radius = radius;
        let mut collider = Collider::new(shape);
        collider.offset = self.vec3()?;
        collider.rotation = self.quat()?;
        collider.friction = self.scalar()?;
        collider.restitution = self.scalar()?;
        collider.density = self.scalar()?;
        collider.impact_threshold = self.scalar()?;
        collider.groups = CollisionGroups::new(self.u32()?, self.u32()?);
        collider.sensor = self.flag()?;
        collider.events = self.flag()?;
        collider.material = u16::from_le_bytes(self.take()?);
        Ok(collider)
    }
}
