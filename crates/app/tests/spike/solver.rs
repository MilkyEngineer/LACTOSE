//! What the spike's probes see of the two solvers, and what they change of them: a backend
//! that wraps the one `app` built, put in its place by a setup function of the probed games.
//! It keeps each tick's snapshot bytes and which bodies were awake, and it can put the
//! server's solver state into the client's at a rollback, or rebuild a solver from the rows
//! it was given. No recorded scene uses it.

use super::terrain::{Cell, Ground};
use super::*;

use std::any::Any;

use lactose_ecs::WorldKind;
use lactose_math::Quat;
use lactose_physics_api::{
    BackendCopy, BodyDesc, BodyHandle, BuiltMesh, Joint, JointHandle, MeshSource, MeshSurface,
    MeshVersion, Physics, PhysicsBackend, PhysicsCommand, QueryFilter, Ray, RayHit, ShapeHit,
    StepInput, StepOutput, collision_asset, setup,
};
use lactose_sim::SimulationBuilder;

/// How many ticks of bytes and of awake bodies each end keeps.
const KEPT: u32 = 64;

/// A solver rebuilt from the rows it was given, before a step: it keeps the bodies and
/// loses everything else its past steps left in it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rebuild {
    /// The one end that does it, or both.
    pub(super) only: Option<Side>,
    /// The first tick, and the ticks from one to the next if there is more than one.
    pub(super) first: u32,
    pub(super) every: Option<u32>,
}

impl Rebuild {
    fn is_due(self, side: Side, tick: u32) -> bool {
        self.only.is_none_or(|only| only == side)
            && tick.checked_sub(self.first).is_some_and(|since| {
                since == 0 || self.every.is_some_and(|every| since.is_multiple_of(every))
            })
    }
}

/// What a probe changes of the solvers.
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Levers {
    /// The client's next rollback at or after a baseline's tick restores the server's bytes
    /// of the tick it goes back to in place of its own: the bytes every so many ticks.
    pub(super) baseline: bool,
    /// The solvers rebuilt from the rows, and when.
    pub(super) rebuild: Option<Rebuild>,
    /// At this phase of every cycle, before its step, what both ends do to each body that
    /// may sleep.
    pub(super) at_phase: Option<(u32, Touch)>,
    /// The arena's floor is a triangle mesh with a relief of four centimetres each way, as
    /// cooked terrain is a mesh, and not the scene's cuboid.
    pub(super) uneven: bool,
    /// The solver holds the terrain's cells round each end's anchor.
    pub(super) cells: bool,
}

impl Levers {
    pub(super) const NONE: Self =
        Self { baseline: false, rebuild: None, at_phase: None, uneven: false, cells: false };
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Touch {
    /// Wake it.
    Wake,
    /// Take it out of the solver and put it back, awake and with no contact history.
    Remake,
}

/// What a wrapped backend was told of a body and reported of it since: enough to put it into
/// a new solver.
#[derive(Clone, Copy)]
struct Told {
    body: Option<RigidBody>,
    collider: Option<Collider>,
    transform: Transform,
    velocity: Velocity,
    frozen: bool,
}

#[derive(Default)]
struct Seen {
    /// The tick of the last step.
    tick: Option<Tick>,
    /// The server's snapshot bytes after each tick, for the baselines.
    bytes: BTreeMap<u32, Arc<Vec<u8>>>,
    /// The bodies each tick's step reported: the awake ones, and those it placed or swept.
    awake: BTreeMap<u32, BTreeSet<StableKey>>,
    /// The dynamic bodies after each tick's last step, before any correction of that tick.
    bodies: BTreeMap<u32, BTreeMap<StableKey, (Transform, Velocity)>>,
    /// What the levers took, a pull each, and what the steps took beside them.
    lever_us: Vec<f64>,
    step_us: Vec<f64>,
    /// The ticks of the baselines sent and not yet taken.
    owed: BTreeSet<u32>,
    /// The anchor's cell from a tick on, as this end knows it.
    anchors: BTreeMap<u32, Cell>,
    /// The baselines taken: the tick the client went back to, and the bytes it was given.
    taken: Vec<(u32, usize)>,
}

/// One end's solver as the test sees it.
#[derive(Default)]
pub(super) struct End {
    seen: Mutex<Seen>,
}

impl End {
    fn seen(&self) -> std::sync::MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The bytes after `tick`, if they were kept.
    pub(super) fn bytes(&self, tick: u32) -> Option<Arc<Vec<u8>>> {
        self.seen().bytes.get(&tick).cloned()
    }

