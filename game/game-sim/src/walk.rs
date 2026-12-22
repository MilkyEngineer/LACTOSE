//! The walk (D190; `README.md`, "The walk"): a crowd of walkers over a region's cooked
//! terrain, with the lights and the camera's target that show it. Its own registration and
//! session applier beside the sketch's. Every rule of it is a function of a walker's row and
//! the tick, but for a root's height, which the physics backend's ray answers.

use lactose_anim::{AnimParams, AnimRig, AnimState, RootMotion, SimPose, sets};
use lactose_asset_api::{AssetId, AssetRef};
use lactose_core::{PlainArray, PlayerId, Result, StableKey};
use lactose_ecs::{Ctx, Mut, RegionId, Res, World, system};
use lactose_math::{Quat, Scalar, Vec3};
use lactose_physics_api::{
    Collider, CollisionGroups, Physics, QueryFilter, Ray, RigidBody, Shape, Transform,
    collision_key,
};
use lactose_present_api::{CameraRig, Light, MeshInstance};
use lactose_reflect::{Padding, ZeroByte, component};
use lactose_sim::{Registration, SessionApplier, SessionEvent, Stage, TypeTable};

/// The walkers a region holds.
pub const WALKERS: u32 = 256;

/// The cell of the region the walk is laid out over. A world tells an applier no metres, so
/// the ground is constants, which the content's cell and side must equal: a join in any other
/// region spawns the crowd at these places all the same.
pub const CELL: [i32; 2] = [0, 0];

/// The side of the walkers' square, in metres: the region's cell from
/// `CELL * SIDE` to `(CELL + 1) * SIDE` in x and z.
pub const SIDE: u32 = 128;

/// The one group a walker's capsule is a member of, which the mover's ray leaves out.
/// Component data, hashed, so permanent.
pub const WALKER: u32 = 1;

/// The height the mover's ray starts from, in metres: above every sample of the terrain. The
/// ray reaches as far below zero.
pub const RAY_HEIGHT: Scalar = Scalar::from_i32(16);

/// The ticks of a walker's schedule before it repeats: it walks for [`WALK_TICKS`], stands
/// for the rest, and waves at [`WAVE_TICK`].
pub const CYCLE: u32 = 300;

/// The ticks at the start of a cycle in which a walker walks, flag 0 set.
pub const WALK_TICKS: u32 = 180;

/// The tick of a cycle at which a walker is asked to wave, trigger 0. It has stood for twenty
/// ticks by then, so its machine is idle, and the wave's ninety end before the next cycle.
pub const WAVE_TICK: u32 = 200;

/// The cycles a walker takes to go round its circle once.
const LAP: u32 = 4;

/// The radius of a walker's circle, in metres.
const RADIUS: Scalar = Scalar::TWO;

/// Walkers along one edge of the crowd.
const ROW: u32 = 16;

/// Metres between the centres of neighbouring circles.
const SPACING: u32 = 6;

/// Ticks between two neighbouring indices' places in the schedule. It has no factor in common
/// with a lap, so no two walkers are at one place.
const STAGGER: u32 = 37;

/// The bits of the walker's state machine (`tools/scene-gen/README.md`, "The sim assets").
const WALKING_FLAG: u8 = 0;
const WAVE_TRIGGER: u8 = 0;

/// The capsule of a walker: its segment's half-height and its radius, in metres. Both are
/// exact in binary, so its lowest point is the root exactly.
const HALF_HEIGHT: Scalar = Scalar::from_f64(0.625);
const GIRTH: Scalar = Scalar::from_f64(0.25);

/// The walker's assets, which the region's set must hold (D190).
const MESH: AssetId = AssetId::from_name("characters/walker.mesh");
const SKELETON: AssetId = AssetId::from_name("characters/walker.skeleton");
const MACHINE: AssetId = AssetId::from_name("characters/walker.state-machine");

/// The lights over the crowd, four by four.
const LIGHTS: u32 = 16;

