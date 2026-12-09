//! Contact and trigger events (architecture section 6.1): what the step emits for the
//! readers of `Stage::Post`, indexed by the entity they are for.

use lactose_core::StableKey;
use lactose_ecs::Event;
use lactose_math::{Scalar, Vec3};

/// What a contact event reports about a pair. Pairs that go on touching below the impact
/// threshold emit nothing: a resting contact is found with a query.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum ContactPhase {
    /// The pair began touching during this tick's step. The solver may report it for a
    /// speculative contact a little before the bodies meet, with an impulse near zero: a
    /// damage rule reads [`Impact`](Self::Impact), not this.
    Started,
    /// The normal impulse the solver applied to the pair during this tick's step exceeded
    /// [`Collider::impact_threshold`](crate::Collider::impact_threshold) of the target's
    /// own collider, which has [`events`](crate::Collider::events) set: an impact, or a
    /// sustained crush. Emitted in every such step, whether or not the pair started or
    /// stopped in it, and never to a target whose collider has no `events`. Rapier's
    /// `ContactForceEvent`, whose force threshold the backend converts.
    Impact,
    /// The pair stopped touching during this tick's step.
    Stopped,
}

/// Two solid colliders started touching, stopped touching, or pressed harder than the
/// target's impact threshold. `Started` and `Stopped` are emitted to both sides of a pair
/// if either of its colliders has [`Collider::events`](crate::Collider::events) set;
/// `Impact` is emitted to a target only if the target's own collider has it. Twice per
/// pair for the first two, once for each body as `target`, so
/// `Events<ContactEvent>::for_target(key)` finds every contact of `key`'s entity. The step
/// emits a tick's events in ascending (`target`, `other`, `phase`) order, whatever order
/// the backend reported them in; at most one event per (`target`, `other`, `phase`) per
/// tick. A pair of a body and a region's collision (`README.md`, "A region's collision") is
/// a pair with a collider that has no `events` and is no entity: its events go to the
/// body alone, once, with `other` the collision's key.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ContactEvent {
    /// The entity the event is for.
    pub target: StableKey,
    /// The entity it touched, or the key of the region's collision it touched
    /// ([`Physics::collision_region`](crate::Physics::collision_region) tells which).
    pub other: StableKey,
    /// Started, impact or stopped.
    pub phase: ContactPhase,
    /// A contact point in world space; zero when stopped.
    pub point: Vec3,
    /// The contact normal, pointing out of `other` towards `target`; zero when stopped.
    pub normal: Vec3,
    /// The total impulse the solver applied along the normal during the step, in mass units
    /// times units per second; zero when stopped, near zero for a speculative start.
    pub impulse: Scalar,
}

impl Event for ContactEvent {
    fn target(&self) -> StableKey {
        self.target
    }
}

/// A sensor collider and another collider started or stopped overlapping. Emitted for a
/// pair only if at least one of its colliders has [`Collider::events`](crate::Collider::events)
/// set, which a sensor has by default; twice per pair, once for each entity as `target`,
/// in ascending (`target`, `other`, `phase`) order after the tick's contact events, at
/// most one per (`target`, `other`, `phase`) per tick. The phase is never
/// [`Impact`](ContactPhase::Impact). A sensor that overlaps a region's collision is such a
/// pair with a collider that is no sensor, has no `events` and is no entity: the event
/// goes to the sensor's entity alone, with `other` the collision's key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TriggerEvent {
    /// The entity the event is for.
    pub target: StableKey,
    /// The entity it overlapped, or the key of the region's collision it overlapped.
    pub other: StableKey,
    /// Started or stopped.
    pub phase: ContactPhase,
}

impl Event for TriggerEvent {
    fn target(&self) -> StableKey {
        self.target
    }
}
