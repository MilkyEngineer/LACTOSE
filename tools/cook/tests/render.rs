//! The render skeleton and render clip kinds (`README.md`, "The render skeleton kind" and
//! "The render clip kind"): the knight's render skeleton and a clip added to it, golden by
//! their published versions; each kind's bytes a function of its own reading; the same bytes
//! from a source cooked twice and with its keys reversed; and each refusal.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use crate::common;

use common::{Gltf, knight, knight_bin, version_of};
use lactose_asset_api::{AssetId, AssetRef, CookedAsset};
use lactose_cook::{Published, cook_in_memory};
use lactose_core::{Error, ErrorKind};
use lactose_presentation::{JointPose, RenderClip, RenderJoint, RenderSkeleton};
use lactose_renderer::BoneTransform;
use serde_json::{Value, json};

/// The knight's files at the sources' root, its JSON as a value.
fn knight_source() -> (Value, Vec<u8>) {
    (serde_json::from_slice(&knight()).unwrap(), knight_bin())
}

/// The source `json` and `bin` as the files `knight.gltf` and `knight.bin`.
fn files(json: &Value, bin: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut json = json.clone();
    json["buffers"][0]["byteLength"] = json!(bin.len());
    BTreeMap::from([
        ("knight.gltf".to_owned(), serde_json::to_vec_pretty(&json).unwrap()),
        ("knight.bin".to_owned(), bin.to_vec()),
    ])
}

fn cooked(json: &Value, bin: &[u8]) -> Vec<(Published, CookedAsset)> {
    cook_in_memory(&files(json, bin)).expect("the source cooks")
}

fn refused(json: &Value, bin: &[u8]) -> Error {
    cook_in_memory(&files(json, bin)).map(|_| ()).expect_err("the source is refused")
}

/// The cooked asset of `name`.
fn asset<'a>(cooked: &'a [(Published, CookedAsset)], name: &str) -> &'a (Published, CookedAsset) {
    let found = cooked.iter().find(|(published, _)| published.name == name);
    found.unwrap_or_else(|| panic!("{name} is cooked"))
}

/// Appends an accessor of `FLOAT` components of `shape` holding `values` to the source, in a
/// view of its own: its index.
fn floats(json: &mut Value, bin: &mut Vec<u8>, shape: &str, values: &[f32]) -> usize {
    let mut gltf = Gltf { json: json.clone(), bin: std::mem::take(bin) };
    let index = gltf.floats(shape, values);
    (*json, *bin) = (gltf.json, gltf.bin);
    index
}

/// Adds an animation `name` to the source: its key times, then each channel's node, path and
/// values, every sampler `LINEAR` on the one input accessor.
fn animate(
    json: &mut Value,
    bin: &mut Vec<u8>,
    name: &str,
    times: &[f32],
    channels: &[(usize, &str, &[f32])],
) {
    let input = floats(json, bin, "SCALAR", times);
    let mut samplers = Vec::new();
    let mut targets = Vec::new();
    for (sampler, &(node, path, values)) in channels.iter().enumerate() {
        let shape = if path == "rotation" { "VEC4" } else { "VEC3" };
        let output = floats(json, bin, shape, values);
        samplers.push(json!({ "input": input, "output": output, "interpolation": "LINEAR" }));
        targets.push(json!({ "sampler": sampler, "target": { "node": node, "path": path } }));
    }
    let animation = json!({ "name": name, "channels": targets, "samplers": samplers });
    let object = json.as_object_mut().unwrap();
    let list = object.entry("animations").or_insert_with(|| json!([])).as_array_mut().unwrap();
    list.push(animation);
}

/// The knight's clip `turn`: two frames at 30 a second, `chest` turned half a turn about z in
/// the second, and `hips` translated to its rest in both.
fn turn(json: &mut Value, bin: &mut Vec<u8>) {
    let rotations: &[f32] = &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0];
    let translations: &[f32] = &[0.0, 1.0, 0.0, 0.0, 1.0, 0.0];
    let channels = [(3, "rotation", rotations), (1, "translation", translations)];
    animate(json, bin, "turn", &[0.0, 1.0 / 30.0], &channels);
}

