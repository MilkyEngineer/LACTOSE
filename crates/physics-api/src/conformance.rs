//! The conformance suite a backend's test crate runs (architecture sections 10 and 20):
//! the snapshot-and-restore run that `lactose-physics-rapier` must pass before this crate
//! is frozen, as a function so that every backend runs the same scene under every layout,
//! and the [`validity`] run that holds a backend to the rules of `README.md`, "Validity",
//! on the rows it lists.
//!
//! ```no_run
//! use lactose_ecs::{Executor, LayoutConfig};
//! use lactose_physics_api::conformance::snapshot_restore;
//! use lactose_physics_api::{PhysicsBackend, PhysicsConfig};
//!
//! # fn backend(_threads: u32) -> Box<dyn PhysicsBackend> { unimplemented!() }
//! # fn main() -> lactose_core::Result<()> {
//! let executor = Executor::builder().build()?;
//! // The backend's test builds its pool outside the boundary, here with one thread and
//! // with several, under the production layout and under SOUR's, and requires every
//! // report equal.
//! let layout = LayoutConfig::default();
//! let one = snapshot_restore(&executor, backend(1), PhysicsConfig::default(), layout)?;
//! let many = snapshot_restore(&executor, backend(4), PhysicsConfig::default(), layout)?;
//! assert_eq!(one, many);
//! # Ok(()) }
//! ```

use std::sync::Arc;

use lactose_core::{EntityRef, Error, ErrorKind, NetId, PlayerId, Result, StableKey, Tick, xxh64};
use lactose_ecs::{
    ChannelWriter, ClaimedBy, Commands, Executor, LayoutConfig, Mut, OwnedBy, RegionConfig,
    RegionId, RegionMode, Res, StableKeyOf, SystemSet, World, WorldKind, system,
};
use lactose_math::{Quat, Scalar, Vec3};
use lactose_sim::{
    CurrentTick, Registration, Simulation, SimulationBuilder, Stage, TickInput, TypeTable,
};

use crate::backend::{BodyDesc, BodyState, PhysicsBackend, StepInput, StepOutput};
use crate::collision::{CollisionMesh, MeshBuilder};
use crate::command::{PhysicsCommand, PhysicsCommands, PhysicsExt};
use crate::components::{
    BodyHandle, BodyType, Collider, Joint, JointHandle, JointKind, RigidBody, Shape, Transform,
    Velocity, locked_axes,
};
use crate::query::{QueryFilter, Ray};
use crate::service::{
    PhysicsConfig, copy_and_backend_bytes, register_types, restore, setup, snapshot,
};
use crate::systems::register_systems;
use crate::validity::Invalid;

/// How many ticks the run simulates.
pub const TICKS: u32 = 10;

/// The tick after which the snapshot is taken.
pub const SNAPSHOT_TICK: u32 = 3;

/// How many dynamic bodies the scene drops.
pub const BODIES: u32 = 64;

/// What [`snapshot_restore`] records. Two reports from backends that differ only in their
/// pool's thread count, from two layouts, or from two architectures are equal.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ConformanceReport {
    /// `Simulation::hash` after each of the [`TICKS`] ticks of the first run.
    pub first: Vec<(Tick, u64)>,
    /// `Simulation::hash` after each tick from [`SNAPSHOT_TICK`] + 1 to [`TICKS`] of the
    /// run resumed from the snapshot. Equal, tick for tick, to the tail of `first`.
    pub resumed: Vec<(Tick, u64)>,
    /// [`PhysicsSnapshot::size_in_bytes`](crate::PhysicsSnapshot::size_in_bytes) at
    /// [`SNAPSHOT_TICK`]: the bytes the backend writes of its world there, not what the
    /// snapshot's copy weighs.
    pub snapshot_bytes: usize,
    /// [`PhysicsSnapshot::hash`](crate::PhysicsSnapshot::hash) of a snapshot taken after
    /// tick [`TICKS`] of the first run and of the resumed run. SOUR records the first
    /// (`lactose-physics-rapier`'s `the_conformance_run`); it was equal across linux-x64,
    /// windows-x64 and macos-arm64 in nightly 43703297881. The run reports the two and does
    /// not require them equal; `lactose-physics-rapier`'s conformance test does.
    pub physics_hash: (u64, u64),
}

/// Runs ten ticks, snapshots at three, restores and re-runs, and requires the hash equal
/// at every tick after the restore (architecture section 10), with `backend` behind this
/// crate's three systems in a `Prediction` world under `Directed` region control and the
/// storage `layout` (SOUR's `harness::layout_mode`, or the production default).
///
/// The scene, written so that the restore has pending work of every kind to carry: one
/// region created directly, a fixed cuboid floor (a `Collider` row), [`BODIES`] dynamic
/// spheres of unit radius spawned directly with `Net` keys and a `ClaimedBy` for player
/// one in a stack that topples, with an impulse each recorded through the channel on the
/// first tick; two bones as kinematic bodies and a limited spherical `Joint` row between
/// them, driven by `Transform` writes from a kernel; and a proxy, a `RigidBody` row
/// without a claim. An exclusive `Stage::Input` system after `sim`'s `sets::INPUT` calls
/// `World::set_input_tick(player one, tick)` every tick, and the `Stage::Post` spawn at
/// tick [`SNAPSHOT_TICK`] comes from a kernel on a claimed body, so the spawn is predicted
/// rather than dropped; the same `Stage::Post` system despawns a body and writes a
/// `Transform` through `cmd.set`, so the snapshot point holds pending log entries and
/// pending keys, and the simulation kernel records an impulse at the tick after it, which
/// the re-simulated tick records again. After the restore a kernel writes a `Velocity`
/// through `Mut`, records a command, switches a bone to dynamic through `Mut<RigidBody>`,
/// and the region is frozen for one tick and thawed; every write, command, freeze and thaw
/// described as after the restore happens at the same ticks in the first run. Every step
/// takes `TickInput::default()` (the mode changes go through `world_mut`, tests only).
/// After tick [`SNAPSHOT_TICK`] a `World::snapshot` and a [`snapshot`] are
/// taken; after tick [`TICKS`] both are restored, through the backend's
/// [`restore_copy`](PhysicsBackend::restore_copy), and the run continues to [`TICKS`]
/// again. After every tick of both runs, and after the restore, a further snapshot's copy
/// must encode the bytes the backend's [`snapshot`](PhysicsBackend::snapshot) writes then,
/// with its size and hash theirs (D143). Driven with `Executor::block_on`, so it is called
/// from a test's main thread.
///
/// Fails with `InvalidData` naming the first tick whose hash differs or whose copy is not
/// the backend's bytes, or if the world reports a layout other than `layout`, so that a
/// SOUR test may record `layout` as the one its run applied; with what building the
/// simulation fails with; and as a step, a copy or a restore fails.
pub fn snapshot_restore(
    executor: &Executor,
    backend: Box<dyn PhysicsBackend>,
    config: PhysicsConfig,
    layout: LayoutConfig,
) -> Result<ConformanceReport> {
    let mut types = TypeTable::new();
    register_types(&mut types)?;
    let mut simulation = SimulationBuilder::new(WorldKind::Prediction, types)
        .layout(layout)
        .setup(move |world| setup(world, backend, config))
        .systems(register_systems)
        .systems(register_scene)
        .build()?;
    let built = *simulation.world().layout();
    if built != layout {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("the world reports the layout {built:?}, not {layout:?}"),
        ));
    }
    spawn_scene(simulation.world_mut())?;

    let mut first = Vec::new();
    let mut saved = None;
    for tick in 1..=TICKS {
        simulation = step(executor, simulation, tick)?;
        first.push((simulation.tick(), simulation.hash()?));
        copy_is_the_bytes(simulation.world(), "first")?;
        if tick == SNAPSHOT_TICK {
            saved = Some((simulation.world().snapshot(), snapshot(simulation.world())?));
        }
    }
    let first_physics = snapshot(simulation.world())?;
    let (world_snapshot, physics_snapshot) = saved.expect("the run passes the snapshot tick");
    simulation.world_mut().restore(&world_snapshot)?;
    restore(simulation.world_mut(), &physics_snapshot)?;
    copy_is_the_bytes(simulation.world(), "restored")?;

    let mut resumed = Vec::new();
    for tick in SNAPSHOT_TICK + 1..=TICKS {
        simulation = step(executor, simulation, tick)?;
        resumed.push((simulation.tick(), simulation.hash()?));
        copy_is_the_bytes(simulation.world(), "resumed")?;
    }
    let resumed_physics = snapshot(simulation.world())?;
    for (&(tick, first_hash), &(_, resumed_hash)) in
        first[SNAPSHOT_TICK as usize..].iter().zip(&resumed)
    {
        if first_hash != resumed_hash {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!(
                    "the world hash after tick {} of the resumed run differs from the first \
                     run's: {resumed_hash:#018x} against {first_hash:#018x}",
                    tick.0
                ),
            ));
        }
    }
    Ok(ConformanceReport {
        first,
        resumed,
        snapshot_bytes: physics_snapshot.size_in_bytes(),
        physics_hash: (first_physics.hash(), resumed_physics.hash()),
    })
}

