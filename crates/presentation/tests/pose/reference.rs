//! The reference the pose is held to (`README.md`, "The pose"), the test's own `f64` code
//! written from the README's rules: from the walker's values as `lactose-scene-gen` gives
//! them, never the cooked bytes, it composes the rests, inverts the binds, turns the top
//! joint, samples each clip's keys at a phase, blends by `nlerp` and forms each palette.

use lactose_renderer::BoneTransform;
use lactose_scene_gen::Character;

/// A translation and a unit rotation `x, y, z, w`.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub translation: [f64; 3],
    pub rotation: [f64; 4],
}

/// A 3 by 4 matrix, as `BoneTransform::rows`.
pub type Matrix = [[f64; 4]; 3];

/// What a character shows: its rest, or a clip at a phase blended toward an outgoing clip at
/// its phase by a weight. Clips by the walker's order, phases as `Phase::0`.
#[derive(Clone, Copy, Debug)]
pub enum Shown {
    Rest,
    Clip { clip: usize, phase: u32, blend: Option<(usize, u32, f64)> },
}

/// The walker's keys: for each clip, each key's local pose of each joint.
struct Keys {
    looping: bool,
    /// `keys[k][j]`; a looping clip's last key is its first again, as the source writes it.
    keys: Vec<Vec<Pose>>,
}

pub struct Reference {
    parents: Vec<Option<usize>>,
    inverse_binds: Vec<Matrix>,
    rests: Vec<Pose>,
    clips: Vec<Keys>,
    /// The most joints on a path from a top joint, the top joint's own counted.
    pub depth: usize,
    /// The farthest a joint can be from the root in any pose: its top joint's distance plus
    /// the lengths of the links down to it.
    pub reach: f64,
}

/// The half turn about `+Y` that takes the source's frame to the engine's.
const HALF_TURN: [f64; 4] = [0.0, 1.0, 0.0, 0.0];

impl Reference {
    pub fn walker(character: &Character) -> Self {
        let joints = character.joints();
        let parents: Vec<Option<usize>> =
            joints.iter().map(|joint| joint.parent.map(usize::from)).collect();
        let local = |joint: usize, rotation: [f64; 4]| {
            let source = &joints[joint];
            let pose = Pose {
                translation: source.translation.map(|c| c.to_f64()),
                rotation: unit(rotation),
            };
            if parents[joint].is_none() { turned(pose) } else { pose }
        };
        let rests: Vec<Pose> = (0..joints.len())
            .map(|joint| local(joint, joints[joint].rotation.map(|c| c.to_f64())))
            .collect();
        let rest_places = places(&parents, &rests);
        let inverse_binds = rest_places.iter().map(|place| inverse(&matrix(*place))).collect();
        let clips = character
            .clips()
            .iter()
            .map(|clip| {
                let keys = (0..clip.keys as usize)
                    .map(|key| {
                        (0..joints.len())
                            .map(|joint| {
                                let channel = clip
                                    .channels
                                    .iter()
                                    .find(|channel| usize::from(channel.joint) == joint);
                                match channel {
                                    Some(channel) => {
                                        local(joint, channel.rotations[key].map(|c| c.to_f64()))
                                    }
                                    None => rests[joint],
                                }
                            })
                            .collect()
                    })
                    .collect();
                Keys { looping: clip.looping, keys }
            })
            .collect();
        let mut depth = vec![0usize; joints.len()];
        let mut reach = vec![0.0f64; joints.len()];
        for (joint, parent) in parents.iter().enumerate() {
            let length = norm(rests[joint].translation);
            (depth[joint], reach[joint]) = match parent {
                None => (1, length),
                Some(parent) => (depth[*parent] + 1, reach[*parent] + length),
            };
        }
        Self {
            depth: depth.into_iter().max().expect("joints"),
            reach: reach.into_iter().fold(0.0, f64::max),
            parents,
            inverse_binds,
            rests,
            clips,
        }
    }

    pub fn joints(&self) -> usize {
        self.parents.len()
    }

    /// The palette of `shown`.
    pub fn palette(&self, shown: Shown) -> Vec<Matrix> {
        let samples: Vec<Pose> = (0..self.joints())
            .map(|joint| match shown {
                Shown::Rest => self.rests[joint],
                Shown::Clip { clip, phase, blend } => {
                    let sample = self.sample(clip, phase, joint);
                    match blend {
                        None => sample,
                        Some((outgoing, phase, weight)) => {
                            nlerp(sample, self.sample(outgoing, phase, joint), weight)
                        }
                    }
                }
            })
            .collect();
        places(&self.parents, &samples)
            .iter()
            .zip(&self.inverse_binds)
            .map(|(place, inverse_bind)| product(&matrix(*place), inverse_bind))
            .collect()
    }

    /// Joint `joint`'s sample of clip `clip` at `phase`, from the clip's keys: the phase's
    /// place among the key intervals, its first key and the key after it blended by the
    /// fraction between. A looping clip's key after its last interval is its closing key,
    /// the first key's values, so the reference never wraps.
    fn sample(&self, clip: usize, phase: u32, joint: usize) -> Pose {
        let keys = &self.clips[clip];
        let intervals = (keys.keys.len() - 1) as u64;
        if !keys.looping && phase == u32::MAX {
            return keys.keys[intervals as usize][joint];
        }
        let position = u64::from(phase) * intervals;
        let a = (position >> 32) as usize;
        let fraction = (position & 0xFFFF_FFFF) as f64 / 4_294_967_296.0;
        let first = keys.keys[a][joint];
        if fraction == 0.0 { first } else { nlerp(first, keys.keys[a + 1][joint], fraction) }
    }
}