fn pose(translation: [f32; 3], rotation: [f32; 4]) -> JointPose {
    JointPose { translation, rotation }
}

fn rows(rows: [[f32; 4]; 3]) -> BoneTransform {
    BoneTransform { rows }
}

/// The knight's render skeleton, worked out by hand from `knight.gltf`.
fn knight_render_skeleton() -> RenderSkeleton {
    // A top joint's rest is the nodes above it composed, `Armature` then `hips`, and turned
    // half a turn about +Y: `(x, y, z)` to `(-x, y, -z)`, and the rotation `(0, 1, 0, 0)`
    // times its own. Each inverse bind is the inverse of that turn times the joint's place
    // at rest in the root space: `hips` at (0, 1, 0.5) unturned, `spine_twist` at
    // (0, 1.25, 0.5) turned half about +Y, `chest` at (0, 1.375, 0) turned so, `head` at
    // (0, 1.625, 0) unturned, `hand_r` at (-0.25, 1.375, 0) turned by the half turn and its
    // own `(0.5, 0.5, 0.5, 0.5)`, which takes x to y, y to z and z to x, and `head_end` at
    // (0, 1.75, 0) unturned.
    let joint = |parent, rest, inverse_bind| RenderJoint { parent, rest, inverse_bind };
    RenderSkeleton {
        joints: vec![
            joint(
                None,
                pose([0.0, 1.0, -0.5], [0.0, 1.0, 0.0, 0.0]),
                rows([[-1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -1.0], [0.0, 0.0, -1.0, -0.5]]),
            ),
            joint(
                Some(0),
                pose([0.0, 0.25, 0.0], [0.0, 1.0, 0.0, 0.0]),
                rows([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -1.25], [0.0, 0.0, 1.0, 0.5]]),
            ),
            joint(
                Some(1),
                pose([0.0, 0.125, 0.5], [0.0, 0.0, 0.0, 1.0]),
                rows([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -1.375], [0.0, 0.0, 1.0, 0.0]]),
            ),
            joint(
                Some(2),
                pose([0.0, 0.25, 0.0], [0.0, 1.0, 0.0, 0.0]),
                rows([[-1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -1.625], [0.0, 0.0, -1.0, 0.0]]),
            ),
            joint(
                Some(2),
                pose([0.25, 0.0, 0.0], [0.5, 0.5, 0.5, 0.5]),
                rows([[0.0, 1.0, 0.0, -1.375], [0.0, 0.0, 1.0, 0.0], [1.0, 0.0, 0.0, -0.25]]),
            ),
            joint(
                Some(3),
                pose([0.0, 0.125, 0.0], [0.0, 0.0, 0.0, 1.0]),
                rows([[-1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -1.75], [0.0, 0.0, -1.0, 0.0]]),
            ),
        ],
    }
}

/// The knight's render skeleton is its six joints, golden by its published version; it has no
/// dependency, and it decodes to the value written by hand.
#[test]
fn the_knights_render_skeleton_is_its_six_joints() {
    let (json, bin) = knight_source();
    let cooked = cooked(&json, &bin);
    let (published, asset) = asset(&cooked, "knight.render-skeleton");
    let golden = knight_render_skeleton();
    assert_eq!(RenderSkeleton::decode(&asset.bytes).unwrap(), golden);
    assert_eq!(published.version, version_of::<RenderSkeleton>(&golden.encode(), &[]));
    assert_eq!(published.id, AssetId::from_name("knight.render-skeleton"));
}