/// The obligation [`PhysicsBackend::copy`] states: a [`snapshot`](crate::snapshot) of
/// `world` holds a copy whose bytes are the ones the backend writes now, and whose size and
/// hash are theirs. `InvalidData` names the run and the tick otherwise.
fn copy_is_the_bytes(world: &World, run: &str) -> Result<()> {
    let taken = snapshot(world)?;
    let (copied, written) = copy_and_backend_bytes(world, &taken)?;
    let fail = |what: &str| {
        Err(Error::new(
            ErrorKind::InvalidData,
            format!("after tick {} of the {run} run, {what}", world.tick().0),
        ))
    };
    if copied != written {
        return fail("the copy's bytes differ from the backend's");
    }
    if taken.size_in_bytes() != written.len() || taken.hash() != xxh64(&written, 0) {
        return fail("the snapshot's size or hash is not its bytes'");
    }
    Ok(())
}

/// The obligation [`PhysicsBackend::snapshot`] states for the bytes of the empty world,
/// which [`setup`] keeps and the sync restores whenever it has removed every body (D124):
/// that they restore to a world that steps as a newly built one does. In a `Server` world
/// under `Directed` region control and the storage `layout`, a backend from `new_backend`
/// creates and steps a floor, a leaning stack of spheres and two jointed boxes for a few
/// ticks; every row is despawned, so the sync removes every body and restores those bytes;
/// the scene is spawned again and run. A second backend from `new_backend`, in a world built
/// at the tick the scene was spawned again, runs the same scene. Returns the world hashes
/// after each tick of the scene, the two worlds' being equal, and requires the handle rows
/// equal at the end, so a backend that keeps state outside its bytes (a handle counter, an
/// arena's free list, a warm start) fails here rather than in a reload.
///
/// Fails with `InvalidData` naming the first tick whose hash differs, or the first key
/// whose handle row does, with what building the simulation fails with, and as a step
/// fails.
pub fn empty_restore(
    executor: &Executor,
    new_backend: &dyn Fn() -> Box<dyn PhysicsBackend>,
    config: PhysicsConfig,
    layout: LayoutConfig,
) -> Result<Vec<(Tick, u64)>> {
    let build = |tick: Tick| -> Result<Simulation> {
        let mut types = TypeTable::new();
        register_types(&mut types)?;
        let backend = new_backend();
        let mut simulation = SimulationBuilder::new(WorldKind::Server, types)
            .layout(layout)
            .tick(tick)
            .setup(move |world| setup(world, backend, config))
            .systems(register_systems)
            .build()?;
        let region = RegionConfig { id: REGION, seed: 7, mode: RegionMode::Simulated };
        simulation.world_mut().create_region(region)?;
        Ok(simulation)
    };
    let run = |mut simulation: Simulation, ticks: u32, hashes: &mut Vec<(Tick, u64)>| {
        for _ in 0..ticks {
            simulation = executor.block_on(simulation.step(executor, TickInput::default()))?;
            hashes.push((simulation.tick(), simulation.hash()?));
        }
        Ok::<_, Error>(simulation)
    };

    let mut used = build(Tick(0))?;
    let keys = spawn_reload_scene(used.world_mut())?;
    used = run(used, WARM_TICKS, &mut Vec::new())?;
    for &key in &keys {
        used.world_mut().despawn(key)?;
    }
    used = run(used, 1, &mut Vec::new())?;
    spawn_reload_scene(used.world_mut())?;
    let mut fresh = build(used.tick())?;
    spawn_reload_scene(fresh.world_mut())?;

    let (mut ours, mut theirs) = (Vec::new(), Vec::new());
    let used = run(used, TICKS, &mut ours)?;
    let fresh = run(fresh, TICKS, &mut theirs)?;
    if let Some((&(tick, hash), &(_, fresh_hash))) =
        ours.iter().zip(&theirs).find(|(ours, theirs)| ours != theirs)
    {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!(
                "the world hash after tick {} of the emptied backend differs from a new \
                 backend's: {hash:#018x} against {fresh_hash:#018x}",
                tick.0
            ),
        ));
    }
    let handles = |world: &World, key: StableKey| {
        (world.get::<BodyHandle>(key).copied(), world.get::<JointHandle>(key).copied())
    };
    if let Some(&key) =
        keys.iter().find(|&&key| handles(used.world(), key) != handles(fresh.world(), key))
    {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("the emptied backend's handle row for {key:?} differs from a new backend's"),
        ));
    }
    Ok(ours)
}

/// How many ticks [`empty_restore`]'s first backend steps the scene before it is emptied.
const WARM_TICKS: u32 = 20;

/// [`empty_restore`]'s scene in `REGION`: a fixed floor, a stack of spheres resting on it
/// and on each other, leaning so that it topples, and two boxes under a fixed joint. The
/// keys, joint last.
fn spawn_reload_scene(world: &mut World) -> Result<Vec<StableKey>> {
    let floor = Shape::cuboid(Vec3::new(Scalar::from_i32(50), Scalar::ONE, Scalar::from_i32(50)));
    let floor_at = Transform::at(Vec3::new(Scalar::ZERO, -Scalar::ONE, Scalar::ZERO));
    world.spawn(FLOOR, REGION, (floor_at, Collider::new(floor)))?;
    let mut keys = vec![FLOOR];
    for index in 0..8 {
        let lean = scalar(0.1) * Scalar::from_u32(index);
        let height = Scalar::HALF + Scalar::from_u32(index);
        let at = Transform::at(Vec3::new(lean, height, Scalar::ZERO));
        let ball = Collider::new(Shape::sphere(Scalar::HALF));
        world.spawn(sphere(index), REGION, (at, Velocity::ZERO, RigidBody::dynamic(), ball))?;
        keys.push(sphere(index));
    }
    for (key, x) in [(BONE_A, 4), (BONE_B, 5)] {
        let at = Transform::at(Vec3::new(Scalar::from_i32(x), Scalar::HALF, Scalar::ZERO));
        let cube = Collider::new(Shape::cuboid(Vec3::ONE * scalar(0.4)));
        world.spawn(key, REGION, (at, Velocity::ZERO, RigidBody::dynamic(), cube))?;
        keys.push(key);
    }
    let joint = Joint::new(JointKind::Fixed, BONE_A, BONE_B)
        .with_anchors(Vec3::X * Scalar::HALF, -Vec3::X * Scalar::HALF);
    world.spawn(JOINT, REGION, (joint,))?;
    keys.push(JOINT);
    Ok(keys)
}

// ---- The scene ----

const REGION: RegionId = RegionId(1);
const PLAYER: PlayerId = PlayerId(1);
/// The tick before whose step the region is frozen; it is thawed before the next one.
const FREEZE_TICK: u32 = 7;
/// The tick whose kernel writes a velocity and records a command.
const VELOCITY_TICK: u32 = 5;
/// The tick whose kernel switches a bone to dynamic.
const LIMP_TICK: u32 = 6;

const fn key(n: u64) -> StableKey {
    StableKey::Net(NetId::cooked(n))
}

const FLOOR: StableKey = key(1);
const BONE_A: StableKey = key(2);
const BONE_B: StableKey = key(3);
const JOINT: StableKey = key(4);
const PROXY: StableKey = key(5);

/// The `index`th sphere of the stack.
const fn sphere(index: u32) -> StableKey {
    key(100 + index as u64)
}

fn sphere_index(key: StableKey) -> Option<u32> {
    (0..BODIES).find(|&index| sphere(index) == key)
}

