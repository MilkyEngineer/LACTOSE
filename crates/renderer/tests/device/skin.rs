//! The skinning pre-pass on a device (`README.md`, "Skinning" and its proof rows): the
//! output against `SkinVertex::apply` within the bound its doc states, an instance whose
//! posed vertex is past its rest radius kept by the cull, a skinned vertex's motion its
//! instance's and its pixels its frame's pose, a mesh skinned in the frame it arrives, and a
//! held frame's palettes its own region's.
//!
//! **The palettes** are composed here from `Character::walker()`'s values, in 64-bit floats
//! and narrowed to 32 once a bone: the rests in parent order with the top joint turned by
//! the cook's half turn, the inverse binds the rests' inverses in the root's space, and the
//! turns of the clips' keys, of seeded random turns and of edge palettes. It is
//! `lactose-presentation`'s reference pose (`tests/pose/reference.rs`) carried over, so that
//! the renderer does not depend on it.

use std::sync::Arc;

use lactose_asset_api::{AssetId, AssetRef, Loader, UntypedHandle};
use lactose_core::Tick;
use lactose_ecs::WorldKind;
use lactose_input_host::{LatestSample, RawSample};
use lactose_math::render::RenderPosition;
use lactose_present_api::{InstanceRow, RenderTransform};
use lactose_render_graph::{
    BufferId, BufferImport, CopyPassDecl, FrameDecl, GraphDesc, ImageImport, RecordedFrame,
    RenderGraph,
};
use lactose_renderer::{
    BoneTransform, CullCounts, CullShaders, FrameView, GBufferDesc, GBufferTexel, HeapLayout,
    InstancePlace, LatchedCamera, Mesh, MeshLoader, Opened, Pipeline, Projection, RegionArrival,
    Renderer, RendererDesc, SceneDesc, SceneShaders, Shaders, SkinVertex, StagePair, SurfaceSample,
    Vertex, ViewData,
};
use lactose_rhi_api::{
    BufferCopy, BufferDesc, BufferHandle, BufferImageCopy, BufferState, BufferUsage, Device,
    Extent, ImageDesc, ImageHandle, ImageMemory, ImageState, ImageUsage, MemoryClass, Rect,
    Sharing, TimelinePoint,
};
use lactose_scene_gen::Character;
use lactose_task::JobContext;

use super::cooked;
use super::cull::run;
use crate::common::{PATIENCE, REGION, TARGET, key, world_pass};
use crate::shared::field::{handle, on, plain, position, skinned};

/// The target of the frames that read the G-buffer: small, as `device::gbuffer`'s is.
const EXTENT: Extent = Extent { width: 64, height: 64 };

const PROJECTION: Projection = Projection { fov_y: 1.0, near: 0.1, far: 100.0 };

const WALKER: &str = "characters/walker.mesh";
const WALKER_MATERIAL: &str = "characters/walker.0.material";
/// `device::cull`'s quad of one bone and four vertices, which is no multiple of a group.
const SMALL: &str = "spare/skinned.mesh";
const SMALL_MATERIAL: &str = "spare/skinned.material";

/// The bytes of a texel of the `Motion` target and of the `Distance` target.
const MOTION_BYTES: u64 = 8;
const DISTANCE_BYTES: u64 = 4;

/// What the test writes over the pre-pass's output before the first palette: no float a
/// vertex of the test holds, NaN in every word.
const CANARY: u8 = 0xff;

/// The turn that moves nothing, `x, y, z, w`.
const UNTURNED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

// ---- The palettes, composed in 64-bit floats ----

/// A translation and a unit rotation `x, y, z, w`.
#[derive(Clone, Copy, Debug)]
struct Pose {
    translation: [f64; 3],
    rotation: [f64; 4],
}

/// A 3 by 4 matrix, as `BoneTransform::rows`.
type Matrix = [[f64; 4]; 3];

/// The half turn about `+Y` that takes the source's frame to the engine's (`lactose-scene-gen`'s
/// README, "The characters").
const HALF_TURN: [f64; 4] = [0.0, 1.0, 0.0, 0.0];

/// The walker's skeleton as its source gives it, turned to the engine's frame.
struct Skeleton {
    parents: Vec<Option<usize>>,
    /// Each joint's source translation.
    translations: Vec<[f64; 3]>,
    /// Each joint's local pose at rest, the top joint's turned.
    rests: Vec<Pose>,
    /// Each joint's rest in the root's space ("Bind equals rest").
    rest_places: Vec<Pose>,
    inverse_binds: Vec<Matrix>,
}

impl Skeleton {
    fn walker(character: &Character) -> Self {
        let joints = character.joints();
        let parents: Vec<Option<usize>> =
            joints.iter().map(|joint| joint.parent.map(usize::from)).collect();
        let translations: Vec<[f64; 3]> =
            joints.iter().map(|joint| joint.translation.map(|c| c.to_f64())).collect();
        let mut skeleton = Self {
            parents,
            translations,
            rests: Vec::new(),
            rest_places: Vec::new(),
            inverse_binds: Vec::new(),
        };
        skeleton.rests = (0..joints.len())
            .map(|joint| skeleton.local(joint, joints[joint].rotation.map(|c| c.to_f64())))
            .collect();
        skeleton.rest_places = places(&skeleton.parents, &skeleton.rests);
        skeleton.inverse_binds =
            skeleton.rest_places.iter().map(|place| inverse(&matrix(*place))).collect();
        skeleton
    }

    fn joints(&self) -> usize {
        self.parents.len()
    }

    /// Joint `joint`'s local pose of the source's `rotation`, the top joint's turned.
    fn local(&self, joint: usize, rotation: [f64; 4]) -> Pose {
        let pose = Pose { translation: self.translations[joint], rotation: unit(rotation) };
        if self.parents[joint].is_none() { turned(pose) } else { pose }
    }

    /// The palette of the local poses `locals`, narrowed once a bone.
    fn palette(&self, locals: &[Pose]) -> Vec<BoneTransform> {
        self.of_places(&places(&self.parents, locals))
    }

    /// The palette that carries each joint to its place in `places`.
    fn of_places(&self, places: &[Pose]) -> Vec<BoneTransform> {
        places
            .iter()
            .zip(&self.inverse_binds)
            .map(|(place, inverse_bind)| narrow(&product(&matrix(*place), inverse_bind)))
            .collect()
    }

    /// Each clip's keys, at whole frames: each key's local poses, a joint without a
    /// channel at rest.
    fn keys(&self, character: &Character) -> Vec<Vec<Vec<Pose>>> {
        character
            .clips()
            .iter()
            .map(|clip| {
                (0..clip.keys as usize)
                    .map(|key| {
                        (0..self.joints())
                            .map(|joint| {
                                let channel = clip
                                    .channels
                                    .iter()
                                    .find(|channel| usize::from(channel.joint) == joint);
                                match channel {
                                    Some(channel) => self
                                        .local(joint, channel.rotations[key].map(|c| c.to_f64())),
                                    None => self.rests[joint],
                                }
                            })
                            .collect()
                    })
                    .collect()
            })
            .collect()
    }

    /// Local poses of the rests' translations, each turned by a rotation of `random`.
    fn random(&self, random: &mut Random) -> Vec<Pose> {
        (0..self.joints())
            .map(|joint| {
                let rotation = [0; 4].map(|_| random.signed());
                self.local(joint, rotation)
            })
            .collect()
    }
}