/// A clip added to the knight cooks to its two frames, golden by its published version, and
/// depends on the render skeleton alone.
#[test]
fn a_knight_clip_is_its_frames() {
    let (mut json, mut bin) = knight_source();
    turn(&mut json, &mut bin);
    let cooked = cooked(&json, &bin);
    let names: Vec<&str> = cooked.iter().map(|(published, _)| published.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "knight.default.material",
            "knight.mesh",
            "knight.render-skeleton",
            "knight.skeleton",
            "knight.turn.render-clip"
        ]
    );
    let skeleton = AssetId::from_name("knight.render-skeleton");
    let rests: Vec<JointPose> = knight_render_skeleton().joints.iter().map(|j| j.rest).collect();
    let mut turned = rests.clone();
    // `chest`, joint 2, half a turn about z in the second frame.
    turned[2].rotation = [0.0, 0.0, 1.0, 0.0];
    let golden = RenderClip {
        skeleton: AssetRef::new(skeleton),
        frames: 2,
        joints: 6,
        looping: false,
        samples: [rests, turned].concat(),
    };
    let (published, asset) = asset(&cooked, "knight.turn.render-clip");
    assert_eq!(RenderClip::decode(&asset.bytes).unwrap(), golden);
    assert_eq!(asset.header.dependencies(), [skeleton]);
    assert_eq!(published.version, version_of::<RenderClip>(&golden.encode(), &[skeleton]));
}

/// Each kind's bytes are a function of its own reading: the render skeleton's are unchanged by
/// the mesh's primitives, the inverse bind matrices within the bind tolerance, the marks and
/// the animations; a clip's by the mesh's primitives and the other animations; and the mesh's,
/// the material's and the sim skeleton's by the animations.
#[test]
fn each_kinds_bytes_are_its_own_readings() {
    let (json, bin) = knight_source();
    let plain = cooked(&json, &bin);
    let (mut animated, mut animated_bin) = (json.clone(), bin.clone());
    turn(&mut animated, &mut animated_bin);
    let with_turn = cooked(&animated, &animated_bin);
    for name in
        ["knight.default.material", "knight.mesh", "knight.skeleton", "knight.render-skeleton"]
    {
        assert_eq!(asset(&plain, name), asset(&with_turn, name), "{name}: the animations");
    }

    // The second vertex moved: the mesh's bytes change, and neither the skeleton's nor the
    // clip's. Its position is the second `VEC3` of the positions' view.
    let (moved, mut moved_bin) = (animated.clone(), animated_bin.clone());
    let view = moved["accessors"][1]["bufferView"].as_u64().unwrap() as usize;
    let at = moved["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize + 12;
    moved_bin[at..at + 4].copy_from_slice(&(-0.5f32).to_le_bytes());
    let mut second = moved.clone();
    let mut second_bin = moved_bin.clone();
    let nod: &[f32] = &[0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0];
    animate(&mut second, &mut second_bin, "nod", &[0.0, 0.5], &[(4, "rotation", nod)]);
    // `inverseBindMatrices` within the bind tolerance: `hips`'s x translation by 1e-6.
    second_bin[48..52].copy_from_slice(&(1.0e-6f32).to_le_bytes());
    // No mark: the sim skeleton is not cooked.
    for node in second["nodes"].as_array_mut().unwrap() {
        node.as_object_mut().unwrap().remove("extras");
    }
    let changed = cooked(&second, &second_bin);
    assert_ne!(asset(&with_turn, "knight.mesh").1, asset(&changed, "knight.mesh").1);
    for name in ["knight.render-skeleton", "knight.turn.render-clip"] {
        assert_eq!(asset(&with_turn, name), asset(&changed, name), "{name}");
    }
    assert!(changed.iter().all(|(published, _)| published.name != "knight.skeleton"));
    let (_, nod) = asset(&changed, "knight.nod.render-clip");
    assert_eq!(RenderClip::decode(&nod.bytes).unwrap().frames, 2);
}

/// A source cooks to the same bytes twice, and with the keys of each of its JSON objects
/// written in reverse.
#[test]
fn a_render_source_cooks_to_the_same_bytes_with_its_keys_reversed() {
    let (mut json, mut bin) = knight_source();
    turn(&mut json, &mut bin);
    let first = cooked(&json, &bin);
    assert_eq!(first, cooked(&json, &bin));
    let mut files = files(&json, &bin);
    let mut text = String::new();
    reversed(&serde_json::from_slice(&files["knight.gltf"]).unwrap(), &mut text);
    assert_ne!(text.as_bytes(), serde_json::to_vec(&json).unwrap());
    files.insert("knight.gltf".to_owned(), text.into_bytes());
    assert_eq!(first, cook_in_memory(&files).unwrap());
}

/// `value`'s text with each object's keys in reverse order.
fn reversed(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            out.push('{');
            for (at, (key, value)) in map.iter().rev().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap());
                out.push(':');
                reversed(value, out);
            }
            out.push('}');
        }
        Value::Array(list) => {
            out.push('[');
            for (at, value) in list.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                reversed(value, out);
            }
            out.push(']');
        }
        other => out.push_str(&serde_json::to_string(other).unwrap()),
    }
}

