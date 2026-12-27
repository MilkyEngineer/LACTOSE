//! Where each of thirty-two scripted players stands at each tick: the script of the
//! measurement `server-regions`, which knows no world. A place is a function of the seed, the
//! player and the tick alone, so a run that falls behind walks the same routes.
//!
//! The script has four parts, over a grid of twelve by twelve cells about the origin, the one
//! `field-500k` has. *Apart*, the first fifth: each player walks a loop about its own home, the
//! homes an eight by four lattice, so that together they want every region of the grid.
//! *Gather*, the second fifth: each walks straight to the centre, and the grid's edge is let
//! go. *Together*, two fifths: one party walks a loop about the centre, so that a border it
//! crosses lets a whole row of regions go in few ticks. *Scatter*, the last fifth: each walks
//! home, so that the script ends with the regions it began with.

use lactose_sim::RegionCell;

/// The players.
pub const PLAYERS: u32 = 32;
/// The seed of the measurement's routes.
pub const SEED: u64 = 0x5e72_7665;
/// The ticks of the whole script: ten minutes. No route is faster than [`FASTEST`] at it.
pub const TICKS: u32 = 36_000;
/// Metres a second no player exceeds over [`TICKS`]: four times the walk of the client's
/// scripted pivot.
pub const FASTEST: f64 = 16.0;
/// A region's side in metres.
const REGION: f64 = 256.0;
/// The cells a side of the grid the script walks, from `-CELLS / 2`.
pub const CELLS: i32 = 12;

/// A place on the ground, in metres.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub x: f64,
    pub z: f64,
}

impl Place {
    const CENTRE: Self = Self { x: 0.0, z: 0.0 };

    /// The cell of the region it is in.
    pub fn cell(self) -> RegionCell {
        RegionCell { x: (self.x / REGION).floor() as i32, y: (self.z / REGION).floor() as i32 }
    }

    fn distance(self, other: Self) -> f64 {
        let (x, z) = (other.x - self.x, other.z - self.z);
        (x * x + z * z).sqrt()
    }

    /// The place `share` of the way to `other`.
    fn towards(self, other: Self, share: f64) -> Self {
        let on = |from: f64, to: f64| from + (to - from) * share;
        Self { x: on(self.x, other.x), z: on(self.z, other.z) }
    }

    fn plus(self, by: Self) -> Self {
        Self { x: self.x + by.x, z: self.z + by.z }
    }
}

/// The parts of the script, in order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Part {
    Apart,
    Gather,
    Together,
    Scatter,
}

impl Part {
    pub const ALL: [Self; 4] = [Self::Apart, Self::Gather, Self::Together, Self::Scatter];

    pub fn name(self) -> &'static str {
        match self {
            Self::Apart => "apart",
            Self::Gather => "gather",
            Self::Together => "together",
            Self::Scatter => "scatter",
        }
    }

    /// The fifths of the script before it, and those it takes.
    fn fifths(self) -> (u32, u32) {
        match self {
            Self::Apart => (0, 1),
            Self::Gather => (1, 1),
            Self::Together => (2, 2),
            Self::Scatter => (4, 1),
        }
    }

    /// The seconds it lasts in the whole script.
    fn seconds(self) -> f64 {
        f64::from(self.fifths().1) * f64::from(TICKS) / 5.0 / 60.0
    }
}