fn narrow(m: &Matrix) -> BoneTransform {
    BoneTransform { rows: m.map(|row| row.map(|x| x as f32)) }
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
#[cfg(target_os = "macos")]
fn nlerp(a: Pose, b: Pose, t: f64) -> Pose {
    let dot: f64 = (0..4).map(|i| a.rotation[i] * b.rotation[i]).sum();
    let end = if dot < 0.0 { b.rotation.map(|c| -c) } else { b.rotation };
    Pose {
        translation: [0, 1, 2]
            .map(|i| a.translation[i] + (b.translation[i] - a.translation[i]) * t),
        rotation: unit([0, 1, 2, 3].map(|i| a.rotation[i] + (end[i] - a.rotation[i]) * t)),
    }
}

fn unit<const N: usize>(v: [f64; N]) -> [f64; N] {
    let length = norm(&v);
    v.map(|c| c / length)
}

fn norm(v: &[f64]) -> f64 {
    v.iter().map(|c| c * c).sum::<f64>().sqrt()
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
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

/// The shortest turn that takes the unit `from` to the unit `to`.
fn between(from: [f64; 3], to: [f64; 3]) -> [f64; 4] {
    let w = 1.0 + dot(from, to);
    if w < 1e-9 {
        // Opposite: half a turn about any axis square to `from`.
        let other = if from[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let [x, y, z] = unit(cross(from, other));
        return [x, y, z, 0.0];
    }
    let [x, y, z] = cross(from, to);
    unit([x, y, z, w])
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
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
fn product(a: &Matrix, b: &Matrix) -> Matrix {
    [0, 1, 2].map(|row| {
        let mut out = [0, 1, 2, 3].map(|column| (0..3).map(|k| a[row][k] * b[k][column]).sum());
        out[3] += a[row][3];
        out
    })
}

/// `point` moved by `m`.
fn apply(m: &Matrix, point: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|row| (0..3).map(|k| m[row][k] * point[k]).sum::<f64>() + m[row][3])
}

/// A seeded generator of the test's random turns: xorshift64.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A value in `[-1, 1)`.
    fn signed(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }
}

/// The edge palettes of `bones` bones: the identity, a translation alone, each bone zero,
/// and every other bone zero beside turns of `random`'s.
fn edges(bones: usize, random: &mut Random) -> Vec<(&'static str, Vec<BoneTransform>)> {
    let translated = (0..bones)
        .map(|bone| {
            let mut out = BoneTransform::IDENTITY;
            out.rows[0][3] = 1.5 - bone as f32 / 64.0;
            out.rows[1][3] = -2.0;
            out.rows[2][3] = 0.25 * bone as f32;
            out
        })
        .collect();
    let zero = BoneTransform { rows: [[0.0; 4]; 3] };
    let half = (0..bones)
        .map(|bone| {
            if bone % 2 == 0 {
                return zero;
            }
            let rotation = unit([0; 4].map(|_| random.signed()));
            let translation = [0; 3].map(|_| random.signed());
            narrow(&matrix(Pose { translation, rotation }))
        })
        .collect();
    vec![
        ("the identity", vec![BoneTransform::IDENTITY; bones]),
        ("a translation alone", translated),
        ("each bone zero", vec![zero; bones]),
        ("every other bone zero", half),
    ]
}

// ---- The bound ----

/// The worst a frame's vertices came to their bounds, in units of `2^-24 · S` for the
/// position and of `2^-24 · |N| / |n|` for the normal (`SkinVertex::apply`), and the
/// vertices compared and left out.
#[derive(Default, Debug)]
struct Worst {
    position: f64,
    normal: f64,
    compared: usize,
    left_out: usize,
}

/// `SkinVertex::apply`'s bound's coefficients, in units of `2^-24`.
const POSITION_UNITS: f64 = 32.0;
const NORMAL_UNITS: f64 = 48.0;

/// The floor below which a summed normal's length, against `|N|`, is left out.
const NORMAL_FLOOR: f64 = 1.0 / 4096.0;

const UNIT: f64 = 1.0 / 16_777_216.0;

impl Worst {
    /// Holds `got`, what the pre-pass wrote for `vertex` of `skin` under `palette`, to
    /// `SkinVertex::apply` within its bound, and keeps the worst.
    #[track_caller]
    fn check(
        &mut self,
        what: &str,
        got: &Vertex,
        vertex: &Vertex,
        skin: &SkinVertex,
        palette: &[BoneTransform],
    ) {
        let want = skin.apply(vertex, palette);
        assert_eq!(got.uv.map(f32::to_bits), want.uv.map(f32::to_bits), "{what}: the uv");
        let mut sums = [0.0_f64; 3];
        let mut normal = [0.0_f64; 3];
        let mut normal_sums = [0.0_f64; 3];
        for (&joint, &weight) in skin.joints.iter().zip(&skin.weights) {
            if weight == 0 {
                continue;
            }
            let w = f64::from(weight) / 255.0;
            let bone = &palette[usize::from(joint)];
            for (r, row) in bone.rows.iter().enumerate() {
                let row = row.map(f64::from);
                let p = vertex.position.map(f64::from);
                let n = vertex.normal.map(f64::from);
                sums[r] += w * ((0..3).map(|k| (row[k] * p[k]).abs()).sum::<f64>() + row[3].abs());
                normal[r] += w * (0..3).map(|k| row[k] * n[k]).sum::<f64>();
                normal_sums[r] += w * (0..3).map(|k| (row[k] * n[k]).abs()).sum::<f64>();
            }
        }
        for (r, &sum) in sums.iter().enumerate() {
            let off = (f64::from(got.position[r]) - f64::from(want.position[r])).abs();
            let bound = POSITION_UNITS * UNIT * sum;
            assert!(
                off <= bound,
                "{what}: position {r} is {}, the host's {}, {off:e} apart, past {bound:e}",
                got.position[r],
                want.position[r],
            );
            if sum > 0.0 {
                self.position = self.position.max(off / (UNIT * sum));
            }
        }
        let (length, whole) = (norm(&normal), norm(&normal_sums));
        if whole == 0.0 {
            assert_eq!(got.normal, vertex.normal, "{what}: no normal's sum, the vertex's own");
        } else if length < NORMAL_FLOOR * whole {
            self.left_out += 1;
        } else {
            let scale = UNIT * whole / length;
            for r in 0..3 {
                let off = (f64::from(got.normal[r]) - f64::from(want.normal[r])).abs();
                let bound = NORMAL_UNITS * scale;
                assert!(
                    off <= bound,
                    "{what}: normal {r} is {}, the host's {}, {off:e} apart, past {bound:e}",
                    got.normal[r],
                    want.normal[r],
                );
                self.normal = self.normal.max(off / scale);
            }
        }
        self.compared += 1;
    }

    fn join(&mut self, other: &Self) {
        self.position = self.position.max(other.position);
        self.normal = self.normal.max(other.normal);
        self.compared += other.compared;
        self.left_out += other.left_out;
    }
}

// ---- The content ----

/// The walker as `Character::cook` cooks it, its mesh decoded by the renderer's loader,
/// and its skeleton.
struct Walker {
    character: Character,
    skeleton: Skeleton,
    mesh: Mesh,
}

impl Walker {
    fn cooked() -> Self {
        let character = Character::walker();
        let cooked = character.cook().expect("the walker cooks");
        let (_, asset) = cooked
            .iter()
            .find(|(published, _)| published.name == WALKER)
            .expect("the walker's mesh is cooked");
        let mesh = MeshLoader.load(&asset.bytes, asset.header.dependencies()).expect("it loads");
        assert_eq!(mesh.materials, [AssetRef::new(AssetId::from_name(WALKER_MATERIAL))]);
        let skeleton = Skeleton::walker(&character);
        assert_eq!(mesh.bones as usize, skeleton.joints(), "a bone a joint");
        Self { character, skeleton, mesh }
    }

    /// The walker, the small mesh and their materials, for the region's arrival.
    fn assets(&self) -> Vec<UntypedHandle> {
        vec![
            handle(WALKER_MATERIAL, plain()),
            handle(WALKER, self.mesh.clone()),
            handle(SMALL_MATERIAL, plain()),
            handle(SMALL, skinned()),
        ]
    }

    /// The farthest a vertex of the mesh is from its origin at rest.
    fn rest_radius(&self) -> f64 {
        let far = self.mesh.vertices.iter().map(|v| norm(&v.position.map(f64::from)));
        far.fold(0.0, f64::max)
    }
}

/// The scene's capacities for `instances` instances of each of `meshes`, with
/// `skinned_vertices` in the pre-pass's output and `palette_bones` in each region.
fn scene_desc<'a>(
    meshes: &[&Mesh],
    instances: u32,
    skinned_vertices: u32,
    palette_bones: u32,
    shaders: SceneShaders<'a>,
) -> SceneDesc<'a> {
    let records = meshes.iter().map(|m| 1 + m.levels.len() + m.parts.len()).sum::<usize>();
    let clusters = meshes.iter().map(|m| m.clusters.len()).sum::<usize>();
    let vertices = meshes.iter().map(|m| m.vertices.len()).sum::<usize>();
    let skins = meshes.iter().map(|m| m.skin.len()).sum::<usize>();
    let index_bytes = meshes.iter().map(|m| m.indices.len()).sum::<usize>().next_multiple_of(4);
    // Every level of every mesh drawn by each instance at once: more than a frame draws.
    let mut triangles = [0; Pipeline::COUNT];
    for mesh in meshes {
        let mut cluster = 0;
        for part in &mesh.parts {
            for c in &mesh.clusters[cluster..cluster + part.clusters as usize] {
                triangles[part.pipeline.index() as usize] += c.triangles * instances;
            }
            cluster += part.clusters as usize;
        }
    }
    SceneDesc {
        static_instances: 1,
        mesh_records: records as u32,
        clusters: clusters as u32,
        vertices: vertices as u32,
        index_bytes: index_bytes as u32,
        skin_vertices: skins as u32,
        materials: meshes.len() as u32,
        // The two defaults, and no texture of the test's own.
        textures: 2,
        texture_bytes: 1024,
        entries: clusters as u32 * instances,
        triangles,
        skinned_vertices,
        palette_bones,
        arrival_bytes: 8 << 20,
        texture_lanes: 1,
        heap: HeapLayout { caller: 0, transients: 0 },
        shaders: Some(shaders),
    }
}

fn row(n: u64, mesh: &str, at: [f64; 3], rotation: [f32; 4], jump: bool) -> InstanceRow {
    InstanceRow {
        key: key(n),
        mesh: AssetRef::new(AssetId::from_name(mesh)),
        transform: RenderTransform { position: position(at), rotation },
        no_interpolate: jump,
    }
}

// ---- The rig ----

/// A renderer with the G-buffer and without the lighting, with the pre-pass's stage and the
/// cull, as `device::gbuffer` makes one.
struct Rig {
    renderer: Renderer,
    graph: RenderGraph,
    input: LatestSample,
    target: ImageHandle,
    extent: Extent,
    tick: u32,
    next: Option<Vec<InstanceRow>>,
    /// The bytes of the pre-pass's output up to its capacity, and of the place stream.
    output_bytes: u64,
    place_bytes: u64,
    /// How long each frame's palettes and `prepare` took on the host, in ms.
    prepared: Vec<f64>,
}

