//! The validity run against the test backend (`README.md`, "Validity"): the fake applies
//! this crate's rules and nothing of its own, so the run that holds
//! `lactose-physics-rapier` to them holds the fake too, and a test written against the
//! fake sees what a real backend does with a refused value. And the run against backends
//! that break the rules, one way each: every one of them fails it. The run of a body put in
//! or made kinematic (`README.md`, "Bodies") likewise, against the fake and against backends
//! that report such a body wrongly.

#![forbid(unsafe_code)]

use crate::common;

use std::collections::{BTreeMap, BTreeSet};

use common::fake::{CallLog, Fake};
use lactose_core::{Result, StableKey, Tick};
use lactose_math::{Quat, Scalar, Vec3};
use lactose_physics_api::conformance::{kinematic_velocity, validity};
use lactose_physics_api::{
    BodyDesc, BodyHandle, BodyState, BodyType, Collider, Invalid, Joint, JointHandle, JointKind,
    PhysicsBackend, PhysicsCommand, QueryFilter, Ray, RayHit, RigidBody, Rule, Shape, ShapeHit,
    StepInput, StepOutput, Transform, Velocity,
};

#[test]
fn the_fake_holds_to_the_validity_rules_under_every_pool_size() {
    for threads in [1, 4] {
        let fake = Fake::new(CallLog::default()).with_threads(threads);
        validity(Box::new(fake)).unwrap_or_else(|error| panic!("{threads} threads: {error}"));
    }
}

/// One way a backend breaks the rules. A backend that skips a check is the fake with the
/// value it would have let through made valid first (`fix`), so the fake accepts what the
/// deviant would.
#[derive(Clone, Copy)]
enum Deviation {
    /// Skips a check of `RigidBody::validate`, at `create_body` and `set_body`.
    Body(fn(&mut RigidBody)),
    /// Skips a check of `Collider::validate`, at `create_body` and `set_collider`.
    Collider(fn(&mut Collider)),
    /// Skips a check of `Joint::validate`.
    Joint(fn(&mut Joint)),
    /// Skips a check of `PhysicsCommand::validate`.
    Command(fn(&mut PhysicsCommand)),
    /// Refuses a collider the rules accept.
    OwnCollider(fn(&Collider) -> bool),
    /// Refuses a joint the rules accept.
    OwnJoint(fn(&Joint) -> bool),
    /// Checks a description's velocity, collider, body and transform, in that order.
    ReversedDescription,
    /// Checks a collider's coefficients for sign before its shape.
    BoundsBeforeShape,
    /// Checks a joint's value before the same-body rule.
    ValueBeforeSameBody,
    /// Steps a `dt` or gravity the step-input rule refuses, as a valid one.
    AnyStepInput,
    /// Answers a ray whose `max_distance` is not finite, as one of a hundred.
    AnyReach,
    /// Drops every command of a step that holds one the rules refuse.
    WholeStepDropped,
    /// Drops the velocity a kinematic body of a simulated region is put in with, and so
    /// never reports the body for it.
    PutInUnreported,
    /// Does not report a kinematic body that stands as it is thawed.
    ThawUnreported,
    /// Reports a kinematic body thawed with no velocity.
    EveryThaw,
    /// Does not report a body that stands as `set_body` makes it kinematic, where it was
    /// put in with a type and a velocity of which this is true.
    MadeKinematicUnreported(fn(Option<BodyType>, Option<Velocity>) -> bool),
    /// Reports every body put in with a velocity in the first step.
    EveryBodyPutIn,
    /// Reports a kinematic body put in with a velocity as moving with it.
    GivenVelocity,
    /// Reports a kinematic body put in with a velocity from what its bytes leave out.
    OutsideTheBytes,
}

struct Deviant {
    inner: Fake,
    deviation: Deviation,
    /// The bodies put in with a velocity, as a step that believed their rows would report
    /// them. In no snapshot.
    given: Vec<BodyState>,
    /// The type and the velocity each body was put in with.
    put_in: BTreeMap<StableKey, (Option<BodyType>, Option<Velocity>)>,
    /// The bodies never reported at rest.
    silent: BTreeSet<StableKey>,
}