fn scalar(value: f64) -> Scalar {
    Scalar::from_f64(value)
}

fn spawn_scene(world: &mut World) -> Result<()> {
    world.create_region(RegionConfig { id: REGION, seed: 7, mode: RegionMode::Simulated })?;
    let floor = Shape::cuboid(Vec3::new(Scalar::from_i32(50), Scalar::ONE, Scalar::from_i32(50)));
    world.spawn(FLOOR, REGION, (Transform::IDENTITY, Collider::new(floor)))?;
    let claim = ClaimedBy { player: PLAYER };
    for index in 0..BODIES {
        // A stack leaning a little more with every sphere, so it topples.
        let lean = scalar(0.05) * Scalar::from_u32(index);
        let height = scalar(2.0) + scalar(2.0) * Scalar::from_u32(index);
        world.spawn(
            sphere(index),
            REGION,
            (
                Transform::at(Vec3::new(lean, height, Scalar::ZERO)),
                Velocity::ZERO,
                RigidBody::dynamic(),
                Collider::new(Shape::sphere(Scalar::ONE)),
                claim,
            ),
        )?;
    }
    let bone = Collider::new(Shape::capsule(Scalar::HALF, scalar(0.1)));
    for (key, x) in [(BONE_A, 10), (BONE_B, 11)] {
        let at = Transform::at(Vec3::new(Scalar::from_i32(x), Scalar::TWO, Scalar::ZERO));
        world.spawn(key, REGION, (at, RigidBody::kinematic(), bone, claim))?;
    }
    let joint = Joint::new(JointKind::Spherical, BONE_A, BONE_B)
        .with_anchors(Vec3::X * Scalar::HALF, -Vec3::X * Scalar::HALF)
        .with_limits(-Scalar::ONE, Scalar::ONE);
    world.spawn(JOINT, REGION, (joint, OwnedBy { owner: EntityRef::new(BONE_A) }))?;
    let proxy = Transform::at(Vec3::new(Scalar::from_i32(-10), Scalar::TWO, Scalar::ZERO));
    world.spawn(
        PROXY,
        REGION,
        (proxy, RigidBody::dynamic(), Collider::new(Shape::cuboid(Vec3::ONE))),
    )?;
    Ok(())
}

/// One step of the scene: the mode changes through `world_mut`, then the step.
fn step(executor: &Executor, mut simulation: Simulation, tick: u32) -> Result<Simulation> {
    if tick == FREEZE_TICK {
        simulation.world_mut().set_region_mode(REGION, RegionMode::Frozen)?;
    } else if tick == FREEZE_TICK + 1 {
        simulation.world_mut().set_region_mode(REGION, RegionMode::Simulated)?;
    }
    Ok(executor.block_on(simulation.step(executor, TickInput::default()))?)
}

fn register_scene(registration: &mut Registration) {
    registration.stage(Stage::Input).sets(&[&INPUT_TICK_SET]).add(&INPUT_TICK);
    registration.stage(Stage::Simulation).add(&DRIVE);
    registration.stage(Stage::Post).add(&REACT);
}

static INPUT_TICK_SET: SystemSet =
    SystemSet::new("physics_api::conformance::input_tick_set").after(&[&lactose_sim::sets::INPUT]);

/// Player one has an input tick every tick, so a spawn from a claimed body is predicted.
#[system(
    name = "physics_api::conformance::input_tick",
    worlds = [server, prediction],
    exclusive,
    in_set = INPUT_TICK_SET
)]
fn input_tick(world: &mut World) {
    let tick = world.tick();
    world.set_input_tick(PLAYER, tick);
}

/// The simulation stage's kernel: the first tick's impulses, the bones driven by
/// `Transform` writes, the impulse of the tick after the snapshot, recorded again when that
/// tick is re-simulated, and the post-restore velocity write, command and limp bone.
#[system(name = "physics_api::conformance::drive", worlds = [server, prediction])]
fn drive(
    physics: ChannelWriter<PhysicsCommands>,
    key: StableKeyOf,
    now: Res<CurrentTick>,
    pos: Mut<Transform>,
    body: Mut<RigidBody>,
    vel: Option<Mut<Velocity>>,
) {
    let (tick, key) = (now.get().0, *key);
    if tick == 1
        && let Some(index) = sphere_index(key)
    {
        let push =
            Vec3::new(Scalar::from_u32(index % 5), Scalar::ZERO, Scalar::from_u32(index % 3));
        physics.apply_impulse(key, push);
    }
    if tick == SNAPSHOT_TICK + 1 && key == sphere(0) {
        physics.apply_impulse(sphere(3), Vec3::X);
    }
    if key == BONE_A || key == BONE_B {
        pos.translation.y = Scalar::TWO + scalar(0.1) * Scalar::from_u32(tick % 7);
    }
    if tick == VELOCITY_TICK && key == sphere(4) {
        if let Some(vel) = vel.as_mut() {
            vel.linear.x = Scalar::from_i32(3);
        }
        physics.apply_torque_impulse(sphere(5), Vec3::Y);
    }
    if tick == LIMP_TICK && key == BONE_A {
        body.body_type = BodyType::Dynamic;
    }
}

/// The post stage's kernel at the snapshot tick, on a claimed body: a predicted spawn, a
/// despawn and a `Transform` written through `cmd.set`, all left for the next tick's sync
/// when the snapshot is taken. It records no command: a writer of the physics channel
/// after the step is a schedule build error (D126).
#[system(name = "physics_api::conformance::react", worlds = [server, prediction], writes = [Transform])]
fn react(cmd: Commands, key: StableKeyOf, now: Res<CurrentTick>, body: &RigidBody) {
    if now.get().0 != SNAPSHOT_TICK || *key != sphere(0) {
        return;
    }
    let at = Transform::at(Vec3::new(Scalar::from_i32(20), Scalar::TWO, Scalar::ZERO));
    cmd.spawn((at, Velocity::ZERO, *body, Collider::new(Shape::sphere(Scalar::HALF))));
    cmd.despawn(sphere(1));
    cmd.set(sphere(2), Transform::at(Vec3::new(Scalar::from_i32(-20), Scalar::TWO, Scalar::ZERO)));
}

// ---- The validity run ----

/// The message a backend refuses a joint between a body and itself with (`README.md`,
/// "Validity"), before it reads the joint's value.
const SAME_BODY: &str = "a joint between a body and itself";

/// The bytes of `backend`'s world.
fn bytes(backend: &dyn PhysicsBackend) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    backend.snapshot(&mut out)?;
    Ok(out)
}

fn mismatch(what: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidData, what.into())
}

/// What a creating call must have done with a value it refuses: returned an
/// `InvalidData` error whose message is `expected`.
fn refused_as(what: &str, result: Result<()>, expected: &str) -> Result<()> {
    match result {
        Ok(()) => Err(mismatch(format!("{what}: accepted, but the rules refuse it: {expected}"))),
        Err(error) if error.kind() != ErrorKind::InvalidData => {
            Err(mismatch(format!("{what}: refused with {:?}, not InvalidData", error.kind())))
        }
        Err(error) if error.message() != expected => Err(mismatch(format!(
            "{what}: refused with the message {:?}, not the rules' {expected:?}",
            error.message()
        ))),
        Err(_) => Ok(()),
    }
}

/// The message of the `Invalid` the rules answer for a row the table says they refuse.
fn expected(what: &str, answer: core::result::Result<(), Invalid>) -> Result<String> {
    match answer {
        Ok(()) => Err(mismatch(format!("{what}: the rules accept it"))),
        Err(invalid) => Ok(invalid.to_string()),
    }
}

/// The description of a dynamic body with `collider` at `transform`, at rest.
fn described<'a>(transform: &'a Transform, collider: &'a Collider) -> BodyDesc<'a> {
    BodyDesc {
        body: Some(RigidBody::dynamic()),
        collider: Some(collider),
        transform,
        velocity: None,
        frozen: false,
    }
}

fn vec(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(scalar(x), scalar(y), scalar(z))
}

/// One edit of a valid value that breaks a rule.
type Edit<T> = fn(&mut T);

/// A rotation about nothing whose squared length is one plus `off`.
fn off_unit(off: f64) -> Quat {
    Quat::new(Scalar::ZERO, Scalar::ZERO, Scalar::ZERO, scalar((1.0 + off).sqrt()))
}