/// What a frame does beside its rows.
#[derive(Default)]
struct Ask<'a> {
    /// The palettes it gives, in order: an instance's key and its bones.
    palettes: &'a [(u64, &'a [BoneTransform])],
    /// Whether it reads back the output, the place stream and the cull's counters.
    read: bool,
    /// Whether it reads back the `Motion` and `Distance` targets.
    images: bool,
    /// Whether it writes [`CANARY`] over the whole output after the pre-pass.
    canary: bool,
    /// The point its first command waits for.
    gate: Option<TimelinePoint>,
}

/// A frame recorded and not yet submitted.
struct Recorded {
    frame: RecordedFrame,
    backs: Vec<(BufferHandle, u64)>,
    upload: Option<BufferHandle>,
    read: bool,
    images: bool,
}

/// A frame submitted.
struct Sent {
    point: TimelinePoint,
    camera: LatchedCamera,
    backs: Vec<(BufferHandle, u64)>,
    upload: Option<BufferHandle>,
    read: bool,
    images: bool,
}

/// What a frame read back.
struct Read {
    output: Vec<u8>,
    places: Vec<u8>,
    counts: CullCounts,
    /// The `Motion` and `Distance` targets, where asked.
    images: Option<[Vec<u8>; 2]>,
}

impl Read {
    fn place(&self, renderer: &Renderer, n: u64) -> InstancePlace {
        let slot = renderer.slots().get(WorldKind::Server, key(n)).expect("a held slot");
        let at = slot.index() as usize * InstancePlace::BYTES as usize;
        let line = self.places[at..at + 64].try_into().expect("a line");
        InstancePlace::from_bytes(line)
    }

    /// The `count` vertices the output holds from vertex `first`.
    fn vertices(&self, first: u32, count: usize) -> Vec<Vertex> {
        let at = first as usize * Vertex::BYTES as usize;
        let bytes = &self.output[at..at + count * Vertex::BYTES as usize];
        bytes.as_chunks::<32>().0.iter().map(Vertex::from_bytes).collect()
    }

    /// Each pixel's motion half floats and whether a surface was drawn there.
    fn motion(&self) -> Vec<Option<[u16; 2]>> {
        let [motion, distance] = self.images.as_ref().expect("the images were read");
        let motions = motion.as_chunks::<8>().0.iter();
        let distances = distance.as_chunks::<4>().0.iter();
        motions
            .zip(distances)
            .map(|(m, d)| {
                (f32::from_le_bytes(*d) != 0.0)
                    .then(|| [u16::from_le_bytes([m[0], m[1]]), u16::from_le_bytes([m[2], m[3]])])
            })
            .collect()
    }
}

impl Rig {
    /// A rig for `instances` dynamic instances of `meshes`, with room in the output for
    /// `skinned_vertices` and in each region for `palette_bones`.
    fn new(
        device: &Arc<dyn Device>,
        meshes: &[&Mesh],
        instances: u32,
        skinned_vertices: u32,
        palette_bones: u32,
        extent: Extent,
    ) -> Self {
        let [scatter, vertex, fragment, tag, vacate, reset, cull, finish, compact, gv, gf, skin] =
            [
                "renderer/scatter.cs_main",
                "renderer/triangle.vs_main",
                "renderer/triangle.fs_main",
                "renderer/tag.cs_main",
                "renderer/vacate.cs_main",
                "renderer/reset.cs_main",
                "renderer/cull.cs_main",
                "renderer/finish.cs_main",
                "renderer/compact.cs_main",
                "renderer/gbuffer.vs_main",
                "renderer/gbuffer.fs_main",
                "renderer/skin.cs_main",
            ]
            .map(cooked);
        let shaders =
            Shaders { scatter: &scatter, vertex: &vertex, fragment: &fragment, target: TARGET };
        let desc =
            RendererDesc { instances, rows: instances + 16, regions: 2, shaders: Some(shaders) };
        let cull = CullShaders { reset: &reset, cull: &cull, finish: &finish, compact: &compact };
        let shaders =
            SceneShaders { tag: &tag, vacate: &vacate, skin: Some(&skin), cull: Some(cull) };
        let scene = scene_desc(meshes, instances, skinned_vertices, palette_bones, shaders);
        let g_buffer = GBufferDesc {
            g_buffer: StagePair { vertex: &gv, fragment: &gf },
            lighting: None,
            lights: 0,
        };
        let renderer = Renderer::with_g_buffer(Arc::clone(device), &desc, &scene, &g_buffer)
            .expect("a renderer");
        let graph = RenderGraph::new(Arc::clone(device), &GraphDesc { jobs: 2, plans: 4 })
            .expect("a graph");
        let target = device
            .create_image(&ImageDesc {
                label: "target",
                format: TARGET,
                extent,
                mips: 1,
                layers: 1,
                usage: ImageUsage::COLOUR.union(ImageUsage::COPY_SOURCE),
                memory: ImageMemory::Own,
                sharing: Sharing::Exclusive,
            })
            .expect("a target");
        let lines = u64::from(instances) + u64::from(scene.static_instances);
        Self {
            renderer,
            graph,
            input: LatestSample::new(),
            target,
            extent,
            tick: 0,
            next: None,
            output_bytes: u64::from(skinned_vertices) * u64::from(Vertex::BYTES),
            place_bytes: lines * u64::from(InstancePlace::BYTES),
            prepared: Vec::new(),
        }
    }

    fn device(&self) -> &Arc<dyn Device> {
        self.renderer.device()
    }

    fn open(&mut self) {
        loop {
            match self.renderer.open().expect("a timeline value") {
                Opened::Ready => return,
                Opened::Wait(point) => {
                    assert!(self.device().wait_timeline(point, PATIENCE).expect("a wait"));
                }
                Opened::Unsubmitted => panic!("a torn frame is followed by `torn`"),
            }
        }
    }

    /// A full pass of `rows` for the next frame, of a tick of its own.
    fn pass(&mut self, rows: Vec<InstanceRow>) {
        assert!(self.next.is_none(), "one pass a frame");
        self.next = Some(rows);
    }

    fn write(&mut self) {
        let Some(rows) = self.next.take() else { return };
        self.tick += 1;
        world_pass(&self.renderer, WorldKind::Server, Tick(self.tick), true, &rows);
    }

    /// Admits the test's region and carries frames until nothing is pending.
    fn arrive(&mut self, ctx: &mut JobContext<'_>, assets: &[UntypedHandle], pivot: Pivot) {
        self.renderer
            .admit(&RegionArrival { region: REGION, assets })
            .expect("the region is admitted");
        for frame in 0.. {
            if self.renderer.scene_stats().pending == 0 && frame > 0 {
                return;
            }
            self.frame(ctx, pivot, &Ask::default());
            assert!(frame < 64, "the region arrives within 64 frames");
        }
    }

    /// A frame from `pivot`, waited for, with what `ask` asks.
    fn frame(
        &mut self,
        ctx: &mut JobContext<'_>,
        pivot: Pivot,
        ask: &Ask<'_>,
    ) -> (LatchedCamera, Option<Read>) {
        let recorded = self.record(ctx, ask);
        let sent = self.send(recorded, pivot);
        let camera = sent.camera;
        (camera, self.read(sent))
    }

