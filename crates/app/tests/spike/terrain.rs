//! The ground of the traversal probe: the terrain of the scene `walkers` as milestone 4's solo
//! traversal walks it (`docs/plans/milestone-4.md`, decisions 5.2 and 5.4), and the route round
//! its twelve outer cells. Each cell is a mesh of the scene's own heights at the resolution the
//! cook gives a region's collision. An end's solver holds the cells its last known anchor
//! reaches: `Ground` binds and unbinds them in `solver`'s wrapper, since the spike's packer
//! names one region alone.

use super::solver::End;
use super::*;

use std::sync::OnceLock;

use lactose_physics_api::{
    BuiltMesh, MeshSurface, MeshVersion, PhysicsBackend, collision_asset, collision_key,
};
use lactose_scene_gen::Walkers;
use lactose_terrain::{HeightSource, HeightTile};

/// A region's cell in the grid of four by four.
pub(super) type Cell = [i32; 2];

/// How far from its anchor a cell is held, and past which it is let go: streaming and
/// release at two.
const REACH: i32 = 2;
/// How far past a border the character is before its anchor's cell changes, in metres.
const MARGIN: f64 = 2.0;
/// The route's corners are the centres of the grid's corner cells: 192 metres each way.
const CORNER: f64 = 192.0;
/// The cell the route starts in.
const START: Cell = [-2, 1];

/// The ticks of standing before the first step.
const IDLE: u32 = 30;
/// How near a corner the character turns to the next, in metres.
const NEAR: f64 = 3.0;

/// How the character goes round the route, and what stands or lies on it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Way {
    /// The other way round, from the same corner.
    pub(super) back: bool,
    /// Its pace in thousandths of the full speed, in every second stretch of `stretch` ticks,
    /// or all along where that is zero.
    pub(super) pace: u32,
    pub(super) stretch: u32,
    /// The ticks from one hop to the next, or zero for none.
    pub(super) hop: u32,
    pub(super) beside: Beside,
}

/// What the route has on it, under cooked keys drawn from a seed, so that a key's place among
/// the others is of chance.
#[derive(Clone, Copy, Debug)]
pub(super) enum Beside {
    Nothing,
    /// The boxes of [`boxes`], which stand: a collider each and no more.
    Statics(u64),
    /// The same with a `RigidBody` each that is `Fixed`.
    Fixed(u64),
    /// Three crates the character pushes, its player's by claim.
    Crates(u64),
}

impl Way {
    /// At full speed over the bare ground.
    pub(super) const PLAIN: Self =
        Self { back: false, pace: 1_000, stretch: 0, hop: 0, beside: Beside::Nothing };
}

/// The character on the route: where the server last had it, and what was sampled since.
struct Walk {
    way: Way,
    /// The corners passed.
    passed: usize,
    /// Its place and its facing on the ground, `x` and `z`.
    at: Option<[[f64; 2]; 2]>,
    /// The samples by tick: a tick asked for again has the one it had.
    sampled: BTreeMap<u32, PlayerInput>,
}

static WALK: Mutex<Option<Walk>> = Mutex::new(None);

/// A run starts at the route's start.
pub(super) fn begin(way: Way) {
    let walk = Walk { way, passed: 0, at: None, sampled: BTreeMap::new() };
    *WALK.lock().unwrap_or_else(PoisonError::into_inner) = Some(walk);
}

/// How the run's character goes.
pub(super) fn way() -> Way {
    let walk = WALK.lock().unwrap_or_else(PoisonError::into_inner);
    walk.as_ref().map_or(Way::PLAIN, |walk| walk.way)
}

/// How many corners the last run's walk has passed: four are a lap.
pub(super) fn passed() -> usize {
    WALK.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map_or(0, |walk| walk.passed)
}