/// A step under no gravity at the fixed delta.
fn quiet(tick: u32, commands: &[PhysicsCommand]) -> StepInput<'_> {
    StepInput { tick: Tick(tick), dt: scalar(1.0 / 60.0), gravity: Vec3::ZERO, commands }
}

/// Restores `start`, steps once under no gravity with `commands`, and answers the bytes
/// after the step and the bodies it reported, by key.
fn step_from(
    backend: &mut dyn PhysicsBackend,
    start: &[u8],
    commands: &[PhysicsCommand],
) -> Result<(Vec<u8>, Vec<BodyState>)> {
    backend.restore(start)?;
    let mut output = StepOutput::default();
    backend.step(&quiet(2, commands), &mut output);
    output.bodies.sort_by_key(|state| state.key);
    Ok((bytes(backend)?, output.bodies))
}

/// Holds `backend` to the validity rules (`README.md`, "Validity"; D135) on the rows of
/// one table: what the rules refuse in it, the backend refuses or ignores with the rules'
/// message and without touching its world, and what they accept in it, it accepts. The
/// backend is driven directly, with no world, so a backend's test crate calls it once per
/// pool size.
///
/// The table breaks every check of every predicate at least once: each scalar's finite
/// check with a NaN, or with an infinity where a bound alone would pass it; each bound;
/// the unit rotation; the direction with a zero, an underflowing and a subnormal squared
/// length; the known bits and the order of limits. For `Transform`, `RigidBody`,
/// `Collider`, `Joint` and `BodyDesc` it also breaks two checks in one value, so the order
/// the rules state is held where those rows test it. The run:
///
/// - Two dynamic spheres are created and the world's bytes taken. Every refused
///   [`Transform`], [`Velocity`], [`RigidBody`] and [`Collider`] goes through
///   `create_body` in the description of a third body (`InvalidData` with the `Invalid`'s
///   message) and through its `set_*` on the first sphere (ignored); a refused
///   [`BodyDesc`] through `create_body`; every refused [`Joint`] through `create_joint`
///   between the two spheres; a valid joint and a refused one between the first sphere and
///   itself, each refused with the same-body message whatever its value. After every call
///   the bytes equal those taken.
/// - The two spheres are stepped once under no gravity and the bytes taken. From those
///   bytes, restored each time, a step with a valid impulse on the first sphere differs
///   from a step with no command, and a step with a command [`PhysicsCommand::validate`]
///   refuses, followed by that impulse, leaves the bytes and the bodies reported equal to
///   those of the step with the impulse alone: the refused command is dropped, and
///   nothing else is.
/// - A step whose `dt` is zero, negative, NaN or infinite, or whose gravity is NaN or
///   infinite, reports nothing and leaves the bytes as they were, its valid command
///   included.
/// - Over that state, a ray, a shape cast and an overlap aimed at the first sphere answer
///   it, and each with a parameter the query rule refuses answers nothing: an origin
///   with a NaN or an infinite component, a direction that is not finite or has no
///   positive finite length, a `max_distance` that is NaN, infinite or negative, a shape
///   the predicates refuse, a pose with a NaN or an infinite component or off unit.
/// - Last, the edges the rules accept (a rotation off unit by half the tolerance, a
///   negated identity, a zero mass, a negative gravity scale, every axis locked, a capsule
///   of zero half height, zero coefficients, a restitution above one, a friction of
///   `1e300`, a fixed or spherical joint with a zero axis, a limited fixed joint, a
///   revolute joint about a scaled axis and about one whose squared length is barely
///   normal, anchors at `1e300`, equal limits) go through `create_body` and `create_joint`
///   and are accepted.
///
/// The run holds the rules on these rows, not on every value: a backend that deviates on a
/// value no row holds passes it. No row asks a query along a non-unit direction that
/// normalises: the rule leaves that answer unspecified, so a backend that refuses one
/// (`Rule::Direction` applied to a query, say) passes.
///
/// Fails with `InvalidData` naming the first row the backend treated otherwise.
pub fn validity(mut backend: Box<dyn PhysicsBackend>) -> Result<()> {
    let nan = vec(f64::NAN, 0.0, 0.0);
    let not_a_number = scalar(f64::NAN);
    let infinity = scalar(f64::INFINITY);
    let ball = Collider::new(Shape::sphere(Scalar::HALF));
    let edited_body = |edit: Edit<RigidBody>| {
        let mut body = RigidBody::dynamic();
        edit(&mut body);
        body
    };
    let edited_collider = |edit: Edit<Collider>| {
        let mut collider = ball;
        edit(&mut collider);
        collider
    };
    let (first, second, third, joint_key) = (sphere(0), sphere(1), sphere(2), sphere(3));
    let origin = Transform::at(vec(0.0, 5.0, 0.0));
    backend.create_body(first, &described(&origin, &ball))?;
    backend.create_body(second, &described(&Transform::at(vec(3.0, 5.0, 0.0)), &ball))?;
    let baseline = bytes(&*backend)?;
    let unchanged = |backend: &dyn PhysicsBackend, what: &str| -> Result<()> {
        if bytes(backend)? == baseline {
            Ok(())
        } else {
            Err(mismatch(format!("{what}: the refused call changed the backend's bytes")))
        }
    };

    let transforms = [
        ("a NaN translation", Transform::at(nan)),
        ("an infinite translation", Transform::at(vec(0.0, f64::INFINITY, 0.0))),
        (
            "a NaN rotation",
            Transform::new(
                Vec3::ZERO,
                Quat::new(not_a_number, Scalar::ZERO, Scalar::ZERO, Scalar::ONE),
            ),
        ),
        ("a rotation off unit by twice the tolerance", Transform::new(Vec3::ZERO, off_unit(2e-6))),
        (
            "a zero rotation",
            Transform::new(
                Vec3::ZERO,
                Quat::new(Scalar::ZERO, Scalar::ZERO, Scalar::ZERO, Scalar::ZERO),
            ),
        ),
        ("a NaN translation and a non-unit rotation", Transform::new(nan, off_unit(2e-6))),
    ];
    for (what, transform) in &transforms {
        let expected = expected(what, transform.validate())?;
        let create = format!("create_body with {what}");
        let result = backend.create_body(third, &described(transform, &ball)).map(|_| ());
        refused_as(&create, result, &expected)?;
        unchanged(&*backend, &create)?;
        backend.set_transform(first, transform);
        unchanged(&*backend, &format!("set_transform with {what}"))?;
    }

    let velocities = [
        ("a NaN linear velocity", Velocity { linear: nan, angular: Vec3::ZERO }),
        (
            "an infinite angular velocity",
            Velocity { linear: Vec3::ZERO, angular: vec(0.0, 0.0, f64::NEG_INFINITY) },
        ),
    ];
    for (what, velocity) in &velocities {
        let expected = expected(what, velocity.validate())?;
        let create = format!("create_body with {what}");
        let desc = BodyDesc { velocity: Some(velocity), ..described(&origin, &ball) };
        refused_as(&create, backend.create_body(third, &desc).map(|_| ()), &expected)?;
        unchanged(&*backend, &create)?;
        backend.set_velocity(first, velocity);
        unchanged(&*backend, &format!("set_velocity with {what}"))?;
    }

    let bodies: [(&str, Edit<RigidBody>); 9] = [
        ("a NaN mass", |b| b.mass = Scalar::from_f64(f64::NAN)),
        ("a NaN linear damping", |b| b.linear_damping = Scalar::from_f64(f64::NAN)),
        ("a NaN angular damping", |b| b.angular_damping = Scalar::from_f64(f64::NAN)),
        ("a NaN gravity scale", |b| b.gravity_scale = Scalar::from_f64(f64::NAN)),
        ("a negative mass", |b| b.mass = -Scalar::ONE),
        ("a negative linear damping", |b| b.linear_damping = -Scalar::HALF),
        ("a negative angular damping", |b| b.angular_damping = -Scalar::HALF),
        ("an unknown locked-axes bit", |b| b.locked_axes = 1 << 6),
        ("a negative mass and a NaN gravity scale", |b| {
            b.mass = -Scalar::ONE;
            b.gravity_scale = Scalar::from_f64(f64::NAN);
        }),
    ];
    for (what, edit) in bodies {
        let body = edited_body(edit);
        let expected = expected(what, body.validate())?;
        let create = format!("create_body with {what}");
        let desc = BodyDesc { body: Some(body), ..described(&origin, &ball) };
        refused_as(&create, backend.create_body(third, &desc).map(|_| ()), &expected)?;
        unchanged(&*backend, &create)?;
        backend.set_body(first, Some(&body));
        unchanged(&*backend, &format!("set_body with {what}"))?;
    }

    let colliders: [(&str, Edit<Collider>); 23] = [
        ("a zero sphere radius", |c| c.shape = Shape::sphere(Scalar::ZERO)),
        ("an infinite sphere radius", |c| {
            c.shape = Shape::sphere(Scalar::from_f64(f64::INFINITY));
        }),
        ("a NaN cuboid radius", |c| {
            c.shape = Shape::cuboid(Vec3::ONE);
            c.shape.radius = Scalar::from_f64(f64::NAN);
        }),
        ("a negative capsule radius", |c| c.shape = Shape::capsule(Scalar::HALF, -Scalar::ONE)),
        ("a negative capsule half height", |c| {
            c.shape = Shape::capsule(-Scalar::HALF, Scalar::ONE);
        }),
        ("a zero cuboid x extent", |c| {
            c.shape = Shape::cuboid(Vec3::new(Scalar::ZERO, Scalar::ONE, Scalar::ONE));
        }),
        ("a zero cuboid y extent", |c| {
            c.shape = Shape::cuboid(Vec3::new(Scalar::ONE, Scalar::ZERO, Scalar::ONE));
        }),
        ("a zero cuboid z extent", |c| {
            c.shape = Shape::cuboid(Vec3::new(Scalar::ONE, Scalar::ONE, Scalar::ZERO));
        }),
        ("a NaN in a shape field the kind does not read", |c| {
            c.shape.half_extents.x = Scalar::from_f64(f64::NAN);
        }),
        ("a NaN offset", |c| {
            c.offset = Vec3::new(Scalar::from_f64(f64::NAN), Scalar::ZERO, Scalar::ZERO);
        }),
        ("an infinite collider rotation component", |c| {
            let infinity = Scalar::from_f64(f64::INFINITY);
            c.rotation = Quat::new(Scalar::ZERO, infinity, Scalar::ZERO, Scalar::ONE);
        }),
        ("a non-unit collider rotation", |c| {
            c.rotation = Quat::new(Scalar::ZERO, Scalar::ZERO, Scalar::ZERO, Scalar::TWO);
        }),
        // Infinite, not NaN: a backend that bounds a coefficient from above, and checks
        // nothing finite, refuses an infinity with another message.
        ("an infinite friction", |c| c.friction = Scalar::from_f64(f64::INFINITY)),
        ("an infinite restitution", |c| c.restitution = Scalar::from_f64(f64::INFINITY)),
        ("an infinite density", |c| c.density = Scalar::from_f64(f64::INFINITY)),
        ("an infinite impact threshold", |c| {
            c.impact_threshold = Scalar::from_f64(f64::INFINITY);
        }),
        ("a negative friction", |c| c.friction = -Scalar::HALF),
        ("a negative restitution", |c| c.restitution = -Scalar::HALF),
        ("a negative density", |c| c.density = -Scalar::ONE),
        ("a negative impact threshold", |c| c.impact_threshold = -Scalar::ONE),
        ("a zero sphere radius and a NaN friction", |c| {
            c.shape = Shape::sphere(Scalar::ZERO);
            c.friction = Scalar::from_f64(f64::NAN);
        }),
        ("a non-unit rotation and a NaN impact threshold", |c| {
            c.rotation = Quat::new(Scalar::ZERO, Scalar::ZERO, Scalar::ZERO, Scalar::TWO);
            c.impact_threshold = Scalar::from_f64(f64::NAN);
        }),
        ("a negative density and an infinite offset", |c| {
            c.density = -Scalar::ONE;
            c.offset = Vec3::new(Scalar::ZERO, Scalar::from_f64(f64::INFINITY), Scalar::ZERO);
        }),
    ];
    for (what, edit) in colliders {
        let collider = edited_collider(edit);
        let expected = expected(what, collider.validate())?;
        let create = format!("create_body with {what}");
        let desc = BodyDesc { collider: Some(&collider), ..described(&origin, &ball) };
        refused_as(&create, backend.create_body(third, &desc).map(|_| ()), &expected)?;
        unchanged(&*backend, &create)?;
        backend.set_collider(first, Some(&collider));
        unchanged(&*backend, &format!("set_collider with {what}"))?;
    }

    let heavy = edited_body(|b| b.mass = -Scalar::ONE);
    let moving = Velocity { linear: nan, angular: Vec3::ZERO };
    let flat = Collider::new(Shape::sphere(Scalar::ZERO));
    let lost = Transform::at(nan);
    let descriptions = [
        (
            "a negative mass and a NaN velocity",
            BodyDesc { body: Some(heavy), velocity: Some(&moving), ..described(&origin, &ball) },
        ),
        ("a NaN translation and a zero sphere radius", described(&lost, &flat)),
        (
            "a zero sphere radius and a NaN velocity",
            BodyDesc { velocity: Some(&moving), ..described(&origin, &flat) },
        ),
    ];
    for (what, desc) in &descriptions {
        let expected = expected(what, desc.validate())?;
        let create = format!("create_body with {what}");
        refused_as(&create, backend.create_body(third, desc).map(|_| ()), &expected)?;
        unchanged(&*backend, &create)?;
    }

    let joint = |kind: JointKind| Joint::new(kind, first, second);
    let joints = [
        ("a NaN anchor_a", joint(JointKind::Spherical).with_anchors(nan, Vec3::ZERO)),
        ("a NaN anchor_b", joint(JointKind::Spherical).with_anchors(Vec3::ZERO, nan)),
        ("a NaN axis on a fixed joint", joint(JointKind::Fixed).with_axis(nan)),
        ("a zero revolute axis", joint(JointKind::Revolute).with_axis(Vec3::ZERO)),
        ("a zero prismatic axis", joint(JointKind::Prismatic).with_axis(Vec3::ZERO)),
        (
            "a revolute axis whose square underflows",
            joint(JointKind::Revolute).with_axis(vec(1e-200, 0.0, 0.0)),
        ),
        (
            "a revolute axis whose square is subnormal",
            joint(JointKind::Revolute).with_axis(vec(0.0, 1.6e-162, 0.0)),
        ),
        (
            "reversed limits on a fixed joint",
            joint(JointKind::Fixed).with_limits(Scalar::HALF, -Scalar::HALF),
        ),
        (
            "reversed limits on a spherical joint",
            joint(JointKind::Spherical).with_limits(Scalar::HALF, -Scalar::HALF),
        ),
        (
            "reversed limits on a revolute joint",
            joint(JointKind::Revolute).with_limits(Scalar::HALF, -Scalar::HALF),
        ),
        ("a NaN limit_min on an unlimited joint", {
            let mut unlimited = joint(JointKind::Fixed);
            unlimited.limit_min = Scalar::from_f64(f64::NAN);
            unlimited
        }),
        ("a NaN limit_max on an unlimited joint", {
            let mut unlimited = joint(JointKind::Fixed);
            unlimited.limit_max = Scalar::from_f64(f64::NAN);
            unlimited
        }),
        (
            "a zero revolute axis and reversed limits",
            joint(JointKind::Revolute)
                .with_axis(Vec3::ZERO)
                .with_limits(Scalar::HALF, -Scalar::HALF),
        ),
    ];
    for (what, value) in &joints {
        let expected = expected(what, value.validate())?;
        let create = format!("create_joint with {what}");
        let result = backend.create_joint(joint_key, value, first, second).map(|_| ());
        refused_as(&create, result, &expected)?;
        unchanged(&*backend, &create)?;
    }
    let same_body = [
        ("a valid joint", Joint::new(JointKind::Fixed, first, first)),
        (
            "a zero revolute axis",
            Joint::new(JointKind::Revolute, first, first).with_axis(Vec3::ZERO),
        ),
    ];
    for (what, value) in &same_body {
        let create = format!("create_joint between a body and itself with {what}");
        let result = backend.create_joint(joint_key, value, first, first).map(|_| ());
        refused_as(&create, result, SAME_BODY)?;
        unchanged(&*backend, &create)?;
    }

    let mut output = StepOutput::default();
    backend.step(&quiet(1, &[]), &mut output);
    let stepped = bytes(&*backend)?;
    let push = PhysicsCommand::ApplyImpulse { body: first, impulse: Vec3::X };
    if let Err(invalid) = push.validate() {
        return Err(mismatch(format!("a valid impulse: the rules refuse it: {invalid}")));
    }
    let (pushed, pushed_bodies) = step_from(&mut *backend, &stepped, &[push])?;
    if step_from(&mut *backend, &stepped, &[])?.0 == pushed {
        return Err(mismatch("a step with a valid impulse: the command was dropped"));
    }
    let commands = [
        ("a NaN impulse", PhysicsCommand::ApplyImpulse { body: first, impulse: nan }),
        (
            "a NaN impulse at a finite point",
            PhysicsCommand::ApplyImpulseAt { body: first, impulse: nan, point: Vec3::ZERO },
        ),
        (
            "a NaN point",
            PhysicsCommand::ApplyImpulseAt { body: first, impulse: Vec3::X, point: nan },
        ),
        ("a NaN torque impulse", PhysicsCommand::ApplyTorqueImpulse { body: first, torque: nan }),
        ("a NaN force", PhysicsCommand::ApplyForce { body: first, force: nan }),
        ("a NaN torque", PhysicsCommand::ApplyTorque { body: first, torque: nan }),
        (
            "a teleport to a NaN",
            PhysicsCommand::Teleport { body: first, transform: Transform::at(nan) },
        ),
        (
            "a teleport with a non-unit rotation",
            PhysicsCommand::Teleport {
                body: first,
                transform: Transform::new(Vec3::ZERO, off_unit(2e-6)),
            },
        ),
    ];
    for (what, command) in commands {
        expected(what, command.validate())?;
        let (after, reported) = step_from(&mut *backend, &stepped, &[command, push])?;
        if after != pushed || reported != pushed_bodies {
            return Err(mismatch(format!(
                "a step with {what} before a valid impulse: not the step with the impulse \
                 alone, so the refused command was not dropped alone"
            )));
        }
    }
    step_from(&mut *backend, &stepped, &[])?;

    let fixed_dt = scalar(1.0 / 60.0);
    let inputs = [
        ("a zero dt", Scalar::ZERO, Vec3::ZERO),
        ("a negative dt", -fixed_dt, Vec3::ZERO),
        ("a NaN dt", not_a_number, Vec3::ZERO),
        ("an infinite dt", infinity, Vec3::ZERO),
        ("a NaN gravity", fixed_dt, nan),
        ("an infinite gravity", fixed_dt, vec(0.0, f64::NEG_INFINITY, 0.0)),
    ];
    let before = bytes(&*backend)?;
    let pushed = [push];
    for (what, dt, gravity) in inputs {
        let input = StepInput { tick: Tick(3), dt, gravity, commands: &pushed };
        output.clear();
        backend.step(&input, &mut output);
        let reported =
            !output.bodies.is_empty() || !output.contacts.is_empty() || !output.triggers.is_empty();
        if reported || bytes(&*backend)? != before {
            return Err(mismatch(format!("a step with {what}: the backend stepped")));
        }
    }

    let probe = Shape::sphere(scalar(0.25));
    let behind = Transform::at(vec(0.0, 5.0, -5.0));
    let (ahead, reach, filter) = (Vec3::Z, scalar(10.0), QueryFilter::ALL);
    let ray = Ray::new(behind.translation, ahead, reach);
    if backend.cast_ray(&ray, &filter).map(|hit| hit.body) != Some(first) {
        return Err(mismatch("a ray at the first sphere: it is not the answer"));
    }
    let cast = backend.cast_shape(&probe, &behind, ahead, reach, &filter);
    if cast.map(|hit| hit.body) != Some(first) {
        return Err(mismatch("a shape cast at the first sphere: it is not the answer"));
    }
    let mut hits = Vec::new();
    backend.overlap(&probe, &origin, &filter, &mut hits);
    if !hits.contains(&first) {
        return Err(mismatch("an overlap at the first sphere: it is not in the answer"));
    }
    let directions = [
        ("a NaN direction", nan),
        ("a zero direction", Vec3::ZERO),
        ("a direction whose square underflows", vec(0.0, 0.0, 1e-200)),
    ];
    let distances = [
        ("a NaN max_distance", not_a_number),
        ("an infinite max_distance", infinity),
        ("a negative max_distance", -Scalar::ONE),
    ];
    // Behind the sphere, one component infinite: a NaN alone does not hold the finite check.
    let afar = vec(0.0, 5.0, f64::NEG_INFINITY);
    let mut rays = vec![
        ("a NaN origin", Ray::new(nan, ahead, reach)),
        ("an infinite origin component", Ray::new(afar, ahead, reach)),
    ];
    for &(what, direction) in &directions {
        rays.push((what, Ray::new(behind.translation, direction, reach)));
    }
    for &(what, distance) in &distances {
        rays.push((what, Ray::new(behind.translation, ahead, distance)));
    }
    for (what, ray) in &rays {
        if let Some(hit) = backend.cast_ray(ray, &filter) {
            return Err(mismatch(format!("a ray with {what}: answered {hit:?}")));
        }
    }
    let refused_probe = Shape::sphere(scalar(-0.25));
    let lost_probe = Transform::at(nan);
    let askew = |at: &Transform| Transform::new(at.translation, off_unit(2e-6));
    let mut casts = vec![
        ("a refused shape", refused_probe, behind, ahead, reach),
        ("a NaN pose", probe, lost_probe, ahead, reach),
        ("an infinite pose component", probe, Transform::at(afar), ahead, reach),
        ("a non-unit pose", probe, askew(&behind), ahead, reach),
    ];
    for &(what, direction) in &directions {
        casts.push((what, probe, behind, direction, reach));
    }
    for &(what, distance) in &distances {
        casts.push((what, probe, behind, ahead, distance));
    }
    for (what, shape, pose, direction, distance) in &casts {
        if let Some(hit) = backend.cast_shape(shape, pose, *direction, *distance, &filter) {
            return Err(mismatch(format!("a shape cast with {what}: answered {hit:?}")));
        }
    }
    let overlaps = [
        ("a refused shape", refused_probe, origin),
        ("a NaN pose", probe, lost_probe),
        ("an infinite pose component", probe, Transform::at(afar)),
        ("a non-unit pose", probe, askew(&origin)),
    ];
    for (what, shape, pose) in &overlaps {
        hits.clear();
        backend.overlap(shape, pose, &filter, &mut hits);
        if !hits.is_empty() {
            return Err(mismatch(format!("an overlap with {what}: answered {hits:?}")));
        }
    }

    let minus_identity = Quat::new(Scalar::ZERO, Scalar::ZERO, Scalar::ZERO, -Scalar::ONE);
    let accepted: [(&str, Transform, RigidBody, Collider); 8] = [
        (
            "a rotation off unit by half the tolerance",
            Transform::new(vec(0.0, 9.0, 0.0), off_unit(0.5e-6)),
            RigidBody::dynamic(),
            ball,
        ),
        (
            "a negated identity rotation",
            Transform::new(vec(0.0, 11.0, 0.0), minus_identity),
            RigidBody::dynamic(),
            ball,
        ),
        (
            "a zero mass and a negative gravity scale",
            Transform::at(vec(0.0, 13.0, 0.0)),
            edited_body(|b| {
                b.mass = Scalar::ZERO;
                b.gravity_scale = -Scalar::ONE;
            }),
            ball,
        ),
        (
            "every axis locked",
            Transform::at(vec(0.0, 15.0, 0.0)),
            edited_body(|b| b.locked_axes = locked_axes::TRANSLATION | locked_axes::ROTATION),
            ball,
        ),
        (
            "a capsule of zero half height",
            Transform::at(vec(0.0, 17.0, 0.0)),
            RigidBody::kinematic(),
            Collider::new(Shape::capsule(Scalar::ZERO, Scalar::HALF)),
        ),
        (
            "zero coefficients",
            Transform::at(vec(0.0, 19.0, 0.0)),
            RigidBody::fixed(),
            edited_collider(|c| {
                c.friction = Scalar::ZERO;
                c.restitution = Scalar::ZERO;
                c.density = Scalar::ZERO;
                c.impact_threshold = Scalar::ZERO;
            }),
        ),
        (
            "a restitution above one",
            Transform::at(vec(0.0, 21.0, 0.0)),
            RigidBody::dynamic(),
            edited_collider(|c| c.restitution = Scalar::from_f64(7.0)),
        ),
        (
            "a friction of 1e300",
            Transform::at(vec(0.0, 23.0, 0.0)),
            RigidBody::dynamic(),
            edited_collider(|c| c.friction = Scalar::from_f64(1e300)),
        ),
    ];
    for (index, (what, transform, body, collider)) in accepted.iter().enumerate() {
        let desc = BodyDesc { body: Some(*body), ..described(transform, collider) };
        if let Err(invalid) = desc.validate() {
            return Err(mismatch(format!("{what}: the rules refuse it: {invalid}")));
        }
        let key = sphere(10 + u32::try_from(index).map_err(|_| mismatch("too many edges"))?);
        backend
            .create_body(key, &desc)
            .map_err(|error| mismatch(format!("create_body with {what}: refused: {error}")))?;
    }
    let accepted_joints = [
        ("a fixed joint with a zero axis", joint(JointKind::Fixed).with_axis(Vec3::ZERO)),
        ("a spherical joint with a zero axis", joint(JointKind::Spherical).with_axis(Vec3::ZERO)),
        ("a limited fixed joint", joint(JointKind::Fixed).with_limits(-Scalar::HALF, Scalar::HALF)),
        (
            "a revolute joint about a scaled axis",
            joint(JointKind::Revolute).with_axis(vec(0.0, 0.0, 3.0)),
        ),
        (
            "a revolute axis whose square is barely normal",
            joint(JointKind::Revolute).with_axis(vec(0.0, 1.5e-154, 0.0)),
        ),
        (
            "anchors at 1e300",
            joint(JointKind::Spherical).with_anchors(vec(1e300, 0.0, 0.0), vec(0.0, 0.0, -1e300)),
        ),
        (
            "a prismatic joint with equal limits",
            joint(JointKind::Prismatic).with_limits(Scalar::HALF, Scalar::HALF),
        ),
    ];
    for (what, value) in &accepted_joints {
        if let Err(invalid) = value.validate() {
            return Err(mismatch(format!("{what}: the rules refuse it: {invalid}")));
        }
        backend
            .create_joint(joint_key, value, first, second)
            .map_err(|error| mismatch(format!("create_joint with {what}: refused: {error}")))?;
        backend.remove_joint(joint_key);
    }
    Ok(())
}