/// The fake but for `deviation`.
fn deviant(deviation: Deviation) -> Box<dyn PhysicsBackend> {
    Box::new(Deviant {
        inner: Fake::new(CallLog::default()),
        deviation,
        given: Vec::new(),
        put_in: BTreeMap::new(),
        silent: BTreeSet::new(),
    })
}

fn finite_or(value: &mut Scalar, valid: Scalar) {
    if !value.is_finite() {
        *value = valid;
    }
}

impl Deviant {
    fn body(&self, body: &RigidBody) -> RigidBody {
        let mut body = *body;
        if let Deviation::Body(fix) = self.deviation {
            fix(&mut body);
        }
        body
    }

    fn collider(&self, collider: &Collider) -> Result<Collider> {
        let mut collider = *collider;
        match self.deviation {
            Deviation::Collider(fix) => fix(&mut collider),
            // An own rule refuses only what the rules accept: the predicate runs first.
            Deviation::OwnCollider(refuses) if refuses(&collider) => {
                collider.validate()?;
                return Err(Invalid { field: "Collider::friction", rule: Rule::Finite }.into());
            }
            Deviation::BoundsBeforeShape => {
                let coefficients = [
                    ("Collider::friction", collider.friction),
                    ("Collider::restitution", collider.restitution),
                    ("Collider::density", collider.density),
                    ("Collider::impact_threshold", collider.impact_threshold),
                ];
                for (field, value) in coefficients {
                    if value.is_nan() || value < Scalar::ZERO {
                        return Err(Invalid { field, rule: Rule::NonNegative }.into());
                    }
                }
            }
            _ => {}
        }
        Ok(collider)
    }
}