/// Ahead at the way's pace, turning to the next corner: a slope turns the capsule, so the route
/// cannot be of the tick alone.
pub(super) fn input(tick: Tick) -> PlayerInput {
    let mut walk = WALK.lock().unwrap_or_else(PoisonError::into_inner);
    let walk = walk.as_mut().expect("a run has begun");
    let way = walk.way;
    if let Some(&sampled) = walk.sampled.get(&tick.0) {
        return sampled;
    }
    let mut input = PlayerInput::IDLE;
    if tick.0 >= IDLE
        && let Some([[x, z], [ahead_x, ahead_z]]) = walk.at
    {
        const ROUTE: [[f64; 2]; 4] =
            [[-CORNER, -CORNER], [CORNER, -CORNER], [CORNER, CORNER], [-CORNER, CORNER]];
        let next = |passed: usize| {
            let corner = passed % ROUTE.len();
            // Backwards the start is the last corner still.
            let corner = if way.back { [2, 1, 0, 3][corner] } else { corner };
            let [to_x, to_z] = ROUTE[corner];
            let [x, z] = [to_x - x, to_z - z];
            (x, z, (x * x + z * z).sqrt())
        };
        if next(walk.passed).2 < NEAR {
            walk.passed += 1;
        }
        let (to_x, to_z, far) = next(walk.passed);
        let aside = (ahead_x * to_z - ahead_z * to_x) / far;
        let turn = if ahead_x * to_x + ahead_z * to_z < 0.0 {
            aside.signum()
        } else {
            (aside * 4.0).clamp(-1.0, 1.0)
        };
        let axis = |part: f64| (part * f64::from(AXIS_SCALE)) as i16;
        let slow = tick.0.checked_div(way.stretch).is_none_or(|stretch| stretch % 2 == 1);
        let pace = if slow { f64::from(way.pace) / 1e3 } else { 1.0 };
        input.movement = Axis2 { x: axis(turn), y: axis((1.0 - turn * turn).sqrt() * pace) };
    }
    walk.sampled.insert(tick.0, input);
    input
}

struct Piece {
    cell: Cell,
    tile: HeightTile,
    mesh: Arc<dyn BuiltMesh>,
}

/// The sixteen cells, in the order of the regions the probe gives them ([`region`]).
fn pieces() -> &'static [Piece] {
    static PIECES: OnceLock<Vec<Piece>> = OnceLock::new();
    PIECES.get_or_init(|| {
        let sources = Walkers::sources();
        let heights = sources.iter().find(|source| source.path.ends_with(".heightfield"));
        let heights = HeightSource::decode(&heights.expect("the terrain's heights").bytes);
        let heights = heights.expect("the scene's own file");
        let piece = |index: i32| {
            let cell = [index / 4 - 2, index % 4 - 2];
            let tile = heights.tile(cell, Walkers::SIDE).expect("a cell").expect("on the terrain");
            let mesh = lactose_physics_rapier::mesh_builder().build(tile.collision());
            Piece { cell, tile, mesh: mesh.expect("the tile's own export") }
        };
        (0..16).map(piece).collect()
    })
}

fn region(index: usize) -> RegionId {
    RegionId(100 + index as u64)
}

/// The boxes along the route, a pose and half extents each, one every twelve metres: a kerb on
/// its line, eight centimetres over the lowest ground at its corners, which the capsule walks
/// over; and on the first two sides, in turn with it, a post a metre aside of the line, whose
/// slanted side it slides along.
pub(super) fn boxes() -> Vec<(Transform, Vec3)> {
    let ground = |x: f64, z: f64| {
        let cell = [x, z].map(|at| (at / f64::from(Walkers::SIDE)).floor() as i32);
        let piece = pieces().iter().find(|piece| piece.cell == cell).expect("on the grid");
        piece.tile.height(scalar(x), scalar(z)).expect("inside its cell").to_f64()
    };
    let one = |index: u32| {
        let along = 12.0 * f64::from(index % 32) + 6.0 - CORNER;
        let post = index % 2 == 1 && index < 64;
        let aside = match index % 4 {
            1 if post => 1.0,
            3 if post => -1.0,
            _ => 0.0,
        };
        let [x, z] = match index / 32 {
            0 => [-CORNER + aside, along],
            1 => [along, -CORNER + aside],
            2 => [CORNER + aside, along],
            _ => [along, CORNER + aside],
        };
        let (half, yaw) = if post {
            ([0.5, 1.0, 0.5], std::f64::consts::FRAC_PI_4 + 0.02 * f64::from(index % 5))
        } else {
            ([0.4, 0.3, 0.4], 0.37 * f64::from(index))
        };
        let top = if post {
            ground(x, z) + 1.0
        } else {
            let (sin, cos) = yaw.sin_cos();
            let corner = |[a, b]: [f64; 2]| {
                ground(x + half[0] * (a * cos + b * sin), z + half[2] * (b * cos - a * sin))
            };
            let corners = [[1.0, 1.0], [1.0, -1.0], [-1.0, 1.0], [-1.0, -1.0]].map(corner);
            corners.into_iter().fold(f64::INFINITY, f64::min) + 0.08
        };
        let turned = lactose_math::Quat::from_rotation_y(scalar(yaw));
        let at = Vec3::new(scalar(x), scalar(top - half[1]), scalar(z));
        (Transform::new(at, turned), Vec3::from_array(half.map(scalar)))
    };
    (0..128).map(one).collect()
}