/// A walker's part in the walk: where its circle is and where in the schedule it is. Written
/// at the spawn, and by the mover on a miss alone.
#[component(key = "walk::walker", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Walker {
    /// The centre of the circle it walks round; y is unread.
    #[field(id = 1)]
    pub centre: Vec3,
    /// Which walker of its region it is, below [`WALKERS`].
    #[field(id = 2)]
    pub index: u32,
    /// Ticks added to the world's tick: where in the schedule and on the circle it is.
    #[field(id = 3)]
    pub phase: u32,
    /// The ticks on which its region's collision was bound and its ray did not hit it,
    /// saturating. State, so that a run in which a walker lost the ground hashes unlike one in
    /// which none did. A tick with no collision bound is not counted: every load of the region
    /// has one, so a count of it would tell a resumed world from the one that saved it.
    #[field(id = 4)]
    pub misses: u32,
    #[field(padding)]
    _pad: Padding<4>,
}

impl Walker {
    /// The walker of `index`: sixteen in a row along x and the rows along z, six metres
    /// apart about the middle of the square.
    fn new(index: u32) -> Self {
        let [x, z] = [(CELL[0], index % ROW), (CELL[1], index / ROW)].map(|(cell, place)| {
            let margin = (SIDE - ROW * SPACING) / 2 + SPACING / 2;
            corner(cell) + Scalar::from_u32(margin + place * SPACING)
        });
        Self {
            centre: Vec3::new(x, Scalar::ZERO, z),
            index,
            phase: index * STAGGER % (LAP * CYCLE),
            misses: 0,
            _pad: PlainArray([ZeroByte::Zero; 4]),
        }
    }

    /// Where in its cycle the walker is at `tick`, below [`CYCLE`].
    #[must_use]
    pub const fn cycle_tick(&self, tick: u32) -> u32 {
        tick.wrapping_add(self.phase) % CYCLE
    }

    /// Where the walker stands at `tick`, y zero, facing the way it walks. It takes one step
    /// on each walking tick, a quarter of the circle a cycle, and none on another. No state
    /// accumulates, so a rollback, a load and a full pass give it the x, z and yaw an
    /// unbroken run does; its height is the mover's. At the tick's wrap it jumps, since a lap
    /// does not divide 2^32.
    fn place(&self, tick: u32) -> Transform {
        let lap = tick.wrapping_add(self.phase) % (LAP * CYCLE);
        let walked = lap / CYCLE * WALK_TICKS + (lap % CYCLE + 1).min(WALK_TICKS);
        let angle = Scalar::TAU * Scalar::from_u32(walked) / Scalar::from_u32(LAP * WALK_TICKS);
        let (sin, cos) = angle.sin_cos();
        let centre = self.centre;
        let translation = Vec3::new(centre.x + RADIUS * cos, Scalar::ZERO, centre.z + RADIUS * sin);
        // The way round is (-sin, 0, cos), and a yaw of `t` faces (-sin t, 0, -cos t).
        Transform::new(translation, Quat::from_rotation_y(Scalar::PI - angle))
    }
}

/// The low edge of the square's cell along one axis, in metres.
const fn corner(cell: i32) -> Scalar {
    Scalar::from_i32(cell * SIDE as i32)
}

/// Writes what the machine is told: flag 0 through the walking ticks, and trigger 0 on the
/// cycle's one tick for it. A trigger is spent by the next advance that tries transitions,
/// taken or not, and idle tries the walk first, so it is asked only of a walker that has stood.
#[system(name = "game_sim::drive_walkers", worlds = [server, prediction], in_set = sets::DRIVE)]
fn drive_walkers(ctx: Ctx, walker: &Walker, params: Mut<AnimParams>) {
    let cycle_tick = walker.cycle_tick(ctx.tick().0);
    let mut next = *params;
    next.set_flag(WALKING_FLAG, cycle_tick < WALK_TICKS);
    if cycle_tick == WAVE_TICK {
        next.trigger(WAVE_TRIGGER);
    }
    params.set_if_neq(next);
}