    /// The next frame opened, written, given `ask`'s palettes, declared and recorded.
    fn record(&mut self, ctx: &mut JobContext<'_>, ask: &Ask<'_>) -> Recorded {
        self.open();
        self.write();
        let began = std::time::Instant::now();
        for (n, bones) in ask.palettes {
            self.renderer.palette(WorldKind::Server, key(*n), bones).expect("a palette");
        }
        self.renderer.prepare().expect("the frame prepares");
        self.prepared.push(began.elapsed().as_secs_f64() * 1e3);
        let mut decl = FrameDecl::new(1);
        let target = decl.import_image(&ImageImport {
            label: "target",
            image: self.target,
            mips: 1,
            layers: 1,
            sharing: Sharing::Exclusive,
            initial: on(ImageState::Undefined),
            last: on(ImageState::ColourAttachment),
            handoff: None,
            ready: ask.gate,
        });
        let view = FrameView { target, extent: self.extent, fraction: 1.0 };
        let declared = self.renderer.declare(&mut decl, &view).expect("the frame declares");
        let scene = declared.scene.expect("a frame with a scene");
        let device = Arc::clone(self.device());
        let buffer = |label, size, usage, memory| {
            device
                .create_buffer(&BufferDesc {
                    label,
                    size,
                    usage,
                    memory,
                    sharing: Sharing::Exclusive,
                })
                .expect("a buffer")
        };
        let mut upload = None;
        if ask.canary {
            let size = self.output_bytes;
            let source = buffer("canary", size, BufferUsage::COPY_SOURCE, MemoryClass::Upload);
            device.write_buffer(source, 0, size, &mut |bytes| bytes.fill(CANARY)).expect("a write");
            device.flush_buffer(source, 0, size).expect("the flush");
            upload = Some(source);
            let source = decl.import_buffer(&BufferImport {
                label: "canary",
                buffer: source,
                sharing: Sharing::Exclusive,
                initial: on(BufferState::Undefined),
                last: on(BufferState::CopySource),
                ready: None,
            });
            let output = scene.skinned;
            decl.copy_pass(
                &CopyPassDecl {
                    label: "canary",
                    image_sources: &[],
                    image_destinations: &[],
                    buffer_sources: &[source],
                    buffer_destinations: &[output],
                },
                move |pass| {
                    let all = BufferCopy { source_offset: 0, destination_offset: 0, size };
                    pass.copy_buffer(source, output, &[all]);
                },
            );
        }
        let mut backs = Vec::new();
        let mut readback = |decl: &mut FrameDecl, size| {
            let handle =
                buffer("read back", size, BufferUsage::COPY_DESTINATION, MemoryClass::Readback);
            backs.push((handle, size));
            decl.import_buffer(&BufferImport {
                label: "read back",
                buffer: handle,
                sharing: Sharing::Exclusive,
                initial: on(BufferState::Undefined),
                last: on(BufferState::HostRead),
                ready: None,
            })
        };
        if ask.read {
            let cull = scene.cull.expect("a frame with a cull");
            let sources: [(BufferId, u64); 3] = [
                (scene.skinned, self.output_bytes),
                (declared.places, self.place_bytes),
                (cull.counters, u64::from(CullCounts::BYTES)),
            ];
            let copies: Vec<(BufferId, BufferId, u64)> = sources
                .iter()
                .map(|&(source, size)| (source, readback(&mut decl, size), size))
                .collect();
            let sources = sources.map(|(source, _)| source);
            let destinations: Vec<BufferId> = copies.iter().map(|copy| copy.1).collect();
            decl.copy_pass(
                &CopyPassDecl {
                    label: "read back",
                    image_sources: &[],
                    image_destinations: &[],
                    buffer_sources: &sources,
                    buffer_destinations: &destinations,
                },
                move |pass| {
                    for &(source, destination, size) in &copies {
                        let all = BufferCopy { source_offset: 0, destination_offset: 0, size };
                        pass.copy_buffer(source, destination, &[all]);
                    }
                },
            );
        }
        if ask.images {
            let g_buffer = scene.g_buffer.expect("a frame with a G-buffer");
            let pixels = u64::from(self.extent.width * self.extent.height);
            let sources = [g_buffer.targets[3], g_buffer.targets[4]];
            let destinations = [
                readback(&mut decl, pixels * MOTION_BYTES),
                readback(&mut decl, pixels * DISTANCE_BYTES),
            ];
            let extent = self.extent;
            decl.copy_pass(
                &CopyPassDecl {
                    label: "read back",
                    image_sources: &sources,
                    image_destinations: &[],
                    buffer_sources: &[],
                    buffer_destinations: &destinations,
                },
                move |pass| {
                    let rect = Rect { x: 0, y: 0, extent };
                    let all = BufferImageCopy { buffer_offset: 0, mip: 0, layer: 0, rect };
                    for (source, destination) in sources.into_iter().zip(destinations) {
                        pass.copy_image_to_buffer(source, destination, &[all]);
                    }
                },
            );
        }
        let compiled = self.graph.compile(decl).expect("the frame compiles");
        let frame = self.graph.record(compiled, ctx).expect("the frame records");
        Recorded { frame, backs, upload, read: ask.read, images: ask.images }
    }

    /// The recorded frame latched from `pivot` and submitted.
    fn send(&mut self, recorded: Recorded, pivot: Pivot) -> Sent {
        self.input.publish(RawSample { yaw: 0.0, pitch: 0.0, ..RawSample::IDLE });
        let latch = lactose_renderer::CameraLatch {
            pivot: pivot.at,
            input: &self.input,
            boom: pivot.boom,
            projection: PROJECTION,
        };
        let camera = self.renderer.latch(&latch).expect("the latch");
        let point = self.graph.submit(recorded.frame).expect("the frame submits");
        self.renderer.submitted(point);
        let Recorded { backs, upload, read, images, .. } = recorded;
        Sent { point, camera, backs, upload, read, images }
    }

    /// The frame waited for and its readbacks read.
    fn read(&self, sent: Sent) -> Option<Read> {
        let device = Arc::clone(self.device());
        assert!(device.wait_timeline(sent.point, PATIENCE).expect("a wait"), "the frame");
        if let Some(upload) = sent.upload {
            device.destroy_buffer(upload).expect("a destroy");
        }
        let mut bytes = sent.backs.into_iter().map(|(buffer, size)| {
            let mut out = Vec::new();
            device.invalidate_buffer(buffer, 0, size).expect("the invalidate");
            device.read_buffer(buffer, 0, size, &mut |b| out.extend_from_slice(b)).expect("a read");
            device.destroy_buffer(buffer).expect("a destroy");
            out
        });
        let (output, places, counts) = if sent.read {
            let output = bytes.next().expect("the output");
            let places = bytes.next().expect("the places");
            let counters = bytes.next().expect("the counters");
            let counts = CullCounts::from_bytes(counters.as_slice().try_into().expect("144 bytes"));
            (output, places, counts)
        } else {
            (Vec::new(), Vec::new(), CullCounts::from_bytes(&[0; 144]))
        };
        let images = sent
            .images
            .then(|| [bytes.next().expect("the motion"), bytes.next().expect("the distance")]);
        (sent.read || sent.images).then_some(Read { output, places, counts, images })
    }

    fn finish(self) {
        let device = Arc::clone(self.device());
        let Self { renderer, graph, target, .. } = self;
        drop(graph);
        drop(renderer);
        device.destroy_image(target).expect("a destroy");
    }
}

/// Where a frame's camera looks from: its pivot, at yaw and pitch zero, and its boom.
#[derive(Clone, Copy)]
struct Pivot {
    at: RenderPosition,
    boom: f32,
}

impl Pivot {
    fn new(at: [f64; 3], boom: f32) -> Self {
        Self { at: position(at), boom }
    }
}

// ---- The tests ----

/// The palettes a frame gives, each an instance's key and its bones.
type Given = Vec<(u64, Vec<BoneTransform>)>;

/// The keys of section 5's instances, in the order their first palettes are given: the
/// small mesh's first, so that its range lies before a walker's, then four walkers, then the
/// small mesh's last, whose range ends the ranges taken.
const RULE_KEYS: [(u64, &str); 6] =
    [(1, SMALL), (2, WALKER), (3, WALKER), (4, WALKER), (5, WALKER), (6, SMALL)];

/// Section 5's camera: six metres before the row of instances, a metre up.
fn rule_pivot() -> Pivot {
    Pivot::new([0.0, 1.0, 0.0], 6.0)
}

fn rule_rows() -> Vec<InstanceRow> {
    RULE_KEYS
        .iter()
        .enumerate()
        .map(|(at, &(n, mesh))| row(n, mesh, [at as f64 - 2.5, 0.0, 0.0], UNTURNED, true))
        .collect()
}

/// Every instance's output against `SkinVertex::apply` under the palette `given` names
/// for it, and the worst kept. Each range read from the place stream, disjoint from the
/// others, and every byte of the output outside them `outside`'s.
fn check_frame(
    what: &str,
    rig: &Rig,
    read: &Read,
    walker: &Walker,
    given: &Given,
    outside: Option<&[u8]>,
) -> Worst {
    let small = skinned();
    let mut worst = Worst::default();
    let mut ranges = Vec::new();
    for &(n, mesh) in &RULE_KEYS {
        let place = read.place(&rig.renderer, n);
        assert_ne!(place.skin, InstancePlace::NO_SKIN, "{what}: instance {n} is skinned");
        let mesh = if mesh == WALKER { &walker.mesh } else { &small };
        ranges.push((place.skin, place.skin + mesh.vertices.len() as u32, n));
        let palette = &given.iter().find(|(m, _)| *m == n).expect("each instance's palette").1;
        let got = read.vertices(place.skin, mesh.vertices.len());
        for (j, ((got, vertex), skin)) in got.iter().zip(&mesh.vertices).zip(&mesh.skin).enumerate()
        {
            worst.check(&format!("{what}: instance {n}'s vertex {j}"), got, vertex, skin, palette);
        }
    }
    ranges.sort_unstable();
    for pair in ranges.windows(2) {
        assert!(pair[0].1 <= pair[1].0, "{what}: the ranges {ranges:?} are disjoint");
    }
    if let Some(outside) = outside {
        let mut from = 0;
        for &(first, end, _) in ranges.iter().chain([&(rig.output_bytes as u32 / 32, 0, 0)]) {
            let (a, b) = (from as usize * 32, first as usize * 32);
            assert!(read.output[a..b] == outside[a..b], "{what}: the bytes before vertex {first}");
            from = end.max(from);
        }
    }
    worst
}