/// Where the character starts: five centimetres over the ground at the route's first corner,
/// facing down the first side.
pub(super) fn start() -> Transform {
    let [x, z] = [scalar(-CORNER), scalar(CORNER)];
    let piece = pieces().iter().find(|piece| piece.cell == START).expect("a cell of the grid");
    let height = piece.tile.height(x, z).expect("inside its cell");
    Transform::at(Vec3::new(x, height + scalar(0.95), z))
}

/// The anchor's cell as the server's row gives it, and its changes on their way to the client.
#[derive(Default)]
pub(super) struct Anchor {
    cell: Option<Cell>,
    sent: VecDeque<(u32, Cell)>,
}

impl Anchor {
    /// After frame `n`: the walk goes on from the server's row. A change of cell takes effect on
    /// the server at its next step, and on the client at the step after the update that carries
    /// it has arrived.
    pub(super) fn follow(
        &mut self,
        n: u32,
        server: &World,
        client: Option<&World>,
        ends: [Option<Arc<End>>; 2],
    ) {
        let row = player_entity(server, PLAYER).and_then(|key| server.get::<Transform>(key));
        let Some(row) = row else { return };
        let at = [row.translation.x, row.translation.z].map(Scalar::to_f64);
        let ahead = row.rotation * Vec3::new(Scalar::ZERO, Scalar::ZERO, -Scalar::ONE);
        let ahead = [ahead.x, ahead.z].map(Scalar::to_f64);
        if let Some(walk) = &mut *WALK.lock().unwrap_or_else(PoisonError::into_inner) {
            walk.at = Some([at, ahead]);
        }
        let side = f64::from(Walkers::SIDE);
        let inside = |cell: Cell| {
            cell.iter().zip(at).all(|(&cell, at)| {
                let low = f64::from(cell) * side;
                (low - MARGIN..low + side + MARGIN).contains(&at)
            })
        };
        if !self.cell.is_some_and(inside) {
            let cell = at.map(|at| (at / side).floor() as i32);
            self.cell = Some(cell);
            if let Some(end) = &ends[0] {
                end.anchor(n + 1, cell);
            }
            self.sent.push_back((n.next_multiple_of(SEND_INTERVAL) + DELAY, cell));
        }
        if let (Some(world), Some(end)) = (client, &ends[1]) {
            while let Some((_, cell)) = self.sent.pop_front_if(|(due, _)| *due <= n) {
                end.anchor(world.tick().0 + 1, cell);
            }
        }
    }
}

/// The cells one end's solver holds, by their place in the grid's order.
#[derive(Clone, Default)]
pub(super) struct Ground(BTreeSet<usize>);

impl Ground {
    /// Makes `solver` hold what an anchor in `cell` reaches, in the regions' order.
    pub(super) fn settle(&mut self, cell: Option<Cell>, solver: &mut dyn PhysicsBackend) {
        let anchor = cell.unwrap_or(START);
        for (index, piece) in pieces().iter().enumerate() {
            let apart = piece.cell.iter().zip(anchor).map(|(a, b)| (a - b).abs()).max();
            let held = apart.is_some_and(|apart| apart <= REACH);
            let region = region(index);
            if held && self.0.insert(index) {
                let version = MeshVersion {
                    asset: collision_asset(region).id(),
                    version: AssetVersion::from_bits(1).expect("non-zero"),
                };
                solver
                    .bind_collision(
                        collision_key(region),
                        version,
                        MeshSurface::default(),
                        &piece.mesh,
                    )
                    .expect("a mesh of this backend's builder");
            } else if !held && self.0.remove(&index) {
                solver.unbind_collision(collision_key(region));
            }
        }
    }
}