/// How many cells a side the conformance terrain has: two triangles a cell, 512 in all.
pub const TERRAIN_CELLS: u32 = 16;

/// How many triangles the padded terrain of [`region_collision`] holds beyond the
/// terrain's, a hundred units below it: a mesh four times the size, for the requirement
/// that a backend's bytes carry no vertex, triangle or node of one.
pub const PADDING_TRIANGLES: u32 = 1_536;

/// How many dynamic capsules [`region_collision`] drops onto the terrain.
pub const WALKERS: u32 = 16;

/// How many ticks [`region_collision`] simulates.
pub const COLLISION_TICKS: u32 = 40;

/// The tick after which [`region_collision`] takes its snapshot.
pub const COLLISION_SNAPSHOT_TICK: u32 = 10;

/// The tick at which region one's table comes to read a second version of its collision.
pub const COLLISION_RELOAD_TICK: u32 = 20;

/// The tick at which region two is unloaded.
pub const COLLISION_UNLOAD_TICK: u32 = 30;

/// What [`region_collision`] records. Two reports from backends that differ only in their
/// pool's thread count, from two layouts, or from two architectures are equal.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CollisionReport {
    /// `Simulation::hash` after each of the [`COLLISION_TICKS`] ticks of the first run.
    pub first: Vec<(Tick, u64)>,
    /// `Simulation::hash` after each tick from [`COLLISION_SNAPSHOT_TICK`] + 1 to
    /// [`COLLISION_TICKS`] of the run resumed from the snapshot. Equal, tick for tick, to
    /// the tail of `first`.
    pub resumed: Vec<(Tick, u64)>,
    /// [`PhysicsSnapshot::hash`](crate::PhysicsSnapshot::hash) after each tick of the
    /// first run: what a recording test records beside the world hashes (D145).
    pub physics: Vec<(Tick, u64)>,
    /// [`PhysicsSnapshot::size_in_bytes`](crate::PhysicsSnapshot::size_in_bytes) at
    /// [`COLLISION_SNAPSHOT_TICK`]: two bound meshes cost it two fixed colliders, with
    /// thirty-two bytes of versions where their shapes would be, and the contact state of
    /// the walkers that rest on them, which a backend holds a triangle in reach; no
    /// vertex, triangle or node of either mesh.
    pub snapshot_bytes: usize,
    /// [`CollisionMesh::structure_hash`] of region one's terrain as first loaded.
    pub structure_hash: u64,
}

