//! The pose (`README.md`, "The pose"): each character of a frame's newer snapshot posed from
//! its render clips at the phase the frame shows, as a palette of bone transforms, and the
//! palettes handed to the caller's closure in ascending key order.

use lactose_anim::{AnimRig, AnimState, Phase, StateIndex, StateMachine};
use lactose_asset_api::{AssetHandle, AssetRef};
use lactose_core::{Error, ErrorKind, Result, StableKey};
use lactose_ecs::WorldKind;
use lactose_net_host::interpolation::{ReceivedPhase, SampleStatus};
use lactose_present_api::{MeshAsset, MeshInstance, PresentFrame, PresentSnapshot};
use lactose_renderer::{BoneTransform, Mesh};
use lactose_task::JobContext;

use crate::clip::RenderClip;
use crate::remote::RemotePhase;
use crate::skeleton::{JointPose, RenderSkeleton};

/// The render assets of one pair of a state machine and a mesh: the mesh's render skeleton,
/// and the render clip of each state of the machine.
#[derive(Clone, Debug)]
pub struct RenderRig {
    /// The mesh's render skeleton.
    pub skeleton: AssetHandle<RenderSkeleton>,
    /// The render clip of each state, by `StateIndex`: `None`, or an index past the end, is a
    /// state with no clip.
    pub clips: Vec<Option<AssetHandle<RenderClip>>>,
}

impl RenderRig {
    /// State `state`'s clip, if it has one.
    fn clip(&self, state: StateIndex) -> Option<&RenderClip> {
        self.clips.get(usize::from(state))?.as_deref()
    }
}

/// The rigs the pose reads, by the pair a row names: its `AnimRig::machine` and its
/// `MeshInstance::mesh`. The caller fills it when the assets are published, not each frame;
/// no component names a row's render assets.
#[derive(Clone, Debug, Default)]
pub struct RenderRigs {
    /// Ascending by the pair.
    rigs: Vec<(AssetRef<StateMachine>, AssetRef<MeshAsset>, RenderRig)>,
}

impl RenderRigs {
    /// An empty table.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Holds `rig` for the rows of `machine` and `mesh`, in place of the rig the pair had.
    /// `InvalidData`, naming the skeleton or the state, for a skeleton or a clip its loader
    /// would refuse (`validate`), and for a clip of another render skeleton than
    /// `rig.skeleton` or of another joint count, so the pose meets none of them; the table is
    /// then as it was.
    pub fn insert(
        &mut self,
        machine: AssetRef<StateMachine>,
        mesh: AssetRef<MeshAsset>,
        rig: RenderRig,
    ) -> Result<()> {
        if let Err(error) = rig.skeleton.validate() {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("the render rig's skeleton: {}", error.message()),
            ));
        }
        let joints = rig.skeleton.joints.len();
        for (state, clip) in rig.clips.iter().enumerate() {
            let Some(clip) = clip else { continue };
            if let Err(error) = clip.validate() {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!("the render rig's state {state}: {}", error.message()),
                ));
            }
            if clip.skeleton.id() != rig.skeleton.id() {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!(
                        "the render rig's state {state}: a clip of the render skeleton \
                         {:#018x}, not the rig's {:#018x}",
                        clip.skeleton.id().to_bits(),
                        rig.skeleton.id().to_bits()
                    ),
                ));
            }
            if clip.joints as usize != joints {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!(
                        "the render rig's state {state}: a clip of {} joints, where the render \
                         skeleton has {joints}",
                        clip.joints
                    ),
                ));
            }
        }
        match self.find(machine, mesh) {
            Ok(index) => self.rigs[index].2 = rig,
            Err(index) => self.rigs.insert(index, (machine, mesh, rig)),
        }
        Ok(())
    }

    /// Drops the rig of `machine` and `mesh`, returning it; its rows are left out of the
    /// next pose and counted.
    pub fn remove(
        &mut self,
        machine: AssetRef<StateMachine>,
        mesh: AssetRef<MeshAsset>,
    ) -> Option<RenderRig> {
        let index = self.find(machine, mesh).ok()?;
        Some(self.rigs.remove(index).2)
    }

    fn find(
        &self,
        machine: AssetRef<StateMachine>,
        mesh: AssetRef<MeshAsset>,
    ) -> core::result::Result<usize, usize> {
        self.rigs.binary_search_by(|(m, n, _)| (*m, *n).cmp(&(machine, mesh)))
    }
}