impl PhysicsBackend for Deviant {
    fn create_body(&mut self, key: StableKey, desc: &BodyDesc<'_>) -> Result<BodyHandle> {
        if let Deviation::ReversedDescription = self.deviation {
            if let Some(velocity) = desc.velocity {
                velocity.validate()?;
            }
            if let Some(collider) = desc.collider {
                collider.validate()?;
            }
            if let Some(body) = &desc.body {
                body.validate()?;
            }
            desc.transform.validate()?;
        }
        let body = desc.body.map(|body| self.body(&body));
        let collider = desc.collider.map(|collider| self.collider(collider)).transpose()?;
        let mut desc = BodyDesc { body, collider: collider.as_ref(), ..*desc };
        let kinematic = desc.body.is_some_and(|body| body.body_type == BodyType::Kinematic);
        let (transform, teleported) = (*desc.transform, false);
        let body_type = desc.body.map(|body| body.body_type);
        self.put_in.insert(key, (body_type, desc.velocity.copied()));
        match self.deviation {
            Deviation::PutInUnreported if kinematic && !desc.frozen => desc.velocity = None,
            Deviation::EveryBodyPutIn if desc.velocity.is_some() => {
                let velocity = Velocity::ZERO;
                self.given.push(BodyState { key, transform, velocity, teleported });
            }
            Deviation::GivenVelocity | Deviation::OutsideTheBytes if kinematic && !desc.frozen => {
                if let Some(&velocity) = desc.velocity.filter(|given| **given != Velocity::ZERO) {
                    self.given.push(BodyState { key, transform, velocity, teleported });
                }
                desc.velocity = None;
            }
            _ => {}
        }
        self.inner.create_body(key, &desc)
    }
    fn remove_body(&mut self, key: StableKey) {
        self.inner.remove_body(key);
    }
    fn set_body(&mut self, key: StableKey, body: Option<&RigidBody>) {
        let body = body.map(|body| self.body(body));
        if let Deviation::MadeKinematicUnreported(which) = self.deviation
            && let Some(&(body_type, velocity)) = self.put_in.get(&key)
            && which(body_type, velocity)
        {
            self.silent.insert(key);
        }
        self.inner.set_body(key, body.as_ref());
    }
    fn set_collider(&mut self, key: StableKey, collider: Option<&Collider>) {
        if let Ok(collider) = collider.map(|collider| self.collider(collider)).transpose() {
            self.inner.set_collider(key, collider.as_ref());
        }
    }
    fn set_transform(&mut self, key: StableKey, transform: &Transform) {
        self.inner.set_transform(key, transform);
    }
    fn set_velocity(&mut self, key: StableKey, velocity: &Velocity) {
        self.inner.set_velocity(key, velocity);
    }
    fn set_frozen(&mut self, key: StableKey, frozen: bool) {
        match self.deviation {
            Deviation::ThawUnreported if !frozen => drop(self.silent.insert(key)),
            // The fake keeps what a frozen body is given, and reports it for its thaw.
            Deviation::EveryThaw if !frozen => {
                let moving = Velocity { linear: Vec3::Y, angular: Vec3::ZERO };
                self.inner.set_velocity(key, &moving);
            }
            // Reported for its thaw.
            Deviation::MadeKinematicUnreported(_) => drop(self.silent.remove(&key)),
            _ => {}
        }
        self.inner.set_frozen(key, frozen);
    }
    fn create_joint(
        &mut self,
        key: StableKey,
        joint: &Joint,
        body_a: StableKey,
        body_b: StableKey,
    ) -> Result<JointHandle> {
        let mut joint = *joint;
        match self.deviation {
            Deviation::Joint(fix) => fix(&mut joint),
            Deviation::OwnJoint(refuses) if refuses(&joint) => {
                joint.validate()?;
                return Err(Invalid { field: "Joint::anchor_a", rule: Rule::Finite }.into());
            }
            Deviation::ValueBeforeSameBody => joint.validate()?,
            _ => {}
        }
        self.inner.create_joint(key, &joint, body_a, body_b)
    }
    fn remove_joint(&mut self, key: StableKey) {
        self.inner.remove_joint(key);
    }
    fn step(&mut self, input: &StepInput<'_>, output: &mut StepOutput) {
        let mut commands = input.commands.to_vec();
        let mut input = *input;
        match self.deviation {
            Deviation::Command(fix) => commands.iter_mut().for_each(fix),
            Deviation::AnyStepInput => {
                finite_or(&mut input.dt, Scalar::from_f64(1.0 / 60.0));
                if input.dt <= Scalar::ZERO {
                    input.dt = Scalar::from_f64(1.0 / 60.0);
                }
                if !input.gravity.is_finite() {
                    input.gravity = Vec3::ZERO;
                }
            }
            Deviation::WholeStepDropped
                if commands.iter().any(|command| command.validate().is_err()) =>
            {
                commands.clear();
            }
            _ => {}
        }
        self.inner.step(&StepInput { commands: &commands, ..input }, output);
        let silent = |state: &BodyState| {
            self.silent.contains(&state.key) && state.velocity == Velocity::ZERO
        };
        output.bodies.retain(|state| !silent(state));
        match self.deviation {
            Deviation::EveryBodyPutIn if input.tick == Tick(1) => {
                let mut given = self.given.clone();
                given.retain(|state| output.bodies.iter().all(|other| other.key != state.key));
                output.bodies.extend(given);
            }
            Deviation::GivenVelocity if input.tick == Tick(1) => {
                output.bodies.extend(&self.given);
            }
            Deviation::OutsideTheBytes => {
                let at_rest = |state| BodyState { velocity: Velocity::ZERO, ..state };
                output.bodies.extend(self.given.drain(..).map(at_rest));
            }
            _ => {}
        }
    }
    fn identity(&self) -> String {
        self.inner.identity()
    }
    fn snapshot(&self, out: &mut Vec<u8>) -> Result<()> {
        self.inner.snapshot(out)
    }
    fn restore(&mut self, bytes: &[u8]) -> Result<()> {
        self.inner.restore(bytes)
    }
    fn cast_ray(&self, ray: &Ray, filter: &QueryFilter) -> Option<RayHit> {
        let mut ray = *ray;
        if let Deviation::AnyReach = self.deviation {
            finite_or(&mut ray.max_distance, Scalar::from_i32(100));
        }
        self.inner.cast_ray(&ray, filter)
    }
    fn cast_shape(
        &self,
        shape: &Shape,
        pose: &Transform,
        direction: Vec3,
        max_distance: Scalar,
        filter: &QueryFilter,
    ) -> Option<ShapeHit> {
        self.inner.cast_shape(shape, pose, direction, max_distance, filter)
    }
    fn overlap(
        &self,
        shape: &Shape,
        pose: &Transform,
        filter: &QueryFilter,
        hits: &mut Vec<StableKey>,
    ) {
        self.inner.overlap(shape, pose, filter, hits);
    }
}