/// The conformance terrain, loaded as a store loads it: a [`MeshSource`] of
/// [`TERRAIN_CELLS`] by [`TERRAIN_CELLS`] unit cells over the x-z plane from the origin,
/// two triangles a cell split along the same diagonal, the height of the vertex at
/// (`x`, `z`) the integer `(3 * x + 5 * z) % 4` in eighths of a unit, with the default
/// [`MeshSurface`](crate::MeshSurface); encoded by [`MeshSource::encode`] and loaded by a
/// [`CollisionMeshLoader`] over `builder`. Every coordinate is an exact binary fraction,
/// so the source is the same bits on every host. The vertex at the origin, whose three
/// components are zero, is written `-0.0` in all three, beside neighbours that hold `0.0`
/// in the same components: `encode` writes them `0.0`, so the mesh loaded is the one a
/// source with `0.0` there loads, and a recording of its
/// [`structure_hash`](CollisionMesh::structure_hash) on three platforms covers the case
/// (`README.md`, "The cooked form"). What a backend's own tests of a mesh start from, and
/// what [`mesh_queries`] asks.
///
/// Fails as the encode, the decode or the build fails.
///
/// [`MeshSource`]: crate::MeshSource
/// [`MeshSource::encode`]: crate::MeshSource::encode
/// [`CollisionMeshLoader`]: crate::CollisionMeshLoader
#[expect(unused_variables, reason = "facade: `collision-impl` writes the body")]
pub fn terrain(builder: Box<dyn MeshBuilder>) -> Result<CollisionMesh> {
    todo!("collision-impl")
}