type Mutation = Box<dyn Fn(&mut Value, &mut Vec<u8>)>;

/// Each refusal of the render skeleton's and the render clips' readings, on the knight with
/// its clip `turn`, each by its kind and the words of its message.
#[test]
fn each_refusal_of_a_render_source() {
    use ErrorKind::{InvalidData, Unsupported};
    let set = |pointer: &'static str, value: Value| -> Mutation {
        Box::new(move |json: &mut Value, _: &mut Vec<u8>| {
            let (parent, key) = pointer.rsplit_once('/').unwrap();
            let parent = json.pointer_mut(parent).unwrap();
            parent.as_object_mut().unwrap().insert(key.to_owned(), value.clone());
        })
    };
    let animation = |name: &'static str,
                     times: Vec<f32>,
                     channels: Vec<(usize, &'static str, Vec<f32>)>|
     -> Mutation {
        Box::new(move |json: &mut Value, bin: &mut Vec<u8>| {
            let channels: Vec<(usize, &str, &[f32])> =
                channels.iter().map(|(node, path, values)| (*node, *path, &values[..])).collect();
            animate(json, bin, name, &times, &channels);
        })
    };
    let identity = |keys: usize| [0.0, 0.0, 0.0, 1.0].repeat(keys);
    let cases: Vec<(&str, Mutation, ErrorKind, &str)> = vec![
        (
            "a joint listed twice",
            // `hips` twice, its inverse bind matrix the second's too, so the mesh kind's
            // check passes.
            Box::new(|json, bin| {
                json["skins"][0]["joints"][1] = json!(1);
                let first: Vec<u8> = bin[..64].to_vec();
                bin[64..128].copy_from_slice(&first);
            }),
            InvalidData,
            "node 1 `hips`: listed twice in skin 0's joints",
        ),
        (
            "a joint before its parent",
            // `hips` and `spine_twist` exchanged, with their matrices.
            Box::new(|json, bin| {
                json["skins"][0]["joints"][0] = json!(2);
                json["skins"][0]["joints"][1] = json!(1);
                let (hips, twist): (Vec<u8>, Vec<u8>) = (bin[..64].to_vec(), bin[64..128].to_vec());
                bin[..64].copy_from_slice(&twist);
                bin[64..128].copy_from_slice(&hips);
            }),
            Unsupported,
            "node 2 `spine_twist`: listed in skin 0's joints before its parent joint node 1 \
             `hips`: list each joint after its parent",
        ),
        (
            "a node between joints",
            // A node of no transform between `spine_twist` and `chest`.
            Box::new(|json, _| {
                let nodes = json["nodes"].as_array_mut().unwrap();
                nodes.push(json!({ "name": "pad", "children": [3] }));
                nodes[2]["children"] = json!([9]);
            }),
            Unsupported,
            "node 9 `pad`: not a joint of skin 0, between its joint node 3 `chest` and the \
             joint above it, node 2 `spine_twist`",
        ),
        ("no name", set("/animations/0/name", Value::Null), InvalidData, "animation 0: no `name`"),
        (
            "a name of a capital",
            set("/animations/0/name", json!("Turn")),
            InvalidData,
            "animation 0 `Turn`: the name `Turn`, not 1 to 64 bytes",
        ),
        (
            "a name of 65 bytes",
            set("/animations/0/name", json!("t".repeat(65))),
            InvalidData,
            "not 1 to 64 bytes",
        ),
        (
            "an empty name",
            set("/animations/0/name", json!("")),
            InvalidData,
            "the name ``, not 1 to 64 bytes",
        ),
        (
            "a name two animations share",
            animation("turn", vec![0.0, 1.0], vec![(3, "rotation", identity(2))]),
            InvalidData,
            "animation 1 `turn`: a name another animation of the source has",
        ),
        (
            "a mark of an unknown key",
            set("/animations/0/extras", json!({ "lactose": { "clip": { "loops": true } } })),
            InvalidData,
            "animation 0 `turn`: `extras.lactose`: unknown field `loops`",
        ),
        (
            "a mark written as an array",
            set("/animations/0/extras", json!({ "lactose": [] })),
            InvalidData,
            "animation 0 `turn`: `extras.lactose`",
        ),
        (
            "a mark of no boolean",
            set("/animations/0/extras", json!({ "lactose": { "clip": { "looping": 1 } } })),
            InvalidData,
            "`extras.lactose`",
        ),
        (
            "two input accessors",
            Box::new(|json, bin| {
                let input = floats(json, bin, "SCALAR", &[0.0, 0.5]);
                json["animations"][0]["samplers"][1]["input"] = json!(input);
            }),
            Unsupported,
            "channel 1: key times other than the first channel's: bake the animation at a fixed rate",
        ),
        (
            "key times not uniform",
            animation("odd", vec![0.0, 1.0, 1.5], vec![(3, "rotation", identity(3))]),
            Unsupported,
            "animation 1 `odd`: key times not strictly increasing at one interval: bake the \
             animation at a fixed rate",
        ),
        (
            "key times decreasing",
            animation("back", vec![1.0, 0.0], vec![(3, "rotation", identity(2))]),
            Unsupported,
            "bake the animation at a fixed rate",
        ),
        (
            "STEP",
            set("/animations/0/samplers/0/interpolation", json!("STEP")),
            Unsupported,
            "channel 0: STEP interpolation: bake LINEAR",
        ),
        (
            "CUBICSPLINE",
            set("/animations/0/samplers/0/interpolation", json!("CUBICSPLINE")),
            Unsupported,
            "channel 0: CUBICSPLINE interpolation: bake LINEAR",
        ),
        (
            "a normalised integer rotation",
            Box::new(|json, bin| {
                let mut gltf = Gltf { json: json.clone(), bin: std::mem::take(bin) };
                let output = gltf.integers("VEC4", 5123, &[0, 0, 0, 65535, 0, 0, 65535, 0]);
                gltf.json["accessors"][output]["normalized"] = json!(true);
                gltf.json["animations"][0]["samplers"][0]["output"] = json!(output);
                (*json, *bin) = (gltf.json, gltf.bin);
            }),
            InvalidData,
            "the reader takes FLOAT",
        ),
        (
            "a one-shot of one key",
            animation("still", vec![0.0], vec![(3, "rotation", identity(1))]),
            InvalidData,
            "animation 1 `still`: 1 keys, fewer than a one-shot's two",
        ),
        (
            "a looping clip of one key",
            Box::new(|json, bin| {
                let still: &[f32] = &[0.0, 0.0, 0.0, 1.0];
                animate(json, bin, "still", &[0.0], &[(3, "rotation", still)]);
                json["animations"][1]["extras"] =
                    json!({ "lactose": { "clip": { "looping": true } } });
            }),
            InvalidData,
            "1 keys, fewer than a looping clip's first and last",
        ),
        (
            "a looping clip not closed",
            set("/animations/0/extras", json!({ "lactose": { "clip": { "looping": true } } })),
            InvalidData,
            "a looping clip whose last key of node 3 `chest` is not its first",
        ),
        (
            "a channel on a node not a joint",
            animation("arm", vec![0.0, 1.0], vec![(0, "rotation", identity(2))]),
            Unsupported,
            "animation 1 `arm`: channel 0: node 0 `Armature`: not a joint of the mesh's skin",
        ),
        (
            "a channel with no node",
            Box::new(|json, _| {
                json["animations"][0]["channels"][0]["target"]
                    .as_object_mut()
                    .unwrap()
                    .remove("node");
            }),
            Unsupported,
            "channel 0: a target with no `node`",
        ),
        (
            "the path weights",
            set("/animations/0/channels/0/target/path", json!("weights")),
            Unsupported,
            "channel 0: the path `weights`",
        ),
        (
            "two channels of one node and path",
            set("/animations/0/channels/1/target", json!({ "node": 3, "path": "rotation" })),
            InvalidData,
            "channel 1: a second channel of node 3 `chest`'s rotation",
        ),
        (
            "no channel",
            set("/animations/0/channels", json!([])),
            InvalidData,
            "animation 0 `turn`: no channel, where a clip moves a joint at least",
        ),
        (
            "a sampler past the samplers",
            set("/animations/0/channels/0/sampler", json!(2)),
            InvalidData,
            "animation 0 `turn`: channel 0: sampler 2 is past the samplers",
        ),
        (
            "an interpolation glTF does not name",
            set("/animations/0/samplers/0/interpolation", json!("BEZIER")),
            InvalidData,
            "animation 0 `turn`: channel 0: the interpolation `BEZIER`",
        ),
        (
            "values not the keys times their components",
            // Three rotations for two key times.
            animation("short", vec![0.0, 1.0], vec![(3, "rotation", identity(3))]),
            InvalidData,
            "animation 1 `short`: channel 0: 12 values for 2 keys of 4 components",
        ),
        (
            "a path glTF does not name",
            set("/animations/0/channels/0/target/path", json!("skew")),
            InvalidData,
            "animation 0 `turn`: channel 0: the path `skew`",
        ),
        (
            "a node past the nodes",
            set("/animations/0/channels/0/target/node", json!(99)),
            InvalidData,
            "animation 0 `turn`: channel 0: node 99 is past the nodes",
        ),
        (
            "a rotation not unit",
            animation(
                "long",
                vec![0.0, 1.0],
                vec![(3, "rotation", [0.0, 0.0, 0.0, 1.01].repeat(2))],
            ),
            InvalidData,
            "animation 1 `long`: channel 0: node 3 `chest`'s rotation [0.0, 0.0, 0.0, 1.0099999904632568] at key 0 is not a unit quaternion",
        ),
        (
            "a scale not one",
            animation(
                "grow",
                vec![0.0, 1.0],
                vec![(3, "scale", [1.0, 1.0, 1.0, 2.0, 2.0, 2.0].to_vec())],
            ),
            Unsupported,
            "node 3 `chest`'s scale [2.0, 2.0, 2.0] at key 1, not one",
        ),
        (
            "a link longer than at rest",
            // `hand_r`'s link is 0.25 at rest: 0.2501 is past the tolerance.
            animation(
                "reach",
                vec![0.0, 1.0],
                vec![(5, "translation", [0.25, 0.0, 0.0, 0.2501, 0.0, 0.0].to_vec())],
            ),
            Unsupported,
            "animation 1 `reach`: node 5 `hand_r`'s link in frame 1 is",
        ),
        (
            "a top joint farther than at rest",
            // `hips` is 1.118 from the origin at rest, `Armature`'s 0.5 along z composed in.
            animation(
                "rise",
                vec![0.0, 1.0],
                vec![(1, "translation", [0.0, 1.0, 0.0, 0.0, 1.0, 0.5].to_vec())],
            ),
            Unsupported,
            "animation 1 `rise`: node 1 `hips`'s link in frame 1 is",
        ),
    ];
    for (case, mutation, kind, words) in cases {
        let (mut json, mut bin) = knight_source();
        turn(&mut json, &mut bin);
        mutation(&mut json, &mut bin);
        let error = refused(&json, &bin);
        assert_eq!(error.kind(), kind, "{case}: {error}");
        assert!(error.message().starts_with("knight.gltf: "), "{case}: {error}");
        assert!(error.message().contains(words), "{case}: `{words}` not in {error}");
    }
}

