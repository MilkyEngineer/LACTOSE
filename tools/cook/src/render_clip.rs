//! The render clip kind (`README.md`, "The render clip kind"): each animation of a skinned
//! source, its keys taken as frames and never resampled, as `lactose-presentation`'s
//! `RenderClip` for the source's render skeleton.

use std::collections::BTreeSet;

use lactose_asset_api::AssetRef;
use lactose_core::{Error, ErrorKind, Result};
use lactose_physics_api::UNIT_TOLERANCE;
use lactose_presentation::{RenderClip, RenderSkeleton};
use serde::Deserialize;

use crate::geometry::Geometry;
use crate::gltf::{Document, invalid};
use crate::json::{self, Extras, MARK};
use crate::render_skeleton::{Joints, narrowed};

/// The ending of a cooked render clip's name, after the source's stem and the animation's
/// name.
pub(crate) const RENDER_CLIP: &str = ".render-clip";

/// The longest name an animation may have, in bytes.
const NAME_MAX: usize = 64;

/// How far a key time may lie from its place on the uniform grid of its animation's first
/// and last keys, in intervals.
const RATE_TOLERANCE: f64 = 1.0e-3;

/// How far a looping animation's last key may lie from its first, on each component, a
/// rotation up to its sign.
const CLOSURE_TOLERANCE: f64 = 1.0e-4;

/// How much longer than at rest a joint's link may be in a sample, as a part of the rest
/// link: what an exporter's `f32` rounding of a translation equal to the rest leaves, a
/// sixteenth of it at most, and no visible stretch. A vertex skinned to links so stretched
/// lies at most this part of the mesh's radius past it (`README.md`, "The render clip
/// kind").
pub(crate) const STRETCH_TOLERANCE: f64 = 1.0e-6;

/// The parts of a document the render clips' reading reads beyond the skeleton's: the
/// animations. Every other property is ignored.
#[derive(Deserialize)]
struct Animations {
    #[serde(default, deserialize_with = "json::objects")]
    animations: Vec<AnimationSource>,
}

#[derive(Deserialize)]
struct AnimationSource {
    #[serde(default)]
    name: Option<String>,
    #[serde(deserialize_with = "json::objects")]
    channels: Vec<ChannelSource>,
    #[serde(deserialize_with = "json::objects")]
    samplers: Vec<SamplerSource>,
    #[serde(default)]
    extras: Extras,
}

#[derive(Deserialize)]
struct ChannelSource {
    sampler: usize,
    #[serde(deserialize_with = "json::object")]
    target: TargetSource,
}

#[derive(Deserialize)]
struct TargetSource {
    node: Option<usize>,
    path: String,
}

#[derive(Deserialize)]
struct SamplerSource {
    input: usize,
    output: usize,
    interpolation: Option<String>,
}

/// An animation's mark: `extras.lactose`, `{"clip": {"looping": true}}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClipMark {
    #[serde(deserialize_with = "json::object")]
    clip: LoopMark,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoopMark {
    looping: bool,
}

/// What a channel moves.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Path {
    Translation,
    Rotation,
    Scale,
}

impl Path {
    fn components(self) -> usize {
        match self {
            Self::Rotation => 4,
            Self::Translation | Self::Scale => 3,
        }
    }
}

/// Refuses an animation in a source whose mesh no skin moves: a node's own animation is not
/// cooked, and is refused rather than ignored.
pub(crate) fn refuse_unskinned(source: &[u8]) -> Result<()> {
    if parse(source)?.animations.is_empty() {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::Unsupported,
        "an animation in a source whose mesh no skin moves: a node's own animation is not \
         cooked; skin the mesh, or bake the animation into a skinned one",
    ))
}