/// How many hold the structure `mesh` was built into: one for the asset, one for each
/// solver it is bound into and one for each [`copy`](PhysicsBackend::copy) of such a
/// solver (`README.md`, "Snapshot and rollback carry the reference"). The `Arc`'s strong
/// count, for tests alone, which is why it is here and not a method of the asset: no
/// engine code reads the count to decide anything. A test reads it only while every world
/// that holds the mesh is driven from the reading thread and is between ticks, since a
/// bind, a snapshot, a rollback or a slot's eviction on another thread moves it. It
/// counts holders of the structure the builder returned and cannot see a copy a backend
/// made of what is inside it.
#[must_use]
pub fn holders(mesh: &CollisionMesh) -> usize {
    Arc::strong_count(mesh.built())
}

/// A region's collision bound, stepped on, snapshotted, reloaded, unloaded and restored
/// (architecture sections 9.4 and 10; `README.md`, "A region's collision"): the run a
/// backend passes before a world binds a mesh, in the form of [`snapshot_restore`].
///
/// In a `Prediction` world under `Directed` region control and the storage `layout`, with
/// a backend from `new_backend` behind this crate's three systems, and every mesh loaded
/// by one [`CollisionMeshLoader`] over a builder that counts the calls it passes on to
/// `builder`. Three regions, created directly and `Simulated`. Tables arrive as a store's
/// do, in `TickInput::assets`, each holding [`collision_asset`] of its region and one
/// asset of another kind: at tick one, region one's, reading [`terrain`]'s mesh, region
/// two's, reading the same terrain moved one terrain's width along x, and region three's,
/// reading a terrain one triangle over the budget; at [`COLLISION_RELOAD_TICK`], region
/// one's again, reading a second version with one vertex an eighth higher. The run sets
/// `region_collision_bytes` to the terrain's cooked length, whatever `config` holds.
/// [`WALKERS`] dynamic capsules with `events` set, claimed by player one, are spawned
/// above region one with a velocity along x, so they land, slide and cross onto region
/// two's terrain; a proxy sweeps across both. Region two is unloaded at
/// [`COLLISION_UNLOAD_TICK`]. After tick [`COLLISION_SNAPSHOT_TICK`] a `World::snapshot`
/// and a [`snapshot`] are taken; after tick [`COLLISION_TICKS`] both are restored, through
/// the backend's [`restore_copy`](PhysicsBackend::restore_copy), into a world where region
/// one holds the second version and region two is gone; the same inputs run again to
/// [`COLLISION_TICKS`].
///
/// Required, and named in the error otherwise:
///
/// - After every tick, [`Physics::collision`](crate::Physics::collision),
///   [`collision_region`](crate::Physics::collision_region),
///   [`collision_refusal`](crate::Physics::collision_refusal) and
///   [`collision_stats`](crate::Physics::collision_stats) are what the timeline states:
///   regions one and two bound from tick one under [`collision_key`], region one at its
///   second version from [`COLLISION_RELOAD_TICK`], region two unbound from
///   [`COLLISION_UNLOAD_TICK`], region three refused `OverBudget` throughout and counted
///   once.
/// - The capsules are held up: none is below the terrain's lowest vertex at any tick, and
///   each receives a `Started` contact event whose `other` is a collision key; no event's
///   `target` is one, and no [`BodyState`] is reported for one.
/// - A ray down onto region one answers its collision key before and after the reload, at
///   the height of the version bound; with `QueryFilter::excluding` that key it answers
///   nothing there; after the unload a ray down onto region two answers nothing.
/// - The resumed run's world hashes and physics hashes equal the first run's, tick for
///   tick, from the tick after the snapshot.
/// - After every tick and after the restore, [`holders`] of each mesh is one for the
///   asset, one if the solver has it bound, and one for the snapshot if the snapshot was
///   taken while it was bound. So the restore brought region one's first version and
///   region two's mesh back by their `Arc`s, and the builder was called once for each
///   mesh loaded and not again: nothing was built. The count is of the structure the
///   builder returned and cannot see a copy a backend made of what is inside it: that the
///   solver's shape is the structure's own is the backend's test (`README.md`, "What
///   holds each rule", the backend's bind).
/// - Two further backends from `new_backend` that hold no body, one with the terrain
///   bound and one with the terrain of [`PADDING_TRIANGLES`] more triangles, under one
///   key and one [`MeshVersion`](crate::MeshVersion), write the same
///   [`snapshot`](PhysicsBackend::snapshot) bytes: the bytes carry the reference and no
///   vertex, triangle or node of the mesh. (With a body in reach they also carry its
///   contact state against the mesh, which a backend holds a triangle in reach; this
///   requirement has no body so that the meshes alone differ.) Each then restores those
///   bytes and keeps its own mesh; a third, with nothing bound, refuses them with
///   `NotFound` and is unchanged; and the first, restoring the bytes of an empty world,
///   has nothing bound.
///
/// Fails with `InvalidData` naming the first requirement that does not hold and its tick,
/// or if the world reports a layout other than `layout`; with what building the simulation
/// or loading a mesh fails with; and as a step, a copy or a restore fails. Driven with
/// `Executor::block_on`, so it is called from a test's main thread, which is the thread
/// that reads [`holders`], between ticks.
///
/// [`CollisionMeshLoader`]: crate::CollisionMeshLoader
/// [`collision_asset`]: crate::collision_asset
/// [`collision_key`]: crate::collision_key
#[expect(unused_variables, reason = "facade: `collision-impl` writes the body")]
pub fn region_collision(
    executor: &Executor,
    new_backend: &dyn Fn() -> Box<dyn PhysicsBackend>,
    builder: Box<dyn MeshBuilder>,
    config: PhysicsConfig,
    layout: LayoutConfig,
) -> Result<CollisionReport> {
    todo!("collision-impl")
}