    /// Whether the solver reported `key` in `tick`'s step, or `None` if the tick is gone.
    pub(super) fn awake(&self, tick: u32, key: StableKey) -> Option<bool> {
        self.seen().awake.get(&tick).map(|awake| awake.contains(&key))
    }

    /// The largest difference between a body of this end after `tick` and the same body of
    /// `other`, as a multiple of the default tolerance: translation, rotation, linear and
    /// angular velocity. `None` if either end no longer has the tick.
    pub(super) fn apart(&self, other: &Self, tick: u32) -> Option<[f64; 4]> {
        let theirs = other.seen().bodies.get(&tick)?.clone();
        let ours = self.seen().bodies.get(&tick)?.clone();
        let bound = PredictionTolerance::DEFAULT;
        let mut worst = [0.0_f64; 4];
        for (key, (a, u)) in &ours {
            let Some((b, v)) = theirs.get(key) else { continue };
            let of = |a: &[Scalar], b: &[Scalar], bound: Scalar| {
                let differences = a.iter().zip(b).map(|(a, b)| (*a - *b).abs().to_f64());
                differences.fold(0.0, f64::max) / bound.to_f64()
            };
            let vec = |v: Vec3| [v.x, v.y, v.z];
            let quat = |q: Quat| [q.x, q.y, q.z, q.w];
            let here = [
                of(&vec(a.translation), &vec(b.translation), bound.translation),
                of(&quat(a.rotation), &quat(b.rotation), bound.rotation),
                of(&vec(u.linear), &vec(v.linear), bound.linear),
                of(&vec(u.angular), &vec(v.angular), bound.angular),
            ];
            for (worst, here) in worst.iter_mut().zip(here) {
                *worst = worst.max(here);
            }
        }
        Some(worst)
    }

    /// The median microseconds of a pull of the levers and of a step without one.
    pub(super) fn cost(&self) -> [f64; 2] {
        let seen = self.seen();
        [median(&mut seen.lever_us.clone()), median(&mut seen.step_us.clone())]
    }

    /// The bytes of a baseline of `tick` are on their way to this end.
    pub(super) fn owe(&self, tick: u32) {
        self.seen().owed.insert(tick);
    }

    /// This end's anchor is in `cell` from the step of `tick` on.
    pub(super) fn anchor(&self, tick: u32, cell: Cell) {
        self.seen().anchors.insert(tick, cell);
    }

    /// The anchor's cell at the step of `tick`, if this end was told of one by then.
    fn cell(&self, tick: u32) -> Option<Cell> {
        self.seen().anchors.range(..=tick).next_back().map(|(_, &cell)| cell)
    }