/// A draw of `seed`, by two indices: splitmix64's finish over them.
fn draw(seed: u64, stream: u64, index: u64) -> u64 {
    let mut z = seed ^ (stream << 32) ^ index.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A draw in `-1.0..1.0`.
fn signed(draw: u64) -> f64 {
    (draw >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
}

/// A closed walk: straight legs at one speed, back where it began.
struct Loop {
    /// Each corner, with the metres walked when it is reached.
    corners: Vec<(f64, Place)>,
}

impl Loop {
    /// From `start`, through corners drawn in the box of `reach` about it, clear of the
    /// grid's edge, as many as fit in `metres` with the way back.
    fn about(start: Place, reach: Place, metres: f64, seed: u64, stream: u64) -> Self {
        /// The corners tried: a loop is full long before.
        const TRIED: u64 = 64;
        let edge = f64::from(CELLS / 2) * REGION - 36.0;
        let mut corners = vec![(0.0, start)];
        for n in 0..TRIED {
            let by = |axis: u64, reach: f64| reach * signed(draw(seed, stream, 2 * n + axis));
            let to = start.plus(Place { x: by(0, reach.x), z: by(1, reach.z) });
            let to = Place { x: to.x.clamp(-edge, edge), z: to.z.clamp(-edge, edge) };
            let (walked, at) = corners[corners.len() - 1];
            let walked = walked + at.distance(to);
            if walked + to.distance(start) <= metres {
                corners.push((walked, to));
            }
        }
        let (walked, at) = corners[corners.len() - 1];
        corners.push((walked + at.distance(start), start));
        Self { corners }
    }

    /// Where the walk is with `share` of it done.
    fn at(&self, share: f64) -> Place {
        let (whole, end) = self.corners[self.corners.len() - 1];
        let walked = whole * share;
        let next = self.corners.partition_point(|&(reached, _)| reached <= walked);
        let Some(&(reached, to)) = self.corners.get(next) else { return end };
        let (left, from) = self.corners[next - 1];
        from.towards(to, (walked - left) / (reached - left))
    }
}

/// Every player's route.
pub struct Routes {
    ticks: u32,
    apart: Vec<Loop>,
    party: Loop,
    /// Each player's place in the party, from its middle.
    beside: Vec<Place>,
}

impl Routes {
    /// The routes of `seed`, walked in `ticks` ticks. A short run is the same routes at a
    /// higher speed.
    pub fn new(seed: u64, ticks: u32) -> Self {
        // Below the fastest, so that a corner's step is too.
        let metres = |part: Part| 0.9 * FASTEST * part.seconds();
        let homes = (0..PLAYERS).map(home);
        let reach = Place { x: 0.75 * REGION, z: 1.5 * REGION };
        let apart = homes
            .zip(0..)
            .map(|(home, n)| Loop::about(home, reach, metres(Part::Apart), seed, n))
            .collect();
        let reach = Place { x: 3.0 * REGION, z: 3.0 * REGION };
        let party = Loop::about(Place::CENTRE, reach, metres(Part::Together), seed, 1 << 16);
        let beside = |n: u64| {
            let by = |axis| 8.0 * signed(draw(seed, 1 << 17, 2 * n + axis));
            Place { x: by(0), z: by(1) }
        };
        Self { ticks, apart, party, beside: (0..u64::from(PLAYERS)).map(beside).collect() }
    }

    /// The ticks the script lasts.
    pub fn ticks(&self) -> u32 {
        self.ticks
    }

    /// The part `tick` is in; the last from the script's end on.
    pub fn part(&self, tick: u32) -> Part {
        let begun = |part: &Part| self.begins(*part) <= tick;
        Part::ALL.into_iter().rfind(begun).unwrap_or(Part::Apart)
    }

    fn begins(&self, part: Part) -> u32 {
        (u64::from(self.ticks) * u64::from(part.fifths().0) / 5) as u32
    }

    /// Where `player`, counted from zero, stands at `tick`: at home before the first and from
    /// the script's end on.
    pub fn place(&self, player: u32, tick: u32) -> Place {
        let part = self.part(tick);
        let begins = self.begins(part);
        let ends = Part::ALL.get(part as usize + 1).map_or(self.ticks, |&next| self.begins(next));
        let share = (f64::from(tick - begins) / f64::from((ends - begins).max(1))).min(1.0);
        let home = home(player);
        let beside = self.beside[player as usize];
        match part {
            Part::Apart => self.apart[player as usize].at(share),
            Part::Gather => home.towards(beside, share),
            Part::Together => self.party.at(share).plus(beside),
            Part::Scatter => beside.towards(home, share),
        }
    }
}

/// The home of `player`: one of an eight by four lattice whose points are at most two cells
/// from every cell of the grid.
fn home(player: u32) -> Place {
    let (x, z) = (f64::from(player % 8), f64::from(player / 8));
    Place { x: REGION * (1.5 * x - 5.25), z: REGION * (3.0 * z - 4.5) }
}

mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// The regions a server keeps for players in the cells `at`, its policy's two radii apart
    /// from any load's time: what it had within three of a player, and all within two.
    fn kept(had: &BTreeSet<(i32, i32)>, at: &BTreeSet<RegionCell>) -> BTreeSet<(i32, i32)> {
        let grid = -CELLS / 2..CELLS / 2;
        let near = |cell: (i32, i32), radius: u32| {
            at.iter().any(|at| at.distance(RegionCell { x: cell.0, y: cell.1 }) <= radius)
        };
        grid.clone()
            .flat_map(|x| grid.clone().map(move |y| (x, y)))
            .filter(|&cell| near(cell, 2) || had.contains(&cell) && near(cell, 3))
            .collect()
    }

    /// The regions resident at each tick under [`kept`], and those each tick lets go.
    fn residents(routes: &Routes) -> Vec<(usize, usize)> {
        let mut had = BTreeSet::new();
        let step = |tick| {
            let at = (0..PLAYERS).map(|n| routes.place(n, tick).cell()).collect();
            let now = kept(&had, &at);
            let left = had.difference(&now).count();
            had = now;
            (had.len(), left)
        };
        (0..=routes.ticks()).map(step).collect()
    }

    #[test]
    fn a_place_is_a_function_of_the_seed_the_player_and_the_tick() {
        let (one, same) = (Routes::new(SEED, TICKS), Routes::new(SEED, TICKS));
        let other = Routes::new(SEED + 1, TICKS);
        // Read out of order, so that no walk before a place can have made it.
        for tick in (0..=TICKS).rev().step_by(977) {
            for player in 0..PLAYERS {
                assert_eq!(one.place(player, tick), same.place(player, tick));
            }
        }
        let differ = |player| one.place(player, TICKS / 10) != other.place(player, TICKS / 10);
        assert!((0..PLAYERS).all(differ), "another seed walks other loops");
        // The short form is the same walk, sooner.
        let short = Routes::new(SEED, TICKS / 20);
        for tick in (0..=TICKS / 20).step_by(60) {
            assert_eq!(short.place(3, tick), one.place(3, 20 * tick), "tick {tick}");
        }
    }

    #[test]
    fn no_player_is_faster_than_the_script_states_or_leaves_the_grid() {
        let routes = Routes::new(SEED, TICKS);
        let grid = -CELLS / 2..CELLS / 2;
        for player in 0..PLAYERS {
            let mut before = routes.place(player, 0);
            for tick in 1..=TICKS {
                let now = routes.place(player, tick);
                let speed = 60.0 * before.distance(now);
                assert!(speed <= FASTEST, "player {player} at {tick}: {speed} m/s");
                let cell = now.cell();
                assert!(grid.contains(&cell.x) && grid.contains(&cell.y), "{player}: {cell:?}");
                before = now;
            }
            assert_eq!(routes.place(player, TICKS), routes.place(player, 0), "home again");
        }
    }

    /// What the script is for: apart, the players hold the whole grid; together, they hold
    /// what one player does, or the players of four cells that meet at a corner, and a border
    /// lets a row of regions go; and between the two the grid's edge goes and comes back.
    #[test]
    fn the_players_hold_the_whole_grid_apart_and_one_ring_together() {
        let whole = (CELLS * CELLS) as usize;
        for ticks in [TICKS, TICKS / 20] {
            let routes = Routes::new(SEED, ticks);
            let residents = residents(&routes);
            let mut most = 0;
            let mut rows = 0;
            for (&(resident, left), tick) in residents.iter().zip(0..) {
                match routes.part(tick) {
                    Part::Apart => assert_eq!(resident, whole, "tick {tick}"),
                    Part::Together => {
                        assert!((25..=64).contains(&resident), "tick {tick}: {resident}");
                        rows += usize::from(left >= 5);
                    }
                    Part::Gather | Part::Scatter => {}
                }
                most = most.max(left);
            }
            assert!(rows >= 4, "{ticks} ticks: {rows} let a row of regions go");
            assert!(most >= 6, "{ticks} ticks: {most} at the most");
            assert_eq!(residents.last().unwrap().0, whole, "the whole grid again");
        }
    }
}