/// Asks `mesh`, which [`terrain`] made, a fixed list of rays and sphere casts through
/// [`CollisionMesh::cast_ray`] and [`CollisionMesh::cast_sphere`], and returns `xxh64`
/// with seed zero over every answer in list order (a byte for hit or miss, then the
/// distance, point and normal as canonical bits): what a backend's recording test
/// records, equal on every host, and what its thread test compares, since any number of
/// threads may call this of one mesh while a world that has it bound steps.
///
/// The rows are asked starting at row `first`, taken modulo the list's length, and round
/// to the row before it; the hash is over the answers in list order whatever was asked
/// first, so it is the same for every `first`. A recording test passes zero; the thread
/// test gives each thread its own, so that the threads ask in different orders and every
/// one must still return the value one thread returned alone.
///
/// The list: a ray straight down onto the inside of each triangle of four cells, which
/// must hit at the height of that triangle's plane within `1e-9` with the triangle's
/// upward unit normal; the same rays from below, which must hit with the downward normal;
/// a ray down onto a shared edge and one onto a shared vertex, which must hit at that
/// height; rays past each side of the grid and rays whose `max_distance` ends short of
/// the surface, which must miss; a sphere of radius one half cast down onto the inside of
/// a triangle, which must stop where it first touches, at a distance within `1e-9` of the
/// exact one; a sphere that starts touching, which must answer a distance of zero; a
/// sphere cast along x above the highest vertex, which must miss; and each parameter the
/// query-parameter rule refuses (an origin or centre that is not finite, a direction that
/// does not normalise, a `max_distance` that is NaN, infinite or negative, a radius that
/// is NaN, infinite, zero or negative), which must answer nothing.
///
/// Fails with `InvalidData` naming the first row, in the order asked, answered otherwise.
#[expect(unused_variables, reason = "facade: `collision-impl` writes the body")]
pub fn mesh_queries(mesh: &CollisionMesh, first: usize) -> Result<u64> {
    todo!("collision-impl")
}

/// Holds the loader and a builder to the mesh rules (`README.md`, "A region's collision"):
/// each row's bytes are loaded through a [`CollisionMeshLoader`] over `builder`.
///
/// Refused, each with the kind stated and nothing built: every truncation of the
/// terrain's bytes, and the bytes with one appended (`InvalidData`); another format
/// version and another scalar width (`VersionMismatch`); a vertex count and a triangle
/// count the bytes cannot hold, and a dependency list that is not empty (`InvalidData`);
/// each mesh [`MeshSource::validate`] refuses, written by an encoder that does not
/// validate, with `validate`'s own message: a friction and a restitution that are NaN,
/// infinite and negative, no triangle, a vertex with a NaN (in a NaN's other encoding
/// too) and with an infinite component, an index equal to the vertex count, a triangle
/// that repeats an index, and one that names two equal vertices (`InvalidData`); and the
/// terrain's bytes with one scalar written as `-0.0`, in turn a vertex's zero component,
/// the friction and the restitution, each refused by the decode, naming the field
/// (`InvalidData`): the cooked form holds no `-0.0`.
///
/// Accepted, built, and answering a ray onto them with a finite hit: a single triangle;
/// three distinct collinear points beside a triangle with area; a vertex no triangle
/// names; two equal triangles; two triangles that cross; a friction and a restitution of
/// zero; a restitution above one; vertices a million units from the origin; and a source
/// whose friction, restitution and several vertex components are `-0.0`, which
/// [`MeshSource::encode`] writes as the bytes of the same source with `0.0` in their
/// place. [`MeshSource::encode`] of each accepted mesh decodes to the same value, a
/// `-0.0` read as `0.0`, and encodes again to the same bytes.
///
/// Of the value alone, with no bytes: [`MeshSource::validate`] and
/// [`MeshSource::encode`] refuse a triangle whose two vertices differ only in the sign of
/// a zero, as two equal vertices, and `encode` then appends nothing.
///
/// Fails with `InvalidData` naming the first row treated otherwise.
///
/// [`CollisionMeshLoader`]: crate::CollisionMeshLoader
/// [`MeshSource::validate`]: crate::MeshSource::validate
/// [`MeshSource::encode`]: crate::MeshSource::encode
#[expect(unused_variables, reason = "facade: `collision-impl` writes the body")]
pub fn mesh_validity(builder: Box<dyn MeshBuilder>) -> Result<()> {
    todo!("collision-impl")
}