    /// The baselines this end took: the tick and the bytes.
    pub(super) fn taken(&self) -> Vec<(u32, usize)> {
        self.seen().taken.clone()
    }
}

/// The two ends of the last run built: the server's, the client's.
static ENDS: Mutex<[Option<Arc<End>>; 2]> = Mutex::new([None, None]);
static LEVERS: Mutex<Levers> = Mutex::new(Levers::NONE);

pub(super) fn pull(levers: Levers) {
    *LEVERS.lock().unwrap_or_else(PoisonError::into_inner) = levers;
    *ENDS.lock().unwrap_or_else(PoisonError::into_inner) = [None, None];
}

/// The end on `side`, once its world is built.
pub(super) fn end(side: Side) -> Option<Arc<End>> {
    ENDS.lock().unwrap_or_else(PoisonError::into_inner)[usize::from(side == Side::Client)].clone()
}

/// The setup function of the probed games: the world's `Physics` exchanged for one that holds
/// a wrapped backend of the same kind on a pool of one thread, on which the solver computes
/// what it computes on any other (architecture section 16).
pub(super) fn watch(world: &mut World) -> Result<()> {
    let side = if world.kind() == WorldKind::Server { Side::Server } else { Side::Client };
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .map_err(|error| invalid(error.to_string()))?;
    let inner = lactose_physics_rapier::backend(pool);
    let mut empty = Vec::new();
    inner.snapshot(&mut empty)?;
    let end = Arc::new(End::default());
    let levers = *LEVERS.lock().unwrap_or_else(PoisonError::into_inner);
    let ground = if levers.uneven { Some(uneven_ground()?) } else { None };
    let watched = Watched {
        inner,
        side,
        end: Arc::clone(&end),
        levers,
        empty,
        ground,
        cells: levers.cells.then(Ground::default),
        told: BTreeMap::new(),
    };
    let physics = WorldConfig::headless().physics;
    let mut beside = SimulationBuilder::new(world.kind(), TypeTable::new())
        .setup(move |world| setup(world, Box::new(watched), physics))
        .build()?;
    let missing = || invalid("the world holds no `Physics`");
    let theirs = world.service_mut::<Physics>().ok_or_else(missing)?;
    std::mem::swap(theirs, beside.world_mut().service_mut::<Physics>().ok_or_else(missing)?);
    ENDS.lock().unwrap_or_else(PoisonError::into_inner)[usize::from(side == Side::Client)] =
        Some(end);
    Ok(())
}

/// The arena's floor as 48 by 48 cells of half a metre, two triangles each, over the same
/// square: a height of up to four centimetres each way, so that neighbouring triangles have
/// normals of their own.
fn uneven_ground() -> Result<Arc<dyn BuiltMesh>> {
    const CELLS: u32 = 48;
    let at = |index: u32| Scalar::from_u32(index) * Scalar::HALF - scalar(12.0);
    let mut source =
        MeshSource { vertices: Vec::new(), triangles: Vec::new(), surface: MeshSurface::default() };
    for z in 0..=CELLS {
        for x in 0..=CELLS {
            let wave = (Scalar::from_u32(x) * scalar(0.9)).sin();
            let height = wave * (Scalar::from_u32(z) * scalar(0.7)).cos() * scalar(0.04);
            // A mesh holds no negative zero.
            source.vertices.push(Vec3::new(at(x), height + Scalar::ZERO, at(z)));
            if x < CELLS && z < CELLS {
                let [v00, v01] = [z * (CELLS + 1) + x, (z + 1) * (CELLS + 1) + x];
                source.triangles.push([v00, v01 + 1, v00 + 1]);
                source.triangles.push([v00, v01, v01 + 1]);
            }
        }
    }
    lactose_physics_rapier::mesh_builder().build(source)
}

struct Watched {
    inner: Box<dyn PhysicsBackend>,
    side: Side,
    end: Arc<End>,
    levers: Levers,
    /// The bytes of the empty solver.
    empty: Vec<u8>,
    /// What the floor's row is bound to in place of its own collider.
    ground: Option<Arc<dyn BuiltMesh>>,
    /// The terrain's cells it holds.
    cells: Option<Ground>,
    told: BTreeMap<StableKey, Told>,
}

/// The wrapped backend's copy, with the tick it was taken after.
struct Kept {
    tick: Option<Tick>,
    inner: Box<dyn BackendCopy>,
    cells: Option<Ground>,
    told: BTreeMap<StableKey, Told>,
}

impl BackendCopy for Kept {
    fn encode(&self, out: &mut Vec<u8>) {
        self.inner.encode(out);
    }
}

impl Watched {
    /// Whether a row of `collider` with or without a body is the floor the ground replaces.
    fn is_ground(&self, has_body: bool, collider: Option<&Collider>) -> bool {
        self.ground.is_some()
            && !has_body
            && collider.is_some_and(|c| c.shape.half_extents.x == scalar(12.0))
    }

    /// Puts a body into the solver, or the ground where the body is the arena's floor.
    fn make(&mut self, key: StableKey, desc: &BodyDesc<'_>) -> Result<BodyHandle> {
        match &self.ground {
            Some(ground) if self.is_ground(desc.body.is_some(), desc.collider) => {
                let version = MeshVersion {
                    asset: collision_asset(REGION).id(),
                    version: AssetVersion::from_bits(1).ok_or_else(|| invalid("a version"))?,
                };
                self.inner.bind_collision(key, version, MeshSurface::default(), ground)?;
                Ok(BodyHandle::new(u32::MAX, 0))
            }
            _ => self.inner.create_body(key, desc),
        }
    }