/// The pre-pass's output equals `SkinVertex::apply` within the bound its doc states, for
/// the walker's palettes and a small mesh's: every key of each clip, seeded random turns and
/// the edge palettes, several instances a frame, each range where the place stream says and
/// a canary intact past them; an instance given no palette keeps its bytes, bit for bit, and
/// is still drawn; and of two palettes given an instance in one frame the second is skinned.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn the_pre_pass_writes_the_host_s_rule_within_its_bound() {
    run("the_pre_pass_writes_the_host_s_rule_within_its_bound", |ctx, device| {
        let walker = Walker::cooked();
        let small = skinned();
        let used = 4 * walker.mesh.vertices.len() + 2 * small.vertices.len();
        // Two groups' room past the ranges, so that a group's stray threads land on the
        // canary.
        let capacity = used as u32 + 128;
        let mut rig = Rig::new(device, &[&walker.mesh, &small], 8, capacity, 8 * 64, EXTENT);
        rig.arrive(ctx, &walker.assets(), rule_pivot());

        // The palettes: each clip's keys, eight random turns, then the edges, four walkers'
        // a frame, the small mesh's two from the walker's bones.
        let skeleton = &walker.skeleton;
        let mut random = Random(0x5eed_0f5c);
        let mut palettes: Vec<(String, Vec<BoneTransform>)> = Vec::new();
        palettes.push(("the rest".to_owned(), skeleton.palette(&skeleton.rests)));
        for (clip, keys) in skeleton.keys(&walker.character).iter().enumerate() {
            for (k, locals) in keys.iter().enumerate() {
                palettes.push((format!("clip {clip}'s key {k}"), skeleton.palette(locals)));
            }
        }
        for turn in 0..8 {
            let locals = skeleton.random(&mut random);
            palettes.push((format!("random turns {turn}"), skeleton.palette(&locals)));
        }
        for (name, palette) in edges(skeleton.joints(), &mut random) {
            palettes.push((name.to_owned(), palette));
        }
        while !palettes.len().is_multiple_of(4) {
            palettes.push(("the rest again".to_owned(), skeleton.palette(&skeleton.rests)));
        }
        let small_edges = edges(1, &mut random);

        // A frame of no palette, which writes the canary over the whole output.
        rig.pass(rule_rows());
        rig.frame(ctx, rule_pivot(), &Ask { canary: true, ..Ask::default() });
        let canary = vec![CANARY; rig.output_bytes as usize];

        let mut all = Worst::default();
        let mut last: Option<(Read, Given)> = None;
        for (frame, four) in palettes.chunks(4).enumerate() {
            let walkers = four.iter().zip(2..).map(|((_, palette), n)| (n, palette.clone()));
            let bone = |at: usize| vec![four[at % 4].1[(frame * 7 + at) % 64]];
            let (first, end) = match frame % 3 {
                0 => (bone(0), bone(1)),
                1 => (small_edges[frame % 4].1.clone(), bone(2)),
                _ => (bone(3), small_edges[(frame + 1) % 4].1.clone()),
            };
            let mut given = vec![(1, first)];
            given.extend(walkers);
            given.push((6, end));
            let asked: Vec<(u64, &[BoneTransform])> =
                given.iter().map(|(n, palette)| (*n, palette.as_slice())).collect();
            rig.pass(rule_rows());
            let ask = Ask { palettes: &asked, read: true, ..Ask::default() };
            let (_, read) = rig.frame(ctx, rule_pivot(), &ask);
            let read = read.expect("a read");
            let names: Vec<&str> = four.iter().map(|(name, _)| name.as_str()).collect();
            let what = format!("frame {frame}, {names:?}");
            let outside = (frame == 0).then_some(canary.as_slice());
            if frame == 0 {
                // The small mesh's first range before a walker's, its last after every other.
                let skin = |n| read.place(&rig.renderer, n).skin;
                assert!(skin(1) < skin(2), "{what}: the first small range lies before a walker's");
                assert!(
                    (1..6).all(|n| skin(n) < skin(6)),
                    "{what}: the last small range ends them"
                );
            }
            all.join(&check_frame(&what, &rig, &read, &walker, &given, outside));
            assert_eq!(read.counts.instances, 6, "{what}: every instance is drawn");
            last = Some((read, given));
        }
        let (before, given) = last.expect("a frame");

        // A frame that gives two instances palettes and the rest none: theirs are
        // unchanged, bit for bit, and every instance is still drawn.
        let dropped = rig.renderer.scene_stats().palettes_dropped;
        let some: Vec<(u64, Vec<BoneTransform>)> =
            vec![(1, vec![BoneTransform::IDENTITY]), (3, palettes[1].1.clone())];
        let asked: Vec<(u64, &[BoneTransform])> =
            some.iter().map(|(n, palette)| (*n, palette.as_slice())).collect();
        rig.pass(rule_rows());
        let (_, read) =
            rig.frame(ctx, rule_pivot(), &Ask { palettes: &asked, read: true, ..Ask::default() });
        let read = read.expect("a read");
        let mut kept = given.clone();
        for (n, palette) in &some {
            kept.iter_mut().find(|(m, _)| m == n).expect("an instance").1 = palette.clone();
        }
        all.join(&check_frame("some palettes", &rig, &read, &walker, &kept, None));
        for &(n, mesh) in &RULE_KEYS {
            if some.iter().any(|(m, _)| *m == n) {
                continue;
            }
            let count = if mesh == WALKER { walker.mesh.vertices.len() } else { 4 };
            let skin = read.place(&rig.renderer, n).skin;
            let range = skin as usize * 32..(skin as usize + count) * 32;
            assert!(
                read.output[range.clone()] == before.output[range],
                "instance {n}, given no palette, keeps its bytes"
            );
        }
        assert_eq!(read.counts.instances, 6, "an instance given no palette is still drawn");

        // A frame that gives one instance two palettes: the second is skinned, and the
        // first counted dropped.
        let twice: Vec<(u64, &[BoneTransform])> =
            vec![(4, palettes[2].1.as_slice()), (4, palettes[3].1.as_slice())];
        rig.pass(rule_rows());
        let (_, read) =
            rig.frame(ctx, rule_pivot(), &Ask { palettes: &twice, read: true, ..Ask::default() });
        let read = read.expect("a read");
        kept.iter_mut().find(|(m, _)| *m == 4).expect("an instance").1 = palettes[3].1.clone();
        all.join(&check_frame("two palettes", &rig, &read, &walker, &kept, None));
        let stats = rig.renderer.scene_stats();
        assert_eq!(stats.palettes_dropped, dropped + 1, "the first of the two is dropped");

        let adapter = rig.device().info().adapter.clone();
        eprintln!(
            "{adapter}: the worst position {:.2} of {POSITION_UNITS} units, the worst normal \
             {:.2} of {NORMAL_UNITS}, over {} vertices, {} normals left out",
            all.position, all.normal, all.compared, all.left_out
        );
        rig.finish();
    });
}

/// The palette that straightens the walker's chain from its top joint to `vertex`'s
/// joint's parent, and the vertex's offset from that parent, along `d`, every other joint at
/// its rest local pose: where the bones of the vertex's two influences both carry it.
/// Returns the palette and the distance from the origin the chain's straightening reaches.
fn straightened(walker: &Walker, vertex: usize, d: [f64; 3]) -> (Vec<BoneTransform>, f64) {
    let skeleton = &walker.skeleton;
    let joint = usize::from(walker.mesh.skin[vertex].joints[0]);
    let last = skeleton.parents[joint].unwrap_or(joint);
    let mut chain = vec![last];
    while let Some(parent) = skeleton.parents[*chain.last().expect("a joint")] {
        chain.push(parent);
    }
    chain.reverse();
    let p = walker.mesh.vertices[vertex].position.map(f64::from);
    // The vertex in the last chain joint's frame at rest.
    let offset = apply(&skeleton.inverse_binds[last], p);
    let mut placed: Vec<Option<Pose>> = vec![None; skeleton.joints()];
    let top = chain[0];
    let mut at = skeleton.rests[top].translation;
    for (k, &j) in chain.iter().enumerate() {
        let next = chain.get(k + 1).map_or(offset, |&child| skeleton.rests[child].translation);
        let rotation = between(unit(next), d);
        placed[j] = Some(Pose { translation: at, rotation });
        let reached = rotate(rotation, next);
        at = [0, 1, 2].map(|i| at[i] + reached[i]);
    }
    let mut places: Vec<Pose> = Vec::with_capacity(skeleton.joints());
    for (j, placed) in placed.iter().enumerate() {
        let place = placed.unwrap_or_else(|| match skeleton.parents[j] {
            None => skeleton.rests[j],
            Some(parent) => compose(places[parent], skeleton.rests[j]),
        });
        places.push(place);
    }
    (skeleton.of_places(&places), norm(&at))
}