/// What the remote characters of a frame are posed by: the schedule's samples, and where in
/// an `AnimState` the wire's form reads the phase they carry.
///
/// The two offsets are the ones the receiver filled the interpolation buffer by, each a
/// `u32`'s, and the two do not overlap. This crate holds no value for them.
#[derive(Clone, Copy, Debug)]
pub struct RemotePhases<'a> {
    /// The frame's samples, ascending by key: [`Presentation::phases`](crate::Presentation::phases)
    /// after the frame of the pair that is posed.
    pub samples: &'a [RemotePhase],
    /// The byte offset in `AnimState` of what the phase is of.
    pub of: u16,
    /// The byte offset in `AnimState` of the phase.
    pub phase: u16,
}

impl RemotePhases<'_> {
    /// `row` in the state `sample` names, at the sample's phase, and whether the sample is of
    /// what the row itself is of. Panics where the offsets are not two of an `AnimState`'s
    /// words: a sample's own values, whatever a server sent, are valid in the words a form
    /// names.
    fn sampled(&self, row: &AnimState, sample: ReceivedPhase) -> (AnimState, bool) {
        let mut bytes = [0; size_of::<AnimState>()];
        bytes.copy_from_slice(bytemuck::bytes_of(row));
        let word = |offset: u16| usize::from(offset)..usize::from(offset) + size_of::<u32>();
        let of = sample.of.to_ne_bytes();
        let same = bytes[word(self.of)] == of;
        bytes[word(self.of)].copy_from_slice(&of);
        bytes[word(self.phase)].copy_from_slice(&sample.phase.to_ne_bytes());
        let state = bytemuck::checked::try_pod_read_unaligned(&bytes);
        (state.expect("the wire's form names two words of an `AnimState`"), same)
    }
}

/// What one pose did with the rows of the newer snapshot that have an `AnimState`, an
/// `AnimRig` and a `MeshInstance`. A row without all three is no character, and counted
/// nowhere.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct PoseCounts {
    /// The rows posed, each a palette.
    pub posed: u32,
    /// The rows whose pair of machine and mesh the table does not hold, left out.
    pub unrigged: u32,
    /// The rows whose shown state, or whose outgoing state where a blend is drawn, has no clip
    /// in its rig, left out.
    pub unclipped: u32,
}

/// What a hand-over gave the caller's closure.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct HandOver {
    /// The palettes the closure took.
    pub handed: u32,
    /// The palettes not handed: the one the closure answered `ResourceExhausted` for, and
    /// every one after it.
    pub exhausted: u32,
}

/// The palettes of a frame's characters (`README.md`, "The pose"), and the list of rows they
/// are of, each kept between frames, so a frame whose characters fit the last's allocates
/// nothing.
#[derive(Debug)]
pub struct Poses {
    kind: WorldKind,
    rows: Vec<Row>,
    palettes: Vec<BoneTransform>,
}

/// A posed row, as the serial pass leaves it for the batches: its key, its rig's index in the
/// table, where its palette starts and how long it is, and what it shows. It borrows nothing.
#[derive(Clone, Copy, Debug)]
struct Row {
    key: StableKey,
    rig: usize,
    at: usize,
    joints: usize,
    shown: Shown,
}

/// What a row shows: its rest, or a state at a phase, blended toward an outgoing state at
/// its phase by its weight.
#[derive(Clone, Copy, Debug)]
enum Shown {
    Rest,
    Clip { state: StateIndex, phase: Phase, blend: Option<(StateIndex, Phase, f32)> },
}

/// The characters a forked batch poses: 16, about a thousand joints of a character of 64 and
/// tens of microseconds of work, so a fork's cost is a small part of a batch's, and 256
/// characters make 16 batches to spread over the workers.
const POSE_ROWS: usize = 16;