/// Each animation of `source` as a render clip of `skeleton`, whose joints are `joints`,
/// with its name, in the source's order. Refused, naming the animation, for what `README.md`,
/// "The render clip kind", lists.
pub(crate) fn read(
    source: &[u8],
    document: &Document,
    geometry: &Geometry,
    buffers: &[Vec<u8>],
    joints: &Joints,
    skeleton: AssetRef<RenderSkeleton>,
) -> Result<Vec<(String, RenderClip)>> {
    let animations = parse(source)?.animations;
    let mut names = BTreeSet::new();
    let mut clips = Vec::with_capacity(animations.len());
    for (index, animation) in animations.iter().enumerate() {
        let label = match &animation.name {
            Some(name) => format!("animation {index} `{name}`"),
            None => format!("animation {index}"),
        };
        let at = |error: Error| Error::new(error.kind(), format!("{label}: {}", error.message()));
        let name = name(animation).map_err(at)?;
        if !names.insert(name) {
            return Err(at(invalid("a name another animation of the source has")));
        }
        let read = Reading { document, geometry, buffers, joints };
        let clip = read.clip(animation, skeleton).map_err(at)?;
        clips.push((name.to_owned(), clip));
    }
    Ok(clips)
}

fn parse(source: &[u8]) -> Result<Animations> {
    let mut deserializer = serde_json::Deserializer::from_slice(source);
    json::object(&mut deserializer)
        .and_then(|animations| deserializer.end().map(|()| animations))
        .map_err(|error| invalid(format!("not the JSON of a glTF document: {error}")))
}

/// An animation's name: 1 to 64 bytes of lowercase ASCII letters, digits, `-` and `_`.
fn name(animation: &AnimationSource) -> Result<&str> {
    let Some(name) = animation.name.as_deref() else {
        return Err(invalid("no `name`, where a render clip is named by it"));
    };
    let allowed =
        |byte: &u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_".contains(byte);
    if name.is_empty() || name.len() > NAME_MAX || !name.as_bytes().iter().all(allowed) {
        return Err(invalid(format!(
            "the name `{name}`, not 1 to {NAME_MAX} bytes of lowercase ASCII letters, digits, `-` \
             and `_`"
        )));
    }
    Ok(name)
}

/// Whether the animation is marked looping.
fn looping(animation: &AnimationSource) -> Result<bool> {
    if let Some(path) = &animation.extras.repeated {
        return Err(invalid(format!("`extras.{path}` is written twice")));
    }
    let Some(value) = &animation.extras.mark else { return Ok(false) };
    let mark: ClipMark =
        json::object(value).map_err(|error| invalid(format!("`extras.{MARK}`: {error}")))?;
    Ok(mark.clip.looping)
}

/// One animation's reading.
struct Reading<'a> {
    document: &'a Document,
    geometry: &'a Geometry,
    buffers: &'a [Vec<u8>],
    joints: &'a Joints,
}

/// A channel's keys: the joint it moves, what it moves, and its values, `components` a key.
struct Track {
    joint: usize,
    path: Path,
    values: Vec<f64>,
}