/// An instance whose posed vertex is past its mesh's rest radius stays drawn while that
/// vertex is in view: the walker posed with one chain straightened along `d`, `d` turned
/// by the instance into the bottom plane's inward normal, stepped from where the rest
/// radius's sphere is wholly outside the plane and the vertex inside, to where every vertex
/// is outside. At each step a vertex inside every plane, in 64-bit floats from the host's
/// skinning, means the cull drew the instance, as its counters read back say.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn a_vertex_past_the_rest_radius_keeps_its_instance_drawn() {
    run("a_vertex_past_the_rest_radius_keeps_its_instance_drawn", |ctx, device| {
        let walker = Walker::cooked();
        let rest = walker.rest_radius();
        let top = walker.skeleton.parents.iter().position(Option::is_none).expect("a top joint");
        let reach = walker.skeleton.rests[top].translation;
        let d = if norm(&reach) > 1e-6 { unit(reach) } else { [0.0, 1.0, 0.0] };
        // The vertex the straightening carries farthest.
        let (vertex, (palette, far)) = (0..walker.mesh.vertices.len())
            .map(|v| (v, straightened(&walker, v, d)))
            .max_by(|a, b| a.1.1.total_cmp(&b.1.1))
            .expect("vertices");
        let radius = f64::from(walker.mesh.radius);
        eprintln!(
            "vertex {vertex} straightened to {far:.4} m; the mesh's radius {radius:.4} m, the \
             rest radius {rest:.4} m"
        );
        assert!(far > rest + 0.1, "the posed vertex is past the rest radius");
        assert!(far <= radius * (1.0 + 1e-6), "the mesh's radius bounds the pose");
        let skinned_vertices: Vec<Vertex> = walker
            .mesh
            .vertices
            .iter()
            .zip(&walker.mesh.skin)
            .map(|(vertex, skin)| skin.apply(vertex, &palette))
            .collect();

        let pivot = Pivot::new([0.0; 3], 10.0);
        let mut rig = Rig::new(device, &[&walker.mesh, &skinned()], 2, 8192, 2 * 64, EXTENT);
        rig.arrive(ctx, &walker.assets(), pivot);
        // The view the latch writes, and the bottom plane's.
        rig.pass(vec![row(1, WALKER, [0.0, 0.0, -10.0], UNTURNED, true)]);
        let asked = [(1, palette.as_slice())];
        let (camera, _) = rig.frame(ctx, pivot, &Ask { palettes: &asked, ..Ask::default() });
        let view = ViewData::orbit(
            pivot.at,
            camera.yaw,
            camera.pitch,
            pivot.boom,
            PROJECTION,
            EXTENT,
            ViewData::RANGE_MAX,
        );
        assert_eq!(view.camera, camera.data, "the view is the latched camera's");
        let planes = view.planes.map(|plane| plane.map(f64::from));
        let bottom = planes[2];
        let n = [bottom[0], bottom[1], bottom[2]];
        // A point on the bottom plane six metres before the eye, square to the view.
        let eye = view.eye.map(f64::from);
        let base = {
            let ahead = [eye[0], eye[1], eye[2] - 6.0];
            let off = dot(n, ahead) + bottom[3];
            [0, 1, 2].map(|i| ahead[i] - off * n[i])
        };
        let turn = between(d, n);
        let rotation = turn.map(|c| c as f32);
        let turn = rotation.map(f64::from);
        let inside = |origin: [f64; 3]| {
            skinned_vertices.iter().any(|vertex| {
                let at = rotate(turn, vertex.position.map(f64::from));
                let world = [0, 1, 2].map(|i| origin[i] + at[i]);
                planes
                    .iter()
                    .all(|p| p[0] * world[0] + p[1] * world[1] + p[2] * world[2] + p[3] > 1e-3)
            })
        };
        // From where the rest sphere is wholly outside and the vertex inside, to where every
        // vertex is outside, each step clear of the cull's margin and of the vertex's plane.
        let (start, end) = (rest + 0.25 * (far - rest), far + 0.1);
        let steps = 12;
        let mut drawn_inside = 0;
        for step in 0..=steps {
            let s = -(start + (end - start) * f64::from(step) / f64::from(steps));
            let origin = [0, 1, 2].map(|i| base[i] + s * n[i]);
            rig.pass(vec![row(1, WALKER, origin, rotation, true)]);
            let (_, read) = rig.frame(ctx, pivot, &Ask { read: true, ..Ask::default() });
            let read = read.expect("a read");
            let place = read.place(&rig.renderer, 1);
            let margin = view.margin(&place, walker.mesh.radius).planes[2];
            let centre = place.centre(1.0, view.camera.cell).map(f64::from);
            let clear = (dot(n, centre) + bottom[3] + radius).abs();
            assert!(clear > f64::from(margin), "step {step}: clear of the cull's margin");
            let any = inside(origin);
            if step == 0 {
                assert!(s < -rest - f64::from(margin), "step 0: the rest sphere is outside");
                assert!(any, "step 0: the posed vertex is in view");
            }
            if step == steps {
                assert!(!any, "the last step: every vertex is outside");
            }
            if any {
                assert_eq!(read.counts.instances, 1, "step {step}: a vertex in view is drawn");
                drawn_inside += 1;
            }
        }
        eprintln!("{drawn_inside} of {} steps had a vertex in view, each drawn", steps + 1);
        rig.finish();
    });
}

/// A sample of factors alone, whose motion half floats `GBufferTexel::pack` writes.
fn sample() -> SurfaceSample {
    SurfaceSample {
        base_colour: [1.0; 3],
        alpha: 1.0,
        normal: [0.0, 0.0, 1.0],
        roughness: 1.0,
        emissive: [0.0; 3],
        metallic: 0.0,
        occlusion: 1.0,
        model: SurfaceSample::STANDARD,
    }
}

/// A half float's bits as an integer ordered as its value.
fn ordered(bits: u16) -> i32 {
    let magnitude = i32::from(bits & 0x7fff);
    if bits & 0x8000 != 0 { -magnitude } else { magnitude }
}

/// Each pixel of an [`EXTENT`] target, in the order the targets are read back: whether its
/// centre lies inside the convex quad whose corners `corners` gives in order by more than
/// `margin` pixels (`Some(true)`), outside it by more (`Some(false)`), or neither.
fn held_by(camera: &LatchedCamera, corners: [[f64; 3]; 4], margin: f64) -> Vec<Option<bool>> {
    let (width, height) = (f64::from(EXTENT.width), f64::from(EXTENT.height));
    // Clip space's y is up and the target's first row its top (`lactose-rhi-api`).
    let at = corners.map(|corner| {
        let [x, y, _, w] = camera.data.clip(corner.map(|c| c as f32)).map(f64::from);
        [(x / w + 1.0) / 2.0 * width, (1.0 - y / w) / 2.0 * height]
    });
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let turn = cross(at[0], at[1], at[2]).signum();
    let pixels = (0..EXTENT.height).flat_map(|y| (0..EXTENT.width).map(move |x| (x, y)));
    pixels
        .map(|(x, y)| {
            let centre = [f64::from(x) + 0.5, f64::from(y) + 0.5];
            let inside = (0..4).map(|i| {
                let (a, b) = (at[i], at[(i + 1) % 4]);
                turn * cross(a, b, centre) / norm(&[b[0] - a[0], b[1] - a[1]])
            });
            let least = inside.fold(f64::INFINITY, f64::min);
            (least.abs() > margin).then_some(least > 0.0)
        })
        .collect()
}

/// A skinned vertex's motion is its instance's: with the row and the camera still and a
/// palette that moves every vertex, the `Motion` target over the walker's pixels and the
/// small mesh's holds zero, either sign, exactly; and with the small mesh moved in the image
/// plane it holds the host's motion within `device::gbuffer`'s comparison. The moved frame's
/// palette moves the quad from where the frame before's left it, so the pixels it covers are
/// those the host's projection of this frame's pose holds (hazard row 9).
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn a_skinned_vertex_s_motion_is_its_instance_s() {
    run("a_skinned_vertex_s_motion_is_its_instance_s", |ctx, device| {
        let walker = Walker::cooked();
        let pivot = Pivot::new([0.0, 1.0, 0.0], 4.0);
        let mut rig = Rig::new(device, &[&walker.mesh, &skinned()], 4, 8192, 4 * 64, EXTENT);
        rig.arrive(ctx, &walker.assets(), pivot);
        let skeleton = &walker.skeleton;
        let keys = skeleton.keys(&walker.character);
        let (one, two) = (skeleton.palette(&keys[1][0]), skeleton.palette(&keys[1][2]));
        let mut nudge = BoneTransform::IDENTITY;
        (nudge.rows[0][3], nudge.rows[1][3]) = (0.05, -0.03);
        // The small quad two metres before the eye, its centre on the view's axis.
        let quad = [-0.25, 0.75, 2.0];
        let rows = || {
            vec![
                row(1, WALKER, [-0.6, 0.0, 0.0], UNTURNED, true),
                row(2, SMALL, quad, UNTURNED, true),
            ]
        };

        // Still: the rows and the camera unchanged, the palettes changed.
        rig.pass(rows());
        let first = [(1, one.as_slice()), (2, &[BoneTransform::IDENTITY][..])];
        let ask = Ask { palettes: &first, read: true, ..Ask::default() };
        let (_, before) = rig.frame(ctx, pivot, &ask);
        rig.pass(rows());
        let second = [(1, two.as_slice()), (2, &[nudge][..])];
        let ask = Ask { palettes: &second, read: true, images: true, ..Ask::default() };
        let (_, after) = rig.frame(ctx, pivot, &ask);
        let (before, after) = (before.expect("a read"), after.expect("a read"));
        let moved = (1..=2).map(|n| {
            let count = if n == 1 { walker.mesh.vertices.len() } else { 4 };
            let (a, b) = (before.place(&rig.renderer, n).skin, after.place(&rig.renderer, n).skin);
            let (a, b) = (before.vertices(a, count), after.vertices(b, count));
            let step = a.iter().zip(&b).map(|(a, b)| {
                norm(&[0, 1, 2].map(|i| f64::from(b.position[i]) - f64::from(a.position[i])))
            });
            step.fold(0.0, f64::max)
        });
        for (n, step) in (1..).zip(moved) {
            assert!(step > 0.01, "instance {n}'s palette moved its vertices {step} m");
        }
        let pixels: Vec<[u16; 2]> = after.motion().into_iter().flatten().collect();
        assert!(pixels.len() > 100, "the instances cover {} pixels", pixels.len());
        for motion in &pixels {
            assert!(
                motion.iter().all(|&half| half & 0x7fff == 0),
                "a still instance's motion is zero: {motion:x?}"
            );
        }
        eprintln!("{} pixels of still instances, each motion zero", pixels.len());

        // The control: the small quad alone, moved a tenth of a metre right in the image
        // plane between two ticks, under the still camera.
        rig.pass(vec![row(2, SMALL, quad, UNTURNED, true)]);
        let ask = Ask { palettes: &first[1..], ..Ask::default() };
        rig.frame(ctx, pivot, &ask);
        let moved_to = [quad[0] + 0.1, quad[1], quad[2]];
        rig.pass(vec![row(2, SMALL, moved_to, UNTURNED, false)]);
        let ask = Ask { palettes: &second[1..], images: true, ..Ask::default() };
        let (camera, read) = rig.frame(ctx, pivot, &ask);
        let read = read.expect("a read");
        // Every point of the quad has the same motion: it is square to the view.
        let centre = [moved_to[0] + 0.25 + 0.05, moved_to[1] + 0.25 - 0.03, moved_to[2]];
        let now = centre.map(|c| c as f32);
        let earlier = [now[0] - 0.1, now[1], now[2]];
        let want =
            lactose_renderer::MotionView::motion(camera.data.clip(now), camera.data.clip(earlier));
        assert!(want[0] > 0.01 && want[1] == 0.0, "the instance moved right: {want:?}");
        let packed = GBufferTexel::pack(&sample(), want, 2.0).motion;
        let drawn = read.motion();
        // The quad's corners under this frame's palette and under the frame before's: each
        // pixel whose centre the first holds is drawn and each it leaves out is not, and some
        // of each lie the other way of the second.
        let quad_at = |[x, y]: [f64; 2]| {
            [[0.0, 0.0], [0.5, 0.0], [0.5, 0.5], [0.0, 0.5]]
                .map(|[a, b]| [moved_to[0] + a + x, moved_to[1] + b + y, moved_to[2]])
        };
        let posed = held_by(&camera, quad_at([0.05, -0.03]), 0.05);
        let before = held_by(&camera, quad_at([0.0, 0.0]), 0.05);
        let mut changed = [0; 2];
        for (pixel, (posed, before)) in posed.iter().zip(&before).enumerate() {
            let Some(posed) = *posed else { continue };
            assert_eq!(drawn[pixel].is_some(), posed, "pixel {pixel}: this frame's pose");
            if *before == Some(!posed) {
                changed[usize::from(posed)] += 1;
            }
        }
        assert!(changed.iter().all(|&n| n > 0), "the pose changes pixels {changed:?}");
        eprintln!("{changed:?} pixels left and drawn by this frame's pose, as the host's");
        let pixels: Vec<[u16; 2]> = drawn.into_iter().flatten().collect();
        assert!(pixels.len() > 50, "the quad covers {} pixels", pixels.len());
        let mut worst = 0;
        for motion in &pixels {
            for axis in 0..2 {
                let off = ordered(motion[axis]).abs_diff(ordered(packed[axis]));
                assert!(off <= 1, "{motion:x?} against {packed:x?}");
                worst = worst.max(off);
            }
        }
        eprintln!("{} pixels of a moved instance, within {worst} of the host's", pixels.len());
        rig.finish();
    });
}