/// Places each walker: x, z and the yaw from its row and the tick, and y from a ray straight
/// down onto its region's collision, in the state the last step left. A hit of anything else
/// and no hit leave y as the row has it, and are a miss where that collision is bound. On the
/// tick that loads the region it is not yet, so a resumed walker stands for that tick at the
/// height it was saved at. After `sketch::orbit` because both write `Transform` and a schedule
/// orders two writers; no row has both.
#[system(
    name = "game_sim::move_walkers",
    worlds = [server, prediction],
    after = [drive_walkers, crate::sketch::orbit]
)]
fn move_walkers(ctx: Ctx, physics: Res<Physics>, walker: Mut<Walker>, transform: Mut<Transform>) {
    let mut placed = walker.place(ctx.tick().0);
    let origin = Vec3::new(placed.translation.x, RAY_HEIGHT, placed.translation.z);
    match ground(&physics, ctx.region(), origin) {
        Some(point) => placed.translation = point,
        None => {
            placed.translation.y = transform.translation.y;
            if physics.collision(ctx.region()).is_some() {
                walker.misses = walker.misses.saturating_add(1);
            }
        }
    }
    transform.set_if_neq(placed);
}

/// Where a ray straight down from `origin` meets `region`'s collision, the walkers' capsules
/// left out; `None` where the first thing it meets is not that collision.
fn ground(physics: &Physics, region: RegionId, origin: Vec3) -> Option<Vec3> {
    let down = Vec3::new(Scalar::ZERO, -Scalar::ONE, Scalar::ZERO);
    let filter = QueryFilter {
        groups: CollisionGroups::new(u32::MAX, !WALKER),
        exclude: None,
        sensors: false,
    };
    let hit = physics.cast_ray(&Ray::new(origin, down, Scalar::TWO * RAY_HEIGHT), &filter)?;
    (hit.body == collision_key(region)).then_some(hit.point)
}

/// Registers [`Walker`] with `types`: a registration's `types`. Fails as
/// [`TypeTable::register`] does.
pub fn register_types(types: &mut TypeTable) -> Result<()> {
    types.register::<Walker>()
}

/// Adds `game_sim::drive_walkers`, in `lactose_anim::sets::DRIVE`, and
/// `game_sim::move_walkers` after it to [`Stage::Simulation`]: a registration's `systems`. The
/// second is ordered after the sketch's `game_sim::orbit`, so a world that lacks
/// [`crate::register_systems`] fails to build its schedule.
pub fn register_systems(registration: &mut Registration) {
    registration.stage(Stage::Simulation).add(&DRIVE_WALKERS).add(&MOVE_WALKERS);
}

/// The walk's session applier, a `Game`'s `sessions`, built once per server world. A join
/// spawns the player's row as [`crate::sessions`] does, at every join, and then the region's
/// content where the join's region holds no [`Walker`] yet: [`WALKERS`] walkers in index
/// order, sixteen lights and the camera's target, each under a key from
/// `World::allocate_net_id`. A region whose table lacks the walk's assets gets the crowd all the
/// same, and the world's asset failures are what report it. A leave is [`crate::sessions`]' too:
/// the content is the region's, not the player's, and stays.
#[must_use]
pub fn sessions() -> Box<dyn SessionApplier> {
    Box::new(Sessions { players: crate::sessions() })
}

struct Sessions {
    /// The sketch's applier, which holds no state: the player's row.
    players: Box<dyn SessionApplier>,
}

impl SessionApplier for Sessions {
    fn apply(&mut self, world: &mut World, player: PlayerId, event: SessionEvent) -> Result<()> {
        self.players.apply(world, player, event)?;
        let SessionEvent::Join { region } = event else { return Ok(()) };
        if world.entities_in(region).any(|key| world.get::<Walker>(key).is_some()) {
            return Ok(());
        }
        spawn_content(world, region)
    }
}