/// A link held at its rest length, or within the stretch tolerance of it, cooks: `hand_r`
/// turned and translated to (0, 0.25, 0), `hips`'s pivot moved about the origin at its rest
/// distance, and `hand_r` at its rest link times one plus half the tolerance.
#[test]
fn a_link_at_its_rest_length_cooks() {
    let (mut json, mut bin) = knight_source();
    let side: &[f32] = &[0.25, 0.0, 0.0, 0.0, 0.25, 0.0];
    animate(&mut json, &mut bin, "side", &[0.0, 1.0], &[(5, "translation", side)]);
    // (0, 1, 0) composed with `Armature`'s (0, 0, 0.5) is (0, 1, 0.5); (0.5, 1, 0) with it
    // is (0.5, 1, 0.5), longer, and (0, 0.5, 1) is (0, 0.5, 1.5), longer; (0, 0.5, 0.5) is
    // (0, 0.5, 1), of the length at rest.
    let sway: &[f32] = &[0.0, 1.0, 0.0, 0.0, 0.5, 0.5];
    animate(&mut json, &mut bin, "sway", &[0.0, 1.0], &[(1, "translation", sway)]);
    let within = 0.25 * (1.0 + 0.5e-6);
    let near: &[f32] = &[0.25, 0.0, 0.0, within as f32, 0.0, 0.0];
    animate(&mut json, &mut bin, "near", &[0.0, 1.0], &[(5, "translation", near)]);
    let cooked = cooked(&json, &bin);
    let (_, side) = asset(&cooked, "knight.side.render-clip");
    let side = RenderClip::decode(&side.bytes).unwrap();
    assert_eq!(side.samples[6 + 4].translation, [0.0, 0.25, 0.0]);
    let (_, sway) = asset(&cooked, "knight.sway.render-clip");
    let sway = RenderClip::decode(&sway.bytes).unwrap();
    // The top joint's sample is composed and turned, as its rest is.
    assert_eq!(sway.samples[6].translation, [0.0, 0.5, -1.0]);
    assert_eq!(sway.samples[6].rotation, [0.0, 1.0, 0.0, 0.0]);
    asset(&cooked, "knight.near.render-clip");
}