impl Reading<'_> {
    fn clip(
        &self,
        animation: &AnimationSource,
        skeleton: AssetRef<RenderSkeleton>,
    ) -> Result<RenderClip> {
        let looping = looping(animation)?;
        if animation.channels.is_empty() {
            return Err(invalid("no channel, where a clip moves a joint at least"));
        }
        let mut times: Option<Vec<f32>> = None;
        let mut seen = BTreeSet::new();
        let mut tracks = Vec::with_capacity(animation.channels.len());
        for (number, channel) in animation.channels.iter().enumerate() {
            let at = |error: Error| {
                Error::new(error.kind(), format!("channel {number}: {}", error.message()))
            };
            let (joint, path) = self.target(&channel.target).map_err(at)?;
            if !seen.insert((joint, path)) {
                let node = self.document.label(self.joints.nodes[joint]);
                return Err(at(invalid(format!(
                    "a second channel of {node}'s {}",
                    channel.target.path
                ))));
            }
            let Some(sampler) = animation.samplers.get(channel.sampler) else {
                return Err(at(invalid(format!(
                    "sampler {} is past the samplers",
                    channel.sampler
                ))));
            };
            match sampler.interpolation.as_deref() {
                None | Some("LINEAR") => {}
                Some(kind @ ("STEP" | "CUBICSPLINE")) => {
                    return Err(at(Error::new(
                        ErrorKind::Unsupported,
                        format!("{kind} interpolation: bake LINEAR"),
                    )));
                }
                Some(other) => return Err(at(invalid(format!("the interpolation `{other}`")))),
            }
            let input = self.geometry.floats(self.buffers, sampler.input, 1, false).map_err(at)?;
            match &times {
                None => times = Some(input),
                Some(first) if *first == input => {}
                Some(_) => {
                    return Err(at(Error::new(
                        ErrorKind::Unsupported,
                        "key times other than the first channel's: bake the animation at a fixed \
                         rate",
                    )));
                }
            }
            let components = path.components();
            let output = self.geometry.floats(self.buffers, sampler.output, components, false);
            let values: Vec<f64> = output.map_err(at)?.into_iter().map(f64::from).collect();
            let keys = times.as_ref().map_or(0, Vec::len);
            if values.len() != keys * components {
                return Err(at(invalid(format!(
                    "{} values for {keys} keys of {components} components",
                    values.len()
                ))));
            }
            self.held(joint, path, &values).map_err(at)?;
            tracks.push(Track { joint, path, values });
        }
        let times = times.expect("a channel at least");
        let keys = self.keys(&times, looping)?;
        if looping {
            for track in &tracks {
                self.closed(track, keys)?;
            }
        }
        let frames = if looping { keys - 1 } else { keys };
        let count = self.joints.nodes.len();
        let mut samples = Vec::with_capacity(frames * count);
        for frame in 0..frames {
            for joint in 0..count {
                let rest = self.joints.local[joint];
                let mut pose = rest;
                let mut moved = false;
                for track in tracks.iter().filter(|track| track.joint == joint) {
                    let components = track.path.components();
                    let key = &track.values[frame * components..(frame + 1) * components];
                    match track.path {
                        Path::Translation => {
                            pose.translation = [key[0], key[1], key[2]];
                            moved = true;
                        }
                        Path::Rotation => pose.rotation = unit([key[0], key[1], key[2], key[3]]),
                        Path::Scale => {}
                    }
                }
                if moved {
                    let link = self.joints.link(joint, pose);
                    let rest = self.joints.link(joint, rest);
                    if link > rest * (1.0 + STRETCH_TOLERANCE) {
                        let node = self.document.label(self.joints.nodes[joint]);
                        return Err(Error::new(
                            ErrorKind::Unsupported,
                            format!(
                                "{node}'s link in frame {frame} is {link} long, longer than its \
                                 {rest} at rest: a render clip turns its joints and never \
                                 stretches a link (`Mesh::radius` holds no longer one)"
                            ),
                        ));
                    }
                }
                samples.push(narrowed(self.joints.placed(joint, pose)));
            }
        }
        let clip = RenderClip {
            skeleton,
            // At most the keys of an accessor, which a buffer holds as four bytes each.
            frames: u32::try_from(frames).map_err(|_| invalid("more frames than a clip holds"))?,
            // Below `Mesh::BONES_MAX`, as the mesh kind's reading holds the skin.
            joints: count as u32,
            looping,
            samples,
        };
        Ok(clip)
    }

    /// The joint and the path a channel's target names: refused for a target with no node,
    /// a node that is not a joint of the skin, and the path `weights`.
    fn target(&self, target: &TargetSource) -> Result<(usize, Path)> {
        let Some(node) = target.node else {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "a target with no `node`, which an extension would name: the reader reads none",
            ));
        };
        let path = match target.path.as_str() {
            "translation" => Path::Translation,
            "rotation" => Path::Rotation,
            "scale" => Path::Scale,
            "weights" => {
                return Err(Error::new(
                    ErrorKind::Unsupported,
                    "the path `weights`: a render clip moves joints, and no morph target",
                ));
            }
            other => return Err(invalid(format!("the path `{other}`"))),
        };
        if node >= self.document.nodes.len() {
            return Err(invalid(format!("node {node} is past the nodes")));
        }
        let Some(&joint) = self.joints.index.get(&node) else {
            return Err(Error::new(
                ErrorKind::Unsupported,
                format!(
                    "{}: not a joint of the mesh's skin, whose own animation is not cooked",
                    self.document.label(node)
                ),
            ));
        };
        Ok((joint, path))
    }

    /// Refuses a channel's keys the kinds cannot hold: a rotation that is not a unit
    /// quaternion within `UNIT_TOLERANCE`, and a scale factor other than one.
    fn held(&self, joint: usize, path: Path, values: &[f64]) -> Result<()> {
        let node = self.document.label(self.joints.nodes[joint]);
        let tolerance = UNIT_TOLERANCE.to_f64();
        for (key, value) in values.chunks(path.components()).enumerate() {
            match path {
                Path::Translation => {}
                Path::Rotation => {
                    let squared: f64 = value.iter().map(|c| c * c).sum();
                    if (squared - 1.0).abs() >= tolerance {
                        return Err(invalid(format!(
                            "{node}'s rotation {value:?} at key {key} is not a unit quaternion"
                        )));
                    }
                }
                Path::Scale => {
                    if !value.iter().all(|&s| s > 0.0 && (s * s - 1.0).abs() < tolerance) {
                        return Err(Error::new(
                            ErrorKind::Unsupported,
                            format!(
                                "{node}'s scale {value:?} at key {key}, not one: a render clip \
                                 turns its joints and scales none; apply the scale before export"
                            ),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// The keys of `times`: two at least, strictly increasing and uniformly spaced, each
    /// within a thousandth of an interval of its place.
    fn keys(&self, times: &[f32], looping: bool) -> Result<usize> {
        let keys = times.len();
        if keys < 2 {
            let what = if looping { "a looping clip's first and last" } else { "a one-shot's two" };
            return Err(invalid(format!("{keys} keys, fewer than {what}")));
        }
        let first = f64::from(times[0]);
        let interval = (f64::from(times[keys - 1]) - first) / (keys - 1) as f64;
        let uniform = times.iter().enumerate().all(|(key, &time)| {
            let place = first + key as f64 * interval;
            (f64::from(time) - place).abs() <= RATE_TOLERANCE * interval
        });
        let increasing = times.windows(2).all(|pair| pair[1] > pair[0]);
        if !(increasing && uniform && interval > 0.0) {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "key times not strictly increasing at one interval: bake the animation at a \
                 fixed rate",
            ));
        }
        Ok(keys)
    }

    /// Refuses a looping clip whose track's last key is not its first, within
    /// [`CLOSURE_TOLERANCE`] on each component, a rotation up to its sign.
    fn closed(&self, track: &Track, keys: usize) -> Result<()> {
        let components = track.path.components();
        let first = &track.values[..components];
        let last = &track.values[(keys - 1) * components..keys * components];
        let near = |sign: f64| {
            first.iter().zip(last).all(|(a, b)| (a - sign * b).abs() <= CLOSURE_TOLERANCE)
        };
        let closed = near(1.0) || (track.path == Path::Rotation && near(-1.0));
        if closed {
            return Ok(());
        }
        let node = self.document.label(self.joints.nodes[track.joint]);
        Err(invalid(format!(
            "a looping clip whose last key of {node} is not its first: write the first key again \
             last"
        )))
    }
}

/// `q` made unit in 64-bit floats.
fn unit(q: [f64; 4]) -> [f64; 4] {
    let length = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    q.map(|c| c / length)
}