/// A mesh is skinned in the frame whose arrivals make it resident (hazard row 12): with a
/// palette given every frame from the region's admission, each instance's first frame with a
/// range reads back that frame's palette's skinning of the mesh within the bound, and every
/// frame before it dropped the palette.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn a_mesh_is_skinned_in_the_frame_it_arrives() {
    run("a_mesh_is_skinned_in_the_frame_it_arrives", |ctx, device| {
        let walker = Walker::cooked();
        let small = skinned();
        let mut rig = Rig::new(device, &[&walker.mesh, &small], 4, 8192, 4 * 64, EXTENT);
        let pivot = rule_pivot();
        rig.renderer
            .admit(&RegionArrival { region: REGION, assets: &walker.assets() })
            .expect("the region is admitted");
        rig.pass(vec![
            row(1, WALKER, [-0.6, 0.0, 0.0], UNTURNED, true),
            row(2, SMALL, [0.6, 0.0, 0.0], UNTURNED, true),
        ]);
        let mut random = Random(0x5eed_a771);
        let mut first: [Option<u32>; 2] = [None; 2];
        let mut worst = Worst::default();
        for frame in 0_u32.. {
            assert!(frame < 64, "the region arrives within 64 frames");
            // A palette of its own each frame, so that the first frame's skinning is its own.
            let walker_palette = walker.skeleton.palette(&walker.skeleton.random(&mut random));
            let mut nudge = BoneTransform::IDENTITY;
            nudge.rows[0][3] = 0.01 * f32::from(u16::try_from(frame).expect("few frames"));
            let given = [(1, walker_palette.as_slice()), (2, &[nudge][..])];
            let dropped = rig.renderer.scene_stats().palettes_dropped;
            let ask = Ask { palettes: &given, read: true, ..Ask::default() };
            let (_, read) = rig.frame(ctx, pivot, &ask);
            let read = read.expect("a read");
            for (at, (n, palette)) in given.iter().enumerate() {
                let place = read.place(&rig.renderer, *n);
                if first[at].is_some() || place.skin == InstancePlace::NO_SKIN {
                    continue;
                }
                first[at] = Some(frame);
                let mesh = if *n == 1 { &walker.mesh } else { &small };
                let got = read.vertices(place.skin, mesh.vertices.len());
                let vertices = got.iter().zip(&mesh.vertices).zip(&mesh.skin).enumerate();
                for (j, ((got, vertex), skin)) in vertices {
                    let what = format!("frame {frame}: instance {n}'s vertex {j}");
                    worst.check(&what, got, vertex, skin, palette);
                }
            }
            // The palettes of instances not yet skinned, and only those, were dropped.
            let unskinned = first.iter().filter(|first| first.is_none()).count() as u64;
            let now = rig.renderer.scene_stats().palettes_dropped;
            assert_eq!(now - dropped, unskinned, "frame {frame}: the palettes dropped");
            if first.iter().all(Option::is_some) {
                assert_eq!(rig.renderer.scene_stats().pending, 0, "both resident");
                break;
            }
        }
        eprintln!("first skinned at frames {first:?}; worst {worst:?}");
        rig.finish();
    });
}

/// A frame in flight skins from its own region's palettes while the host writes the next
/// region's: frame N, held behind a gate on its target's import, skins palette A and copies
/// its output; frame N + 1 gives the same instance palette B and is submitted; frame N, let
/// go, read A's skinning within the bound and not B's.
#[test]
#[ignore = "needs a GPU; run by `cargo xtask gpu`"]
fn a_held_frame_skins_its_own_region_s_palettes() {
    run("a_held_frame_skins_its_own_region_s_palettes", |ctx, device| {
        let walker = Walker::cooked();
        let pivot = rule_pivot();
        let mut rig = Rig::new(device, &[&walker.mesh, &skinned()], 2, 8192, 2 * 64, EXTENT);
        rig.arrive(ctx, &walker.assets(), pivot);
        let skeleton = &walker.skeleton;
        let keys = skeleton.keys(&walker.character);
        let (a, b) = (skeleton.palette(&keys[2][1]), skeleton.palette(&keys[1][3]));
        let rows = || vec![row(1, WALKER, [0.0; 3], UNTURNED, true)];

        // The range taken, and frame N's plan compiled, in frames of their own.
        for _ in 0..2 {
            rig.pass(rows());
            let ask = Ask { palettes: &[(1, b.as_slice())], read: true, ..Ask::default() };
            rig.frame(ctx, pivot, &ask);
        }

        let gate =
            TimelinePoint { timeline: device.create_timeline(0).expect("a timeline"), value: 1 };
        rig.pass(rows());
        let ask =
            Ask { palettes: &[(1, a.as_slice())], read: true, gate: Some(gate), ..Ask::default() };
        let recorded = rig.record(ctx, &ask);
        let held = rig.send(recorded, pivot);
        rig.pass(rows());
        let ask = Ask { palettes: &[(1, b.as_slice())], read: true, ..Ask::default() };
        let recorded = rig.record(ctx, &ask);
        let next = rig.send(recorded, pivot);
        let value = device.timeline_value(held.point.timeline).expect("the value");
        assert!(value < held.point.value, "frame N was held until frame N + 1 was submitted");
        device.signal_timeline(gate).expect("the gate's signal");
        let held = rig.read(held).expect("a read");
        let next = rig.read(next).expect("a read");

        let count = walker.mesh.vertices.len();
        let mut worst = Worst::default();
        for (what, read, palette, other) in
            [("frame N", &held, &a, &b), ("frame N + 1", &next, &b, &a)]
        {
            let mut apart = 0;
            let skin = read.place(&rig.renderer, 1).skin;
            let got = read.vertices(skin, count);
            for (j, ((got, vertex), weights)) in
                got.iter().zip(&walker.mesh.vertices).zip(&walker.mesh.skin).enumerate()
            {
                worst.check(&format!("{what}'s vertex {j}"), got, vertex, weights, palette);
                let not = weights.apply(vertex, other);
                let off =
                    (0..3).map(|i| (got.position[i] - not.position[i]).abs()).fold(0.0, f32::max);
                if off > 0.01 {
                    apart += 1;
                }
            }
            // With one palette buffer for every region, frame N reads B and none is apart.
            assert!(apart > 0, "{what}: {apart} vertices apart from the other palette's");
            eprintln!("{what}: {apart} vertices a centimetre or more from the other palette's");
        }
        eprintln!("{worst:?}");
        rig.finish();
    });
}

/// A clip's sample at `phase`, a fraction of its intervals: the key the phase falls after
/// and the one after it blended by the fraction between, each joint's.
#[cfg(target_os = "macos")]
fn sampled(keys: &[Vec<Pose>], phase: f64) -> Vec<Pose> {
    let position = phase * (keys.len() - 1) as f64;
    let a = (position.floor() as usize).min(keys.len() - 2);
    let fraction = position - a as f64;
    keys[a].iter().zip(&keys[a + 1]).map(|(&from, &to)| nlerp(from, to, fraction)).collect()
}