/// Review round 1 of D135 (S1, S2, M1, M2): backends that break the rules and passed the
/// validity run as it was. Each one now fails it.
#[test]
fn a_backend_that_breaks_the_rules_fails_the_validity_run() {
    let control = deviant(Deviation::Body(|_| {}));
    validity(control).expect("the wrapper alone passes the run");
    let deviations: [(&str, &str, Deviation); 25] = [
        (
            "skips the finite check on linear_damping",
            "create_body with a NaN linear damping:",
            Deviation::Body(|b| {
                finite_or(&mut b.linear_damping, Scalar::ZERO);
            }),
        ),
        (
            "skips the finite check on angular_damping",
            "create_body with a NaN angular damping:",
            Deviation::Body(|b| {
                finite_or(&mut b.angular_damping, Scalar::ZERO);
            }),
        ),
        (
            "skips the finite check on Shape::radius",
            "create_body with an infinite sphere radius:",
            Deviation::Collider(|c| {
                finite_or(&mut c.shape.radius, Scalar::ONE);
            }),
        ),
        (
            "skips the finite check on Collider::rotation",
            "create_body with an infinite collider rotation component:",
            Deviation::Collider(|c| {
                if !c.rotation.is_finite() {
                    c.rotation = Quat::IDENTITY;
                }
            }),
        ),
        (
            "skips the finite check on friction",
            "create_body with an infinite friction:",
            Deviation::Collider(|c| {
                finite_or(&mut c.friction, Scalar::HALF);
            }),
        ),
        (
            "skips the finite check on restitution",
            "create_body with an infinite restitution:",
            Deviation::Collider(|c| {
                finite_or(&mut c.restitution, Scalar::HALF);
            }),
        ),
        (
            "skips the finite check on density",
            "create_body with an infinite density:",
            Deviation::Collider(|c| {
                finite_or(&mut c.density, Scalar::HALF);
            }),
        ),
        (
            "skips the finite check on impact_threshold",
            "create_body with an infinite impact threshold:",
            Deviation::Collider(|c| {
                finite_or(&mut c.impact_threshold, Scalar::HALF);
            }),
        ),
        (
            "skips the positive check on a cuboid's x",
            "create_body with a zero cuboid x extent:",
            Deviation::Collider(|c| {
                if c.shape.half_extents.x == Scalar::ZERO {
                    c.shape.half_extents.x = Scalar::ONE;
                }
            }),
        ),
        (
            "skips the positive check on a cuboid's z",
            "create_body with a zero cuboid z extent:",
            Deviation::Collider(|c| {
                if c.shape.half_extents.z == Scalar::ZERO {
                    c.shape.half_extents.z = Scalar::ONE;
                }
            }),
        ),
        (
            "skips the finite check on anchor_b",
            "create_joint with a NaN anchor_b:",
            Deviation::Joint(|j| {
                if !j.anchor_b.is_finite() {
                    j.anchor_b = Vec3::ZERO;
                }
            }),
        ),
        (
            "skips the finite check on a fixed joint's axis",
            "create_joint with a NaN axis on a fixed joint:",
            Deviation::Joint(|j| {
                if j.kind == JointKind::Fixed && !j.axis.is_finite() {
                    j.axis = Vec3::ZERO;
                }
            }),
        ),
        (
            "skips the finite check on an unlimited limit_min",
            "create_joint with a NaN limit_min on an unlimited joint:",
            Deviation::Joint(|j| {
                if !j.limited {
                    finite_or(&mut j.limit_min, Scalar::ZERO);
                }
            }),
        ),
        (
            "refuses only the exact zero axis",
            "create_joint with a revolute axis whose square underflows:",
            Deviation::Joint(|j| {
                if j.axis != Vec3::ZERO && j.axis.is_finite() {
                    j.axis = Vec3::X;
                }
            }),
        ),
        (
            "takes an axis try_normalize takes, a subnormal square included",
            "create_joint with a revolute axis whose square is subnormal:",
            Deviation::Joint(|j| {
                if j.axis.is_finite() && j.axis.try_normalize().is_some() {
                    j.axis = Vec3::X;
                }
            }),
        ),
        (
            "skips the finite check on ApplyImpulseAt's impulse",
            "a step with a NaN impulse at a finite point before a valid impulse:",
            Deviation::Command(|command| {
                if let PhysicsCommand::ApplyImpulseAt { impulse, .. } = command
                    && !impulse.is_finite()
                {
                    *impulse = Vec3::X;
                }
            }),
        ),
        (
            "refuses a friction above 1e6",
            "create_body with a friction of 1e300:",
            Deviation::OwnCollider(|c| c.friction > Scalar::from_f64(1e6)),
        ),
        (
            "refuses a limited fixed or spherical joint",
            "create_joint with a limited fixed joint:",
            Deviation::OwnJoint(|j| {
                j.limited && matches!(j.kind, JointKind::Fixed | JointKind::Spherical)
            }),
        ),
        (
            "refuses an anchor farther than 1e6",
            "create_joint with anchors at 1e300:",
            Deviation::OwnJoint(|j| {
                j.anchor_a.length() > Scalar::from_f64(1e6)
                    || j.anchor_b.length() > Scalar::from_f64(1e6)
            }),
        ),
        (
            "checks a description in reverse",
            "create_body with a negative mass and a NaN velocity:",
            Deviation::ReversedDescription,
        ),
        (
            "checks a collider's coefficients before its shape",
            "create_body with a zero sphere radius and a NaN friction:",
            Deviation::BoundsBeforeShape,
        ),
        (
            "checks a joint's value before the same-body rule",
            "create_joint between a body and itself with a zero revolute axis:",
            Deviation::ValueBeforeSameBody,
        ),
        ("steps any dt and gravity", "a step with a zero dt:", Deviation::AnyStepInput),
        ("answers a ray of any reach", "a ray with a NaN max_distance:", Deviation::AnyReach),
        (
            "drops a whole step for one refused command",
            "a step with a NaN impulse before a valid impulse:",
            Deviation::WholeStepDropped,
        ),
    ];
    for (what, row, deviation) in deviations {
        let Err(error) = validity(deviant(deviation)) else {
            panic!("a backend that {what} passes the run");
        };
        // The row the deviation is meant to fail at, so that a row removed or weakened is
        // seen here and not covered by another row failing for an unrelated reason.
        let error = error.to_string();
        assert!(error.contains(row), "a backend that {what} fails elsewhere: {error}");
    }
}