impl Default for Poses {
    fn default() -> Self {
        Self::new()
    }
}

impl Poses {
    /// No row and no palette.
    #[must_use]
    pub fn new() -> Self {
        Self { kind: WorldKind::Server, rows: Vec::new(), palettes: Vec::new() }
    }

    /// Poses every character of `frame`'s newer snapshot from `rigs` at the phase the frame
    /// shows at `fraction` (`README.md`, "Which phase a frame shows"), in place of the last
    /// pose's palettes. The batches are forked from the job `ctx` runs, each writing its own
    /// slice of the palettes, and the call returns once all have.
    ///
    /// `remote` is given for a client's replicated world whose wire form has a phase: a row
    /// sampled as interpolated is then posed in the state its sample names, at the sample's
    /// phase, whatever the fraction. `None` poses every row by the snapshots alone.
    pub fn pose(
        &mut self,
        ctx: &mut JobContext<'_>,
        frame: &PresentFrame<'_>,
        fraction: f32,
        rigs: &RenderRigs,
        remote: Option<RemotePhases<'_>>,
    ) -> PoseCounts {
        let newer = frame.newer();
        self.kind = newer.kind();
        self.rows.clear();
        let fraction = clamp(fraction);
        let mut counts = PoseCounts::default();
        let mut joints = 0;
        // The samples and the rows are both in ascending key order: a merge, in one pass.
        let mut samples = remote.iter().flat_map(|remote| remote.samples).peekable();
        for (key, row) in newer.rows::<AnimState>() {
            while samples.next_if(|sample| sample.key < key).is_some() {}
            let sample = samples.next_if(|sample| sample.key == key).filter(|sample| {
                sample.status == SampleStatus::Interpolated && sample.phase != ReceivedPhase::NONE
            });
            let (Some(rig), Some(mesh)) =
                (newer.get::<AnimRig>(key), newer.get::<MeshInstance>(key))
            else {
                continue;
            };
            let Ok(index) = rigs.find(rig.machine, mesh.mesh) else {
                counts.unrigged += 1;
                continue;
            };
            let rig = &rigs.rigs[index].2;
            // A blend belongs to the state the row is in, so one is drawn only in that state.
            let (state, blend) = match remote.zip(sample) {
                Some((remote, sample)) => {
                    let (state, same) = remote.sampled(&row, sample.phase);
                    (state, if same { row.blend() } else { None })
                }
                None => (row, row.blend()),
            };
            let shown = match state.state() {
                None => Shown::Rest,
                Some(current) => {
                    let Some(clip) = rig.clip(current) else {
                        counts.unclipped += 1;
                        continue;
                    };
                    let blend = match blend {
                        None => None,
                        Some(blend) if rig.clip(blend.from).is_some() => {
                            Some((blend.from, blend.phase, blend.weight.to_f32()))
                        }
                        Some(_) => {
                            counts.unclipped += 1;
                            continue;
                        }
                    };
                    let phase = if sample.is_some() {
                        state.phase()
                    } else {
                        shown_phase(newer, frame.older(), key, &state, clip.looping, fraction)
                    };
                    Shown::Clip { state: current, phase, blend }
                }
            };
            let length = rig.skeleton.joints.len();
            self.rows.push(Row { key, rig: index, at: joints, joints: length, shown });
            joints += length;
        }
        counts.posed = u32::try_from(self.rows.len()).expect("fewer rows than a snapshot holds");
        self.palettes.resize(joints, BoneTransform::IDENTITY);

        let rows = &self.rows[..];
        let mut palettes = &mut self.palettes[..];
        if rows.len() <= POSE_ROWS {
            pose_rows(rows, palettes, rigs);
            return counts;
        }
        ctx.scope(|scope| {
            for batch in rows.chunks(POSE_ROWS) {
                let length = batch.iter().map(|row| row.joints).sum();
                let (head, tail) = core::mem::take(&mut palettes).split_at_mut(length);
                palettes = tail;
                scope.fork(move |_| pose_rows(batch, head, rigs));
            }
        });
        counts
    }