/// A looping clip whose last rotation is its first negated, the same turn, is closed and
/// cooks: `chest` turned a whole turn about z over three keys, its last key `(0, 0, 0, -1)`
/// dropped, so two frames.
#[test]
fn a_looping_clip_closed_on_the_negated_rotation_cooks() {
    let (mut json, mut bin) = knight_source();
    let whole: &[f32] = &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -1.0];
    animate(&mut json, &mut bin, "spin", &[0.0, 0.5, 1.0], &[(3, "rotation", whole)]);
    json["animations"][0]["extras"] = json!({ "lactose": { "clip": { "looping": true } } });
    let cooked = cooked(&json, &bin);
    let (_, spin) = asset(&cooked, "knight.spin.render-clip");
    let spin = RenderClip::decode(&spin.bytes).unwrap();
    assert!(spin.looping);
    assert_eq!((spin.frames, spin.joints), (2, 6));
    assert_eq!(spin.samples[2].rotation, [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(spin.samples[6 + 2].rotation, [0.0, 0.0, 1.0, 0.0]);
}

/// An animation in a source whose mesh no skin moves is refused: a node's own animation is
/// not cooked. A source with no mesh node reads no animation.
#[test]
fn an_animation_of_an_unskinned_mesh_is_refused() {
    let mut files: BTreeMap<String, Vec<u8>> = crate::mesh::quad().into_iter().collect();
    let mut json: Value = serde_json::from_slice(&files["quad.gltf"]).unwrap();
    json["animations"] = json!([{ "name": "spin", "channels": [], "samplers": [] }]);
    files.insert("quad.gltf".to_owned(), serde_json::to_vec(&json).unwrap());
    let error = cook_in_memory(&files).map(|_| ()).expect_err("refused");
    assert_eq!(error.kind(), ErrorKind::Unsupported, "{error}");
    assert!(
        error.message().starts_with("quad.gltf: an animation in a source whose mesh no skin moves"),
        "{error}"
    );

    // The knight with no mesh node: its skeleton alone, the animation unread.
    let (mut json, mut bin) = knight_source();
    turn(&mut json, &mut bin);
    for node in json["nodes"].as_array_mut().unwrap() {
        node.as_object_mut().unwrap().remove("mesh");
    }
    let mut files = files_of(&json);
    files.remove("knight.bin");
    let cooked = cook_in_memory(&files).unwrap();
    let names: Vec<&str> = cooked.iter().map(|(published, _)| published.name.as_str()).collect();
    assert_eq!(names, ["knight.skeleton"]);
}

fn files_of(json: &Value) -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([("knight.gltf".to_owned(), serde_json::to_vec(json).unwrap())])
}