/// Spawns what the walk holds in `region`: the walkers, the lights and the camera's target.
fn spawn_content(world: &mut World, region: RegionId) -> Result<()> {
    for index in 0..WALKERS {
        let walker = Walker::new(index);
        let key = StableKey::Net(world.allocate_net_id()?);
        let row = (
            walker,
            walker.place(0),
            MeshInstance::new(AssetRef::new(MESH)),
            AnimRig::new(AssetRef::new(MACHINE), AssetRef::new(SKELETON)),
            AnimState::UNSET,
            AnimParams::ZERO,
            RootMotion::ZERO,
            SimPose::EMPTY,
        );
        world.spawn(key, region, row)?;
        world.insert(key, RigidBody::kinematic())?;
        world.insert(key, capsule())?;
    }
    for index in 0..LIGHTS {
        let key = StableKey::Net(world.allocate_net_id()?);
        world.spawn(key, region, light(index))?;
    }
    let key = StableKey::Net(world.allocate_net_id()?);
    let middle = Scalar::from_u32(SIDE) * Scalar::HALF;
    let target = Vec3::new(corner(CELL[0]) + middle, Scalar::ZERO, corner(CELL[1]) + middle);
    // The pivot is at the height of the terrain's highest ground, and the boom's end sees
    // the crowd's 96 metres.
    let pivot = Vec3::new(Scalar::ZERO, Scalar::from_i32(12), Scalar::ZERO);
    world.spawn(key, region, (Transform::at(target), CameraRig::new(pivot, Scalar::from_i32(48))))
}

/// A walker's collider: a capsule whose lowest point is the root, in [`WALKER`] alone.
fn capsule() -> Collider {
    let lift = Vec3::new(Scalar::ZERO, HALF_HEIGHT + GIRTH, Scalar::ZERO);
    Collider::new(Shape::capsule(HALF_HEIGHT, GIRTH))
        .with_offset(lift)
        .with_groups(CollisionGroups::new(WALKER, u32::MAX))
}