/// `pose` turned to the engine's frame: placed after the half turn.
fn turned(pose: Pose) -> Pose {
    let [x, y, z] = pose.translation;
    Pose { translation: [-x, y, -z], rotation: multiply(HALF_TURN, pose.rotation) }
}

/// Each joint's place in the root's space: a top joint's local pose, any other's its
/// parent's place composed with its local pose.
fn places(parents: &[Option<usize>], local: &[Pose]) -> Vec<Pose> {
    let mut places: Vec<Pose> = Vec::with_capacity(local.len());
    for (joint, parent) in parents.iter().enumerate() {
        places.push(match parent {
            None => local[joint],
            Some(parent) => compose(places[*parent], local[joint]),
        });
    }
    places
}

fn compose(parent: Pose, child: Pose) -> Pose {
    let turned = rotate(parent.rotation, child.translation);
    Pose {
        translation: [0, 1, 2].map(|i| parent.translation[i] + turned[i]),
        rotation: multiply(parent.rotation, child.rotation),
    }
}

/// `a` toward `b` by `t`, the translation linearly, the rotation along the shorter arc, made
/// unit.
pub fn nlerp(a: Pose, b: Pose, t: f64) -> Pose {
    let dot: f64 = (0..4).map(|i| a.rotation[i] * b.rotation[i]).sum();
    let end = if dot < 0.0 { b.rotation.map(|c| -c) } else { b.rotation };
    Pose {
        translation: [0, 1, 2]
            .map(|i| a.translation[i] + (b.translation[i] - a.translation[i]) * t),
        rotation: unit([0, 1, 2, 3].map(|i| a.rotation[i] + (end[i] - a.rotation[i]) * t)),
    }
}

fn unit(q: [f64; 4]) -> [f64; 4] {
    let length = q.iter().map(|c| c * c).sum::<f64>().sqrt();
    q.map(|c| c / length)
}

fn norm(v: [f64; 3]) -> f64 {
    v.iter().map(|c| c * c).sum::<f64>().sqrt()
}

/// The Hamilton product: `b` applied first.
fn multiply(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn rotate(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let m = turn(q);
    [0, 1, 2].map(|row| (0..3).map(|k| m[row][k] * v[k]).sum())
}

fn turn(q: [f64; 4]) -> [[f64; 3]; 3] {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// The matrix of a place.
fn matrix(place: Pose) -> Matrix {
    let turn = turn(place.rotation);
    [0, 1, 2].map(|row| [turn[row][0], turn[row][1], turn[row][2], place.translation[row]])
}

/// The inverse of a rigid matrix: the turn transposed, and the translation turned back and
/// negated.
fn inverse(m: &Matrix) -> Matrix {
    [0, 1, 2].map(|row| {
        let translation = -(0..3).map(|k| m[k][row] * m[k][3]).sum::<f64>();
        [m[0][row], m[1][row], m[2][row], translation]
    })
}

/// `a` times `b`, each a rigid matrix with an implied last row `0 0 0 1`.
pub fn product(a: &Matrix, b: &Matrix) -> Matrix {
    [0, 1, 2].map(|row| {
        let mut out = [0, 1, 2, 3].map(|column| (0..3).map(|k| a[row][k] * b[k][column]).sum());
        out[3] += a[row][3];
        out
    })
}

/// `point` moved by `m`.
pub fn apply(m: &Matrix, point: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|row| (0..3).map(|k| m[row][k] * point[k]).sum::<f64>() + m[row][3])
}

/// The bound a palette entry of `f32` is held to beside the reference: `(8 d + 32) 2^-24` on
/// the turn, `d` the depth, and that times `1 + 4 r` on the translation, `r` the reach
/// (`README.md`, "The pose's bound").
pub struct Bound {
    pub turn: f64,
    pub translation: f64,
}

impl Bound {
    pub fn of(depth: usize, reach: f64) -> Self {
        let turn = (8.0 * depth as f64 + 32.0) * f64::powi(2.0, -24);
        Self { turn, translation: turn * (1.0 + 4.0 * reach) }
    }
}

/// The worst differences seen of the turn's entries and of the translation's.
#[derive(Default, Debug)]
pub struct Worst {
    pub turn: f64,
    pub translation: f64,
    pub compared: usize,
}

impl Worst {
    /// Holds `posed` to `expected` within `bound`, and keeps the worst difference.
    #[track_caller]
    pub fn compare(
        &mut self,
        what: &str,
        posed: &[BoneTransform],
        expected: &[Matrix],
        bound: &Bound,
    ) {
        assert_eq!(posed.len(), expected.len(), "{what}: the joints");
        for (joint, (posed, expected)) in posed.iter().zip(expected).enumerate() {
            let rows = posed.rows.iter().zip(expected).enumerate();
            for (row, (posed, expected)) in rows {
                for (column, (&posed, &expected)) in posed.iter().zip(expected).enumerate() {
                    let difference = (f64::from(posed) - expected).abs();
                    let (worst, bound) = if column == 3 {
                        (&mut self.translation, bound.translation)
                    } else {
                        (&mut self.turn, bound.turn)
                    };
                    assert!(
                        difference <= bound,
                        "{what}: joint {joint}'s entry ({row}, {column}) is {posed}, the \
                         reference's {expected}, {difference:e} apart, past the bound {bound:e}",
                    );
                    *worst = worst.max(difference);
                }
            }
        }
        self.compared += 1;
    }
}

/// The identity, as a reference palette entry.
pub const IDENTITY: Matrix = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