#[test]
fn the_fake_reports_a_kinematic_body_given_a_velocity_under_every_pool_size() {
    for threads in [1, 4] {
        let fake = Fake::new(CallLog::default()).with_threads(threads);
        kinematic_velocity(Box::new(fake))
            .unwrap_or_else(|error| panic!("{threads} threads: {error}"));
    }
}

#[test]
fn a_backend_that_reports_a_given_velocity_wrongly_fails_the_run() {
    let control = deviant(Deviation::Body(|_| {}));
    kinematic_velocity(control).expect("the wrapper alone passes the run");
    let deviations = [
        (
            "the first step: a kinematic body put in with a velocity is not reported once:",
            Deviation::PutInUnreported,
        ),
        (
            "the step after a thaw: a kinematic body thawed is not reported once:",
            Deviation::ThawUnreported,
        ),
        ("the step after a thaw: reported for no reason:", Deviation::EveryThaw),
        ("the first step: reported for no reason:", Deviation::EveryBodyPutIn),
        (
            "the first step: a kinematic body put in with a velocity is reported as",
            Deviation::GivenVelocity,
        ),
        ("tick 1: reported", Deviation::OutsideTheBytes),
        (
            "the step after a change of type: a fixed body made kinematic is not reported once:",
            Deviation::MadeKinematicUnreported(|_, _| true),
        ),
        (
            "the step after a change of type: a collider alone made kinematic is not reported",
            Deviation::MadeKinematicUnreported(|body_type, _| body_type.is_none()),
        ),
        (
            "a fixed body with no velocity made kinematic is not reported once:",
            Deviation::MadeKinematicUnreported(|_, velocity| velocity.is_none()),
        ),
        (
            "the step after a change of type: a dynamic body made kinematic is not reported",
            Deviation::MadeKinematicUnreported(|body_type, _| body_type == Some(BodyType::Dynamic)),
        ),
    ];
    for (row, deviation) in deviations {
        let Err(error) = kinematic_velocity(deviant(deviation)) else {
            panic!("a backend passes the run that should fail with: {row}");
        };
        let error = error.to_string();
        assert!(error.contains(row), "fails elsewhere than at {row}: {error}");
    }
}