    /// Hands each palette of the last pose to `palette` with the newer snapshot's world kind
    /// and the row's key, once each, in ascending key order. A `ResourceExhausted` from
    /// `palette` stops the hand-over: that palette and every one after it are counted as not
    /// handed. Any other error is returned at once.
    pub fn hand_over<F>(&self, mut palette: F) -> Result<HandOver>
    where
        F: FnMut(WorldKind, StableKey, &[BoneTransform]) -> Result<()>,
    {
        let count = |rows: usize| u32::try_from(rows).expect("fewer rows than a snapshot holds");
        for (index, row) in self.rows.iter().enumerate() {
            let bones = &self.palettes[row.at..row.at + row.joints];
            match palette(self.kind, row.key, bones) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::ResourceExhausted => {
                    let exhausted = count(self.rows.len() - index);
                    return Ok(HandOver { handed: count(index), exhausted });
                }
                Err(error) => return Err(error),
            }
        }
        Ok(HandOver { handed: count(self.rows.len()), exhausted: 0 })
    }
}

/// The fraction as `interpolate` takes it: within `[0, 1]`, NaN as one.
fn clamp(fraction: f32) -> f32 {
    if fraction.is_nan() || fraction >= 1.0 {
        1.0
    } else if fraction > 0.0 {
        fraction
    } else {
        0.0
    }
}

/// The phase a frame shows, by the snapshots alone, of the row `key`, whose state in `newer`
/// is `n` and has a clip that loops where `looping` (`README.md`, "Which phase a frame shows").
fn shown_phase(
    newer: &PresentSnapshot,
    older: &PresentSnapshot,
    key: StableKey,
    n: &AnimState,
    looping: bool,
    fraction: f32,
) -> Phase {
    if newer.cut() {
        return n.phase();
    }
    let Some(o) = older.get::<AnimState>(key) else { return n.phase() };
    let ticks = newer.tick().0.wrapping_sub(older.tick().0);
    let held = ticks >= 1
        && o.state() == n.state()
        && o.ticks_in_state() >= 1
        && u64::from(n.ticks_in_state()) == u64::from(o.ticks_in_state()) + u64::from(ticks);
    if !held {
        return n.phase();
    }
    let (from, to) = (o.phase().0, n.phase().0);
    let delta = if looping {
        to.wrapping_sub(from)
    } else if to >= from {
        to - from
    } else {
        return n.phase();
    };
    // Rounded once in `f64`, then down: at most `delta`, which a fraction of one gives, since
    // `delta` is exact in `f64`, the fraction at most one and rounding monotone.
    let step = (f64::from(delta) * f64::from(fraction)).floor() as u32;
    Phase(from.wrapping_add(step))
}

/// Poses `rows` into `palettes`, which hold the rows' palettes in order and nothing else.
fn pose_rows(rows: &[Row], palettes: &mut [BoneTransform], rigs: &RenderRigs) {
    let mut model = [JointPose::IDENTITY; Mesh::BONES_MAX as usize];
    let mut palettes = palettes;
    for row in rows {
        let (out, rest) = core::mem::take(&mut palettes).split_at_mut(row.joints);
        palettes = rest;
        let rig = &rigs.rigs[row.rig].2;
        let joints = &rig.skeleton.joints;
        let clips = match row.shown {
            Shown::Rest => None,
            Shown::Clip { state, phase, blend } => {
                let clip = rig.clip(state).expect("a posed state has its clip");
                let blend = blend.map(|(from, phase, weight)| {
                    let outgoing = rig.clip(from).expect("a posed blend has its clip");
                    (outgoing, Cursor::of(outgoing, phase), weight)
                });
                Some((clip, Cursor::of(clip, phase), blend))
            }
        };
        for (index, joint) in joints.iter().enumerate() {
            let sample = match clips {
                None => joint.rest,
                Some((clip, cursor, blend)) => {
                    let sample = cursor.sample(clip, index);
                    match blend {
                        None => sample,
                        Some((outgoing, cursor, weight)) => {
                            blended(sample, cursor.sample(outgoing, index), weight)
                        }
                    }
                }
            };
            let posed = match joint.parent {
                None => sample,
                Some(parent) => compose(model[usize::from(parent)], sample),
            };
            model[index] = posed;
            out[index] = palette(posed, &joint.inverse_bind);
        }
    }
}