/// Light `index` of a grid of four by four over the square, at the ray's height, so above the
/// ground: a warm point light and a cool spot straight down in turn, chequered.
fn light(index: u32) -> (Transform, Light) {
    const EDGE: u32 = 4;
    let (column, row) = (index % EDGE, index / EDGE);
    let [x, z] = [(CELL[0], column), (CELL[1], row)].map(|(cell, place)| {
        corner(cell) + Scalar::from_u32(SIDE / EDGE * place + SIDE / EDGE / 2)
    });
    let at = Vec3::new(x, RAY_HEIGHT, z);
    let [tint, intensity, range] = [0.75, 1_600.0, 32.0].map(Scalar::from_f64);
    if (column + row).is_multiple_of(2) {
        let warm = Vec3::new(Scalar::ONE, tint, Scalar::HALF);
        (Transform::at(at), Light::point(warm, intensity, range))
    } else {
        let cool = Vec3::new(Scalar::HALF, tint, Scalar::ONE);
        let down = Quat::from_rotation_x(-Scalar::PI * Scalar::HALF);
        let [inner, outer] = [0.5, 0.75].map(Scalar::from_f64);
        (Transform::new(at, down), Light::spot(cool, intensity, range, inner, outer))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use lactose_ecs::{ClaimedBy, RegionConfig, RegionMode, WorldKind};
    use lactose_present_api::LightKind;
    use lactose_sim::{Simulation, SimulationBuilder, StreamingAnchor};

    use super::*;
    use crate::Counter;

    const REGION: RegionId = RegionId(7);

    /// A world with the types the applier spawns and no system: nothing here steps it.
    fn world() -> Simulation {
        let mut types = TypeTable::new();
        lactose_physics_api::register_types(&mut types).unwrap();
        lactose_anim::register_types(&mut types).unwrap();
        lactose_present_api::register_types(&mut types).unwrap();
        crate::register_types(&mut types).unwrap();
        register_types(&mut types).unwrap();
        let mut simulation = SimulationBuilder::new(WorldKind::Server, types).build().unwrap();
        let config = RegionConfig { id: REGION, seed: 1, mode: RegionMode::Simulated };
        simulation.world_mut().create_region(config).unwrap();
        simulation
    }

    /// The keys of `region`'s rows with a `T`, ascending.
    fn keys<T: lactose_reflect::Component>(world: &World) -> Vec<StableKey> {
        let mut keys: Vec<StableKey> =
            world.entities_in(REGION).filter(|&key| world.get::<T>(key).is_some()).collect();
        keys.sort_unstable();
        keys
    }

    /// Whether `at` is inside the walkers' square, whatever its height.
    fn over_the_square(at: Vec3) -> bool {
        let edges = CELL.map(|cell| corner(cell)..corner(cell + 1));
        edges[0].contains(&at.x) && edges[1].contains(&at.z)
    }

    /// Every walker, at each tick of two laps.
    fn each_tick(mut check: impl FnMut(&Walker, u32)) {
        for index in 0..WALKERS {
            let walker = Walker::new(index);
            for tick in 0..2 * LAP * CYCLE {
                check(&walker, tick);
            }
        }
    }

    #[test]
    fn a_join_spawns_the_player_and_then_the_walkers_in_index_order() {
        let mut simulation = world();
        let world = simulation.world_mut();
        sessions().apply(world, PlayerId(1), SessionEvent::Join { region: REGION }).unwrap();
        let players = keys::<Counter>(world);
        assert_eq!(players.len(), 1);
        assert_eq!(world.get::<ClaimedBy>(players[0]).unwrap().player, PlayerId(1));
        assert!(world.get::<StreamingAnchor>(players[0]).is_some());

        // Ascending key order is index order, so whatever order a system or a hash visits the
        // walkers in follows their indices.
        let walkers = keys::<Walker>(world);
        let index = |&key: &StableKey| world.get::<Walker>(key).unwrap().index;
        assert!(walkers.iter().map(index).eq(0..WALKERS), "the keys' order is the indices'");
        let phases: BTreeSet<u32> =
            walkers.iter().map(|&key| world.get::<Walker>(key).unwrap().phase).collect();
        assert_eq!(phases.len(), walkers.len(), "no two are at one place in the schedule");
        assert!(phases.last() < Some(&(LAP * CYCLE)), "and each phase is a place in it");
        for &key in &walkers {
            let walker = world.get::<Walker>(key).unwrap();
            assert_eq!(*walker, Walker::new(walker.index));
            assert_eq!(world.get::<Transform>(key), Some(&walker.place(0)));
            assert_eq!(world.get::<AnimState>(key), Some(&AnimState::UNSET));
            assert_eq!(world.get::<AnimParams>(key), Some(&AnimParams::ZERO));
            assert_eq!(world.get::<RootMotion>(key), Some(&RootMotion::ZERO));
            assert_eq!(world.get::<SimPose>(key), Some(&SimPose::EMPTY));
            let rig = world.get::<AnimRig>(key).unwrap();
            assert_eq!((rig.machine.id(), rig.skeleton.id()), (MACHINE, SKELETON));
            assert_eq!(world.get::<MeshInstance>(key).unwrap().mesh.id(), MESH);
            assert_eq!(world.get::<RigidBody>(key), Some(&RigidBody::kinematic()));
            assert_eq!(world.get::<Collider>(key), Some(&capsule()));
        }

        let lights = keys::<Light>(world);
        assert_eq!(lights.len(), 16);
        let spots =
            lights.iter().filter(|&&key| world.get::<Light>(key).unwrap().kind == LightKind::Spot);
        assert_eq!(spots.count(), 8);
        let rigs = keys::<CameraRig>(world);
        assert_eq!(rigs.len(), 1);
        let target = world.get::<Transform>(rigs[0]).unwrap().translation;
        assert!(over_the_square(target), "the camera's target: {target:?}");
        assert_eq!(world.entities_in(REGION).count(), 1 + 256 + 16 + 1);
    }

    #[test]
    fn the_content_is_spawned_once_and_a_leave_keeps_it() {
        let mut simulation = world();
        let world = simulation.world_mut();
        let mut sessions = sessions();
        let mut apply = |world: &mut World, player, event| {
            sessions.apply(world, PlayerId(player), event).unwrap();
            [keys::<Walker>(world), keys::<Light>(world), keys::<CameraRig>(world)]
        };
        let join = SessionEvent::Join { region: REGION };
        let content = apply(world, 1, join);
        assert_eq!(content.each_ref().map(Vec::len), [256, 16, 1]);
        assert_eq!(apply(world, 2, join), content, "a second join spawns no second crowd");
        assert_eq!(keys::<Counter>(world).len(), 2, "each join spawns its player");
        assert_eq!(apply(world, 1, SessionEvent::Leave), content);
        assert_eq!(apply(world, 2, SessionEvent::Leave), content);
        assert_eq!(keys::<ClaimedBy>(world), []);
        assert_eq!(keys::<StreamingAnchor>(world), []);
        assert_eq!(apply(world, 1, join), content, "a join after every leave spawns none");
    }

    /// Correction 1 of D190 is that nothing reads a contact, so what the capsule must hold is
    /// its place and its groups: its lowest point is the root, bit for bit, and it is in the
    /// walkers' group alone.
    #[test]
    fn a_walkers_capsule_stands_on_its_root() {
        let capsule = capsule();
        let half = capsule.shape.half_extents.y + capsule.shape.radius;
        assert_eq!(capsule.offset, Vec3::new(Scalar::ZERO, half, Scalar::ZERO));
        assert_eq!(capsule.groups, CollisionGroups::new(WALKER, u32::MAX));
    }

    /// Every root is inside the square at every tick, by more than the capsule's radius, and
    /// two walkers' circles are further apart than two capsules.
    #[test]
    fn every_path_is_inside_the_square() {
        let edges = CELL.map(|cell| (corner(cell) + GIRTH, corner(cell + 1) - GIRTH));
        each_tick(|walker, tick| {
            let at = walker.place(tick).translation;
            for (value, (low, high)) in [at.x, at.z].into_iter().zip(edges) {
                assert!(low < value && value < high, "{} at {tick}: {at:?}", walker.index);
            }
        });
        assert!(Scalar::from_u32(SPACING) - Scalar::TWO * RADIUS > Scalar::TWO * GIRTH);
    }

    /// x, z and the yaw change on a walking tick and on no other, and a walking tick's step is
    /// one 720th of the circle.
    #[test]
    fn a_walker_moves_on_its_walking_ticks_alone() {
        let step = Scalar::TAU * RADIUS / Scalar::from_u32(LAP * WALK_TICKS);
        each_tick(|walker, tick| {
            if tick == 0 {
                return;
            }
            let (before, after) = (walker.place(tick - 1), walker.place(tick));
            if walker.cycle_tick(tick) < WALK_TICKS {
                let moved = (after.translation - before.translation).length();
                let share = moved / step;
                let [low, high] = [0.999, 1.001].map(Scalar::from_f64);
                assert!(low < share && share < high, "{} at {tick}: {moved:?}", walker.index);
            } else {
                assert_eq!(before, after, "walker {} slid at {tick}", walker.index);
            }
        });
    }

    /// A walker faces the way it moves: -Z of its rotation along the step it takes.
    #[test]
    fn a_walker_faces_the_way_it_walks() {
        let forward = Vec3::new(Scalar::ZERO, Scalar::ZERO, -Scalar::ONE);
        each_tick(|walker, tick| {
            if tick == 0 || walker.cycle_tick(tick) >= WALK_TICKS {
                return;
            }
            let (before, after) = (walker.place(tick - 1), walker.place(tick));
            let step = after.translation - before.translation;
            let along = (after.rotation * forward).dot(step) / step.length();
            assert!(along > Scalar::from_f64(0.999), "{} at {tick}: {along:?}", walker.index);
        });
    }

    /// The spot shines straight down, and every light is inside the square at the ray's height,
    /// which the session's module holds above the ground.
    #[test]
    fn the_lights_are_over_the_square() {
        let forward = Vec3::new(Scalar::ZERO, Scalar::ZERO, -Scalar::ONE);
        for index in 0..LIGHTS {
            let (at, light) = light(index);
            assert!(over_the_square(at.translation), "light {index}: {:?}", at.translation);
            assert_eq!(at.translation.y, RAY_HEIGHT, "light {index}");
            if light.kind == LightKind::Spot {
                assert!((at.rotation * forward).y < Scalar::from_f64(-0.999));
            }
        }
    }
}