    /// Binds and unbinds until the solver holds the cells of the step of `tick`. A client that
    /// was told of no change yet has what its full frame named, the server's.
    fn settle(&mut self, tick: u32) {
        if let Some(cells) = &mut self.cells {
            let told = self.end.cell(tick);
            let cell = told.or_else(|| end(Side::Server)?.cell(u32::MAX));
            cells.settle(cell, &mut *self.inner);
        }
    }

    /// The solver as a new one.
    fn empty(&mut self) {
        self.inner.restore(&self.empty).expect("the empty solver's own bytes");
        self.cells = self.levers.cells.then(Ground::default);
    }

    fn put(&mut self, key: StableKey, told: &Told) {
        let desc = BodyDesc {
            body: told.body,
            collider: told.collider.as_ref(),
            transform: &told.transform,
            velocity: Some(&told.velocity),
            frozen: told.frozen,
        };
        self.make(key, &desc).expect("a body the backend held before");
    }

    fn sleepers(&self) -> Vec<StableKey> {
        let may = |told: &Told| {
            told.body.is_some_and(|b| b.body_type == BodyType::Dynamic && b.can_sleep)
        };
        self.told.iter().filter(|(_, told)| may(told)).map(|(&key, _)| key).collect()
    }

    /// The levers that act before the step of `tick`; the wake commands they add to it.
    fn before(&mut self, tick: Tick) -> Vec<PhysicsCommand> {
        let rebuilt = self.levers.rebuild.is_some_and(|rebuild| rebuild.is_due(self.side, tick.0));
        if rebuilt {
            self.empty();
        }
        self.settle(tick.0);
        if rebuilt {
            for (key, told) in self.told.clone() {
                self.put(key, &told);
            }
        }
        match self.levers.at_phase {
            Some((phase, Touch::Wake)) if tick.0 % CYCLE == phase => {
                // A command that changes nothing wakes nothing, and this force is too small
                // to change any velocity.
                let force = Vec3::new(Scalar::ZERO, scalar(-1e-200), Scalar::ZERO);
                let wake = |body| PhysicsCommand::ApplyForce { body, force };
                self.sleepers().into_iter().map(wake).collect()
            }
            Some((phase, Touch::Remake)) if tick.0 % CYCLE == phase => {
                for key in self.sleepers() {
                    self.inner.remove_body(key);
                    self.put(key, &self.told[&key].clone());
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

impl PhysicsBackend for Watched {
    fn create_body(&mut self, key: StableKey, desc: &BodyDesc<'_>) -> Result<BodyHandle> {
        if self.told.is_empty() {
            // The regions' collision comes before any row, as `physics-api` binds it.
            self.settle(u32::MAX);
        }
        let handle = self.make(key, desc)?;
        let told = Told {
            body: desc.body,
            collider: desc.collider.copied(),
            transform: *desc.transform,
            velocity: desc.velocity.copied().unwrap_or(Velocity::ZERO),
            frozen: desc.frozen,
        };
        self.told.insert(key, told);
        Ok(handle)
    }

    fn remove_body(&mut self, key: StableKey) {
        let told = self.told.remove(&key);
        if told.is_some_and(|told| self.is_ground(told.body.is_some(), told.collider.as_ref())) {
            self.inner.unbind_collision(key);
        } else {
            self.inner.remove_body(key);
        }
    }

    fn set_body(&mut self, key: StableKey, body: Option<&RigidBody>) {
        if let Some(told) = self.told.get_mut(&key) {
            told.body = body.copied();
        }
        self.inner.set_body(key, body);
    }

    fn set_collider(&mut self, key: StableKey, collider: Option<&Collider>) {
        if let Some(told) = self.told.get_mut(&key) {
            told.collider = collider.copied();
        }
        self.inner.set_collider(key, collider);
    }

    fn set_transform(&mut self, key: StableKey, transform: &Transform) {
        if let Some(told) = self.told.get_mut(&key) {
            told.transform = *transform;
        }
        self.inner.set_transform(key, transform);
    }

    fn set_velocity(&mut self, key: StableKey, velocity: &Velocity) {
        if let Some(told) = self.told.get_mut(&key) {
            told.velocity = *velocity;
        }
        self.inner.set_velocity(key, velocity);
    }

    fn set_frozen(&mut self, key: StableKey, frozen: bool) {
        if let Some(told) = self.told.get_mut(&key) {
            told.frozen = frozen;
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
        self.inner.create_joint(key, joint, body_a, body_b)
    }

    fn remove_joint(&mut self, key: StableKey) {
        self.inner.remove_joint(key);
    }

    fn bind_collision(
        &mut self,
        key: StableKey,
        version: MeshVersion,
        surface: MeshSurface,
        mesh: &Arc<dyn BuiltMesh>,
    ) -> Result<()> {
        self.inner.bind_collision(key, version, surface, mesh)
    }

    fn unbind_collision(&mut self, key: StableKey) {
        self.inner.unbind_collision(key);
    }

    fn step(&mut self, input: &StepInput<'_>, output: &mut StepOutput) {
        let start = Instant::now();
        let mut commands = self.before(input.tick);
        commands.extend_from_slice(input.commands);
        let ready = Instant::now();
        self.inner.step(&StepInput { commands: &commands, ..*input }, output);
        let stepped = Instant::now();
        for state in &output.bodies {
            if let Some(told) = self.told.get_mut(&state.key) {
                (told.transform, told.velocity) = (state.transform, state.velocity);
            }
        }
        let mut seen = self.end.seen();
        let tick = input.tick.0;
        seen.tick = Some(input.tick);
        seen.awake.insert(tick, output.bodies.iter().map(|state| state.key).collect());
        seen.awake.retain(|&at, _| at + KEPT > tick);
        let dynamic = |told: &Told| told.body.is_some_and(|b| b.body_type == BodyType::Dynamic);
        let bodies = self.told.iter().filter(|(_, told)| dynamic(told));
        let bodies = bodies.map(|(&key, told)| (key, (told.transform, told.velocity)));
        seen.bodies.insert(tick, bodies.collect());
        seen.bodies.retain(|&at, _| at + KEPT > tick);
        let phase = self.levers.at_phase.map(|(phase, _)| phase);
        if self.levers.rebuild.is_some_and(|rebuild| rebuild.is_due(self.side, tick))
            || phase == Some(tick % CYCLE)
        {
            seen.lever_us.push(micros(ready - start));
        } else {
            seen.step_us.push(micros(stepped - ready));
        }
        if self.levers.baseline && self.side == Side::Server {
            let mut bytes = Vec::new();
            self.inner.snapshot(&mut bytes).expect("a world this backend built");
            seen.bytes.insert(tick, Arc::new(bytes));
            seen.bytes.retain(|&at, _| at + KEPT > tick);
        }
    }

    fn snapshot(&self, out: &mut Vec<u8>) -> Result<()> {
        self.inner.snapshot(out)
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<()> {
        // `physics-api` restores the empty solver's bytes alone.
        self.told.clear();
        self.cells = self.levers.cells.then(Ground::default);
        self.inner.restore(bytes)
    }

    fn copy(&self) -> Result<Box<dyn BackendCopy>> {
        let inner = self.inner.copy()?;
        let tick = self.end.seen().tick;
        Ok(Box::new(Kept { tick, inner, cells: self.cells.clone(), told: self.told.clone() }))
    }

    fn restore_copy(&mut self, copy: &dyn BackendCopy) -> Result<()> {
        let any: &dyn Any = copy;
        let kept =
            any.downcast_ref::<Kept>().ok_or_else(|| invalid("not a copy this wrapper took"))?;
        self.inner.restore_copy(&*kept.inner)?;
        self.cells = kept.cells.clone();
        self.told = kept.told.clone();
        let mut seen = self.end.seen();
        seen.tick = kept.tick;
        if self.levers.baseline
            && let Some(Tick(tick)) = kept.tick
            && seen.owed.first().is_some_and(|&owed| owed <= tick)
            && let Some(bytes) = end(Side::Server).and_then(|server| server.bytes(tick))
        {
            let start = Instant::now();
            self.inner.restore(&bytes)?;
            seen.lever_us.push(micros(start.elapsed()));
            seen.owed.retain(|&owed| owed > tick);
            seen.taken.push((tick, bytes.len()));
        }
        Ok(())
    }

    fn cast_ray(&self, ray: &Ray, filter: &QueryFilter) -> Option<RayHit> {
        self.inner.cast_ray(ray, filter)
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