/// Where a phase lies in a clip: the frame, the frame after it, and the fraction between
/// them, `None` for the first frame unblended (`README.md`, "Sampling one clip").
#[derive(Clone, Copy)]
struct Cursor {
    a: u32,
    b: u32,
    t: Option<f32>,
}

impl Cursor {
    fn of(clip: &RenderClip, phase: Phase) -> Self {
        let intervals = if clip.looping { clip.frames } else { clip.frames - 1 };
        if !clip.looping && phase == Phase::END {
            return Self { a: intervals, b: intervals, t: None };
        }
        // Below 2^64: both factors are below 2^32.
        let position = u64::from(phase.0) * u64::from(intervals);
        let a = (position >> 32) as u32;
        let fraction = position & (Phase::UNITS - 1);
        if fraction == 0 {
            return Self { a, b: a, t: None };
        }
        // The frame after a looping clip's last is frame zero.
        let b = if a + 1 == clip.frames { 0 } else { a + 1 };
        // `2^-32`, exact in an `f32`.
        let t = fraction as f32 * (1.0 / 4_294_967_296.0);
        Self { a, b, t: Some(t) }
    }

    fn sample(self, clip: &RenderClip, joint: usize) -> JointPose {
        let a = clip.sample(self.a, joint);
        match self.t {
            None => a,
            Some(t) => blended(a, clip.sample(self.b, joint), t),
        }
    }
}

/// `a` toward `b` by `t`: the translation `a + (b - a) * t`, the rotation the normalised
/// linear interpolation along the shorter arc.
fn blended(a: JointPose, b: JointPose, t: f32) -> JointPose {
    let translation =
        core::array::from_fn(|i| a.translation[i] + (b.translation[i] - a.translation[i]) * t);
    let dot: f32 = (0..4).map(|i| a.rotation[i] * b.rotation[i]).sum();
    let end = if dot < 0.0 { b.rotation.map(|c| -c) } else { b.rotation };
    let q: [f32; 4] = core::array::from_fn(|i| a.rotation[i] + (end[i] - a.rotation[i]) * t);
    let length = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    JointPose { translation, rotation: q.map(|c| c / length) }
}

/// `child` placed in the space of `parent`: the rotation `p.r * c.r`, the translation
/// `p.r` applied to `c.t`, plus `p.t`.
fn compose(parent: JointPose, child: JointPose) -> JointPose {
    let [x, y, z] = rotate(parent.rotation, child.translation);
    let [tx, ty, tz] = parent.translation;
    JointPose {
        translation: [tx + x, ty + y, tz + z],
        rotation: multiply(parent.rotation, child.rotation),
    }
}

/// Palette entry: the joint's posed place times its inverse bind transform.
fn palette(posed: JointPose, inverse_bind: &BoneTransform) -> BoneTransform {
    let turn = turn(posed.rotation);
    let bind = &inverse_bind.rows;
    let rows = core::array::from_fn(|row| {
        let r = turn[row];
        let mut out: [f32; 4] = core::array::from_fn(|column| {
            r[0] * bind[0][column] + r[1] * bind[1][column] + r[2] * bind[2][column]
        });
        out[3] += posed.translation[row];
        out
    });
    BoneTransform { rows }
}

/// The rows of the turn by the unit quaternion `q`.
fn turn(q: [f32; 4]) -> [[f32; 3]; 3] {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// The Hamilton product `a * b`: `b` applied first, then `a`.
fn multiply(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

/// `v` turned by `q`: `v + w t + u x t` with `t = 2 u x v`, `u` the vector part.
fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [x, y, z, w] = q;
    let u = [x, y, z];
    let t = cross(u, v).map(|c| 2.0 * c);
    let c = cross(u, t);
    [v[0] + w * t[0] + c[0], v[1] + w * t[1] + c[1], v[2] + w * t[2] + c[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