/// `sorted`'s value at the quantile `q`, the nearest rank.
#[cfg(target_os = "macos")]
fn quantile(sorted: &[f64], q: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

/// The median, least, ninth decile and greatest of `values`, in ms.
#[cfg(target_os = "macos")]
fn spread(values: &[f64]) -> String {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    format!(
        "median {:.3}, least {:.3}, ninth decile {:.3}, greatest {:.3} ms",
        quantile(&sorted, 0.5),
        sorted[0],
        quantile(&sorted, 0.9),
        sorted[sorted.len() - 1],
    )
}

/// The pre-pass's GPU time for 256 walkers (`README.md`, "Skinning"): steering, with no
/// gate. 256 walkers sixteen by sixteen before the camera at 2560 by 1440, on a renderer with
/// the G-buffer and without the lighting, each with a palette of the clips at spread phases,
/// a quarter of them blending two clips. Each reading is `device::cull`'s band's loop
/// (`filled`): ten seconds, then sixty frames submitted one at a time with the fillers
/// between them, each frame's `MetalDevice::gpu_time` read. Reading A gives every walker its
/// palette each frame; reading B gives none, so the instances keep their ranges and draw the
/// same vertices, and the pass records no dispatch. A and B alternate, `LACTOSE_GPU_SKIN`
/// rounds of each; the pre-pass's cost is A's median less B's. On the host, each frame's
/// palettes and `prepare`.
///
/// Run by name, in release, on native Metal with no validator, under the GPU lock.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "a measurement: run by name in release on native Metal, with LACTOSE_GPU_SKIN set"]
fn the_pre_pass_s_gpu_time_for_256_walkers() {
    use std::time::Duration;

    use lactose_rhi_api::{DeviceRequest, HEAP_SLOTS_DEFAULT, SAMPLERS_DEFAULT};
    use lactose_rhi_metal::MetalDevice;

    use super::Kept;
    use crate::common::{executor, in_job};
    use crate::shared::band::Pace;
    use crate::shared::filled::{Fillers, filled, filler_pipeline};

    const TEST: &str = "the_pre_pass_s_gpu_time_for_256_walkers";
    const WALKERS: u32 = 256;
    let Ok(rounds) = std::env::var("LACTOSE_GPU_SKIN") else {
        eprintln!("{TEST}: skipped, a measurement run by name with LACTOSE_GPU_SKIN set");
        return;
    };
    let rounds: usize = rounds.parse().expect("LACTOSE_GPU_SKIN is a count of rounds");
    // A validator serialises the GPU's work and slows it: such a reading is not the frame's.
    let validated = [
        "MTL_DEBUG_LAYER",
        "MTL_DEBUG_LAYER_WARNING_MODE",
        "MTL_SHADER_VALIDATION",
        "MTL_SHADER_VALIDATION_REPORT_TO_STDERR",
    ]
    .iter()
    .any(|name| std::env::var_os(name).is_some());
    assert!(super::on_metal() && !validated, "{TEST} reads native Metal with no validator");
    let sink = Arc::new(Kept::default());
    let request = DeviceRequest {
        adapter: None,
        surface: None,
        heap_slots: HEAP_SLOTS_DEFAULT,
        samplers: SAMPLERS_DEFAULT,
        pipeline_cache: Vec::new(),
        messages: Arc::clone(&sink) as _,
    };
    let metal = Arc::new(MetalDevice::new(request).expect("a Metal device"));
    let device: Arc<dyn Device> = Arc::clone(&metal) as _;
    let executor = executor(2);
    let walker = Walker::cooked();

    // Each walker's palette: a clip at a phase spread by the golden ratio, every fourth
    // blended halfway toward the next clip at another phase.
    let skeleton = &walker.skeleton;
    let keys = skeleton.keys(&walker.character);
    let golden = 0.618_033_988_749_895;
    let palettes: Vec<(u64, Vec<BoneTransform>)> = (0..u64::from(WALKERS))
        .map(|n| {
            let clip = n as usize % keys.len();
            let phase = (n as f64 * golden).fract();
            let mut locals = sampled(&keys[clip], phase);
            if n % 4 == 0 {
                let other = sampled(&keys[(clip + 1) % keys.len()], (phase + 0.5).fract());
                locals = locals.iter().zip(&other).map(|(&a, &b)| nlerp(a, b, 0.5)).collect();
            }
            (n + 1, skeleton.palette(&locals))
        })
        .collect();
    let rows: Vec<InstanceRow> = (0..u64::from(WALKERS))
        .map(|n| {
            let at = [(n % 16) as f64 * 1.2 - 9.0, 0.0, -((n / 16) as f64) * 1.2];
            row(n + 1, WALKER, at, UNTURNED, true)
        })
        .collect();
    let pivot = Pivot::new([0.0, 1.0, 0.0], 25.0);
    let extent = Extent { width: 2560, height: 1440 };
    let skinned_vertices = WALKERS * walker.mesh.vertices.len() as u32;
    let assets = vec![handle(WALKER_MATERIAL, plain()), handle(WALKER, walker.mesh.clone())];
    let mesh = walker.mesh.clone();
    let (made, given) = (Arc::clone(&device), palettes.clone());
    let mut rig = in_job(&executor, move |ctx| {
        let mut rig = Rig::new(&made, &[&mesh], WALKERS, skinned_vertices, WALKERS * 64, extent);
        rig.arrive(ctx, &assets, pivot);
        rig.pass(rows);
        let asked: Vec<(u64, &[BoneTransform])> =
            given.iter().map(|(n, palette)| (*n, palette.as_slice())).collect();
        let ask = Ask { palettes: &asked, read: true, ..Ask::default() };
        let (_, read) = rig.frame(ctx, pivot, &ask);
        let read = read.expect("a read");
        assert_eq!(read.counts.instances, WALKERS, "every walker is drawn");
        rig
    });
    let palettes = Arc::new(palettes);
    let pipeline = filler_pipeline(&*device);
    let mut fillers = Some(Fillers::start(&metal, pipeline));
    let (mut times, mut hosts) = ([Vec::new(), Vec::new()], [Vec::new(), Vec::new()]);
    for round in 0..rounds {
        for (reading, skins) in [("A", true), ("B", false)] {
            let palettes = Arc::clone(&palettes);
            let mut held = fillers.take().expect("the fillers");
            let (back, serial, host, held) = in_job(&executor, move |ctx| {
                let moved = |rig: &mut Rig, ctx: &mut JobContext<'_>| {
                    let asked: Vec<(u64, &[BoneTransform])> = if skins {
                        palettes.iter().map(|(n, palette)| (*n, palette.as_slice())).collect()
                    } else {
                        Vec::new()
                    };
                    rig.record(ctx, &Ask { palettes: &asked, ..Ask::default() }).frame
                };
                let sent = |rig: &mut Rig, frame: RecordedFrame| {
                    let recorded = Recorded {
                        frame,
                        backs: Vec::new(),
                        upload: None,
                        read: false,
                        images: false,
                    };
                    let sent = rig.send(recorded, pivot);
                    (sent.point, rig.graph.last_frame_points().to_vec())
                };
                let pace = Pace { warm: Duration::from_secs(10), frames: 60, gap: Duration::ZERO };
                rig.prepared.clear();
                let serial = filled(&mut rig, ctx, &mut held, pace, &moved, &sent);
                assert_eq!(serial.untimed, 0, "no frame overlaps another");
                // The frames read: those recorded after the warm-up's.
                let host = rig.prepared[serial.warmed..].to_vec();
                (rig, serial, host, held)
            });
            rig = back;
            fillers = Some(held);
            let at = usize::from(!skins);
            let mut sorted = host.clone();
            sorted.sort_by(f64::total_cmp);
            eprintln!(
                "{TEST}: round {round}, reading {reading} ({} palettes a frame): the frame's GPU \
                 time {}; the host's palettes and prepare {}, ninety-ninth centile {:.3} ms",
                if skins { WALKERS } else { 0 },
                spread(&serial.times),
                spread(&host),
                quantile(&sorted, 0.99),
            );
            times[at].extend(serial.times);
            hosts[at].extend(host);
        }
    }
    let centile = |values: &[f64], q: f64| {
        let mut sorted = values.to_vec();
        sorted.sort_by(f64::total_cmp);
        quantile(&sorted, q)
    };
    let fillers = fillers.expect("the fillers");
    eprintln!(
        "{TEST}: on {}, fillers of {} rounds, {:.3} ms a dispatch at their sizing. GPU, A: {}; \
         B: {}. The pre-pass: {:.3} ms, A's median less B's. The host's palettes and prepare, \
         A: {}, ninety-ninth centile {:.3} ms; B: {}",
        device.info().adapter,
        fillers.rounds,
        fillers.sized,
        spread(&times[0]),
        spread(&times[1]),
        centile(&times[0], 0.5) - centile(&times[1], 0.5),
        spread(&hosts[0]),
        centile(&hosts[0], 0.99),
        spread(&hosts[1]),
    );
    fillers.end();
    in_job(&executor, move |_| rig.finish());
    device.destroy_compute_pipeline(pipeline).expect("a destroy");
    executor.shutdown();
    drop(device);
    assert_eq!(Arc::strong_count(&metal), 1, "the test holds the device's last reference");
    drop(metal);
    let texts = sink.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(texts.is_empty(), "the layer or the driver spoke: {texts:?}");
}
