# lactose-presentation

The presentation schedule (architecture sections 5.3 and 13): what runs once a render frame on
a world's presentation snapshot. It interpolates between the snapshot pair, places the camera
rig's pivot and holds its boom to the static collision of the regions shown, samples every
remote entity of a client's replicated world from the interpolation buffer in one batch call and
writes the placements through the renderer's ring, and hands the frame's presentation events to a
sink, each once. It poses each character of the snapshot from its render clips as a palette of
bone transforms and hands the palettes to the caller, and it owns the two kinds the pose reads:
the render skeleton and the render clip.

| | |
|---|---|
| Tier | backend |
| Determinism boundary | outside; not in `[boundary_internal]`, and no carrier of the boundary's lint file (`[lint_file_carriers]`): it declares nothing a world registers |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: implemented for milestone 2**, as decision 5.5 of `docs/plans/milestone-2.md` scopes
it, **and for milestone 3 the pose**, row `pose` of `docs/plans/milestone-3.md` (D186), **and
the boom's collision**, row `boom` (D174's addendum of 22 December 2026), **and for milestone 4
a remote character's phase**, row `remote-pose` (D204). Every sentence under "Behaviour the
signatures cannot express" is one a dependent crate may rely on; "Proof for milestone 2",
"Proof for milestone 3" and "Proof for milestone 4" name the test that holds each. Architecture
sections 5.3, 12.4 and 13 are the design; where this file and the architecture disagree, the
architecture wins and this file is wrong. `crates/present-api/README.md` (the snapshot, the
triple buffer, the no-interpolate flag, events and publication), `crates/net-host/README.md`
(the interpolation buffer and its sampler), `crates/renderer/README.md` (the remote batch, the
latch, the palette and its layout) and `crates/anim/README.md` (a character's state, its phase
and its blend) are the contracts this crate builds on and never restates.

Amending a signature is allowed in the change that needs it. Say so in the change
description and list what changed, because `lactose-app` (the client's frame) is written
against this surface. Row `boom` amended it: `BoomCollision` and `BoomView` are new,
`PresentView` gained `boom`, and `CameraPose` gained `at` and `rest`, and its `boom` is no longer
the rest length alone. Row `remote-pose` amended it: `RemotePhase`, `RemotePhases` and
`Presentation::phases` are new, and `Poses::pose` gained its last argument.

## Surface

| Item | Purpose |
|---|---|
| `Presentation`, `Presentation::{new, frame, remote, phases}` | The schedule of one shown world: what the remote sample keeps between frames. It runs once a frame on the pair the frame acquired, and lends the remote rows it sampled and the phase of each sample |
| `PresentView`, `RemoteView` | What a frame is shown at: the frame's fraction, the row the camera follows, what its boom is held to, and the interpolation buffer and server time the remote rows are sampled at |
| `ScheduleOutput` | What `frame` returns by value: the camera, and the count of remote rows left out |
| `EventSink` | Where the frame's events go, each once: `emitted`, `cancelled` |
| `interpolate` | The transform a frame shows a presented row at |
| `CameraPose` | The pivot and the boom a frame's camera is latched with, and what the boom is asked again from: the pivot in simulation space, `at`, and the rig's rest length, `rest` |
| `BoomCollision`, `BoomCollision::{new, admit, release, boom}` | The static collision a boom is held to: the `CollisionMesh` of each region the render side holds, kept from the region's pinned set, and the boom of a pose at an orbit against them ("The boom") |
| `BoomView` | What the schedule holds the boom to: a `BoomCollision`, the orbit and the sphere's radius |
| `Orbit`, `Orbit::{of, forward, yaw_rotation}` | The rig's yaw and pitch from the newest raw sample, and its directions |
| `upload` | The remote rows written from the frame's job, in forked writes |
| `Poses`, `Poses::{new, pose, hand_over}` | The frame's palettes, kept between frames: `pose` poses every character of the pair's newer snapshot in forked batches; `hand_over` gives each palette to the caller's closure |
| `RemotePhase`, `RemotePhases` | What a sample says of one remote row beside its placement, the status and the phase; and what a client's replicated world is posed by: the frame's samples, with the two byte offsets in `AnimState` the wire's form reads a phase at |
| `PoseCounts`, `HandOver` | What `pose` did with the characters (posed, and left out for each reason), and what `hand_over` gave (handed, and not handed for want of room) |
| `RenderRigs`, `RenderRigs::{new, insert, remove}`, `RenderRig` | The table a character's render assets come from, by its state machine and its mesh: the mesh's render skeleton and the render clip of each state |
| `RenderSkeleton`, `RenderJoint`, `JointPose`, `RenderSkeletonLoader` | The render skeleton kind: the joints of a skin, each with its parent, its rest and its inverse bind transform |
| `RenderClip`, `RenderClipLoader` | The render clip kind: one animation of a skin, its keys as frames |

Hidden plumbing: none. The private fields of `Presentation`, `Poses` and `RenderRigs` are the
implementation's to reshape.

## What each consumer needs, and where this surface gives it

| Consumer | Needs | Given by |
|---|---|---|
| `lactose-app` (the client's frame, `frame-impl`), as `frame-design` proposes its facade (D162, not merged yet): the render side's `present` and `draw` | In `present`, on the pair the frame acquired: the frame's events delivered, the camera's pivot and boom for the latch, the remote rows sampled and kept for `draw`; in `draw`, the remote rows uploaded with no copy | `Presentation::new()`; `Presentation::frame(&pair, &view, sink)` with the pair `SnapshotReader::acquire` gave and a `PresentView` at the frame's fraction; `ScheduleOutput::{camera, missing}`; `CameraPose::pivot` into `CameraLatch`, with the boom `BoomCollision::boom` answers for the latch's own sample; `upload(ctx, presentation.remote(), \|rows\| writer.write(rows))` with the writer of `Renderer::remote` |
| Audio, effects and the debug overlay (milestone 5) | Requests to start, cancellations to stop, each once | `EventSink::{emitted, cancelled}` |
| The render side's scene and its latch (`lactose-app-client`, row `boom`) | The meshes of the regions the renderer holds, and the boom for the schedule's orbit and again for the latch's | `BoomCollision::admit(region, assets)` and `release(region)` where the renderer has answered `Ok`; `PresentView::boom`; `BoomCollision::boom(&pose, Orbit::of(&sample), radius)` for the sample the latch is handed |
| `game-present`, lights and decals of a world that simulates | A presented row's placement at the frame's time | `interpolate` on the acquired pair |
| `characters-picture` (milestone 3), the client's frame | The characters' palettes, made in `present` on the pair the frame acquired and handed to `Renderer::palette` between `open` and `prepare`, after the remote batch's writer is dropped; the rigs filled once, when the assets are published | `RenderRigs::insert(machine, mesh, RenderRig { skeleton, clips })`, the clips by the `StateIndex` of the state names the machine is built from; `Poses::pose(ctx, &pair, fraction, &rigs, None)`; `Poses::hand_over(\|kind, key, bones\| renderer.palette(kind, key, bones))`; `HandOver::exhausted`, the palettes the region had no room for |
| `client-bin` (milestone 4), the replicated world's characters | Each remote character in the state and at the phase the buffer samples | On one pair, `Presentation::frame` with its `RemoteView`, then `Poses::pose(ctx, &pair, fraction, &rigs, Some(RemotePhases { samples: presentation.phases(), of, phase }))`, `of` and `phase` those of the session's `lactose_net::wire::PhaseForm`, whose component is `AnimState`. The prediction world's pose is given `None` |
| `skin` (milestone 3) | A palette's rule, to read the pre-pass back against | "The pose" below; `BoneTransform` is the renderer's |
| `tools/cook` | The two kinds' bytes and their loaders | `RenderSkeleton`, `RenderClip`, `encode`, `validate`, and the two loaders |

## Behaviour the signatures cannot express

**The schedule**

- One `Presentation` per shown world. It holds no reader: the frame keeps the world's
  `SnapshotReader`, acquires the pair in its own task and hands it to `frame` inside the
  frame's job (the milestone 2 plan, `frame-design`). A client that shows its prediction
  world and its replicated world holds two. The crate declares nothing a world registers: no
  system, component, resource, applier or hand-written `impl Reflect` (decision 5.18). It
  reads the pair, the interpolation buffer and what the caller passes, and writes nothing a
  world holds.
- `frame` delivers the pair's events, places the camera, finds its boom and samples the remote
  rows, in that order, and returns the camera and the count of remote rows left out. The remote
  rows stay in the `Presentation` until the next call, and `remote` lends them: the frame samples
  them in `present` and uploads them in `draw` with no copy.

**Events**

- `frame` hands every emission of the acquired batch to `EventSink::emitted`, then every
  cancellation to `EventSink::cancelled`, in the batch's order, from the calling thread.
- The events delivered are those the pair carries: the batch of every event published since
  the previous acquire, folded (present-api, "Events and publication"). So each event
  published is delivered once, whatever the cadence of publications and frames, where the
  caller hands every pair it acquires to one call of `frame`, once, as `frame-design`'s frame
  does. A pair handed over twice delivers its events twice; a pair acquired and not handed
  over drops them. A rollback's re-emission of a delivered event is not delivered again; a
  delivered event whose re-simulated tick no longer emits it is cancelled once. Both rest on
  the world's event keys and the channel's fold; this crate keeps no copy of an event.

**Interpolation**

- `interpolate(frame, key, fraction)` is `None` where `PresentFrame::transform` is: no such
  row, or a `Client` world's snapshot, which holds no transform.
- `fraction` is the renderer's `FrameView::fraction`: from zero, the older snapshot's
  transform, to one, the newer's, whatever the ticks between the two snapshots. It is clamped
  to `[0, 1]`, and NaN counts as one. It is the weight, over the whole pair: the renderer draws an instance at `previous + (current - previous) *
  fraction`, its previous and current placements those of the same two snapshots where every
  pass is published and every publication acquired (present-api, "What the sink keeps"). So
  a presented row and the instance the renderer draws for it are shown at the same instant,
  apart from the two exceptions that section names: the camera's pivot is where the mesh it
  follows is drawn, over a pair one tick apart or several.
- A pair `PresentFrame::transform` flags `no_interpolate` (a cut, a row the older snapshot does
  not hold, a pair of one tick, a `Teleported` after the older snapshot's tick) shows the newer
  transform at every fraction. A body despawned and spawned again under its key between the
  two snapshots, with no `Teleported`, is in both and is interpolated from where it was.
- Otherwise the translation is `lerp` and the rotation `slerp` of `lactose_math`, at the
  fraction; a fraction of zero or one gives the older or the newer transform exactly.

**The camera rig** (architecture section 13)

- With a focus whose row the newer snapshot holds with a `Transform` and a `CameraRig`,
  `ScheduleOutput::camera` is a `CameraPose`: `at` is `CameraRig::pivot_of` the row's
  interpolated transform, by the newer snapshot's rig, and `pivot` its
  `RenderPosition::from_sim`; `rest` is the rig's rest length as an `f32`, zero where it is
  negative or NaN; `boom` is what "The boom" finds from them. Without one it is `None`, and the
  frame keeps whatever camera it had.
- The orbit is the latch's: `Renderer::latch` reads the newest raw sample's yaw and pitch
  itself and computes the camera with `CameraData::orbit`, the one statement of the latched
  camera. `Orbit` is the rig's own view of the same angles, in the world frame of section 5.3
  (right-handed, `+Y` up, yaw zero facing `-Z`, positive yaw turning left, positive pitch
  looking up): `forward` is `-Z` turned by the pitch about `+X`, then by the yaw about `+Y`;
  `yaw_rotation` the turn about `+Y` alone; both in `lactose_math`'s scalars from the 32-bit
  angles.
- The rig's input carries its angles into the simulation through `Quantiser::next`, so for a
  raw sample at a quantised sample's angles, `forward` is that sample's `PlayerInput::aim` and
  `yaw_rotation` its `Yaw::rotation` (as a rotation: a quaternion and its negation are one),
  each within the sum of the two angles' 32-bit rounding, below 2.5e-7. That holds the rig's
  statement, not the drawn camera's: the camera drawn is `CameraData::orbit`'s, which
  `lactose-renderer` holds to `aim` and `Yaw::rotation` itself (verification row 95), since it
  cannot depend on this crate.

**The boom** (architecture sections 5.3 and 13; D174's addendum of 22 December 2026)

- With a `PresentView::boom`, `CameraPose::boom` is `BoomCollision::boom` of the pose at the
  view's orbit and radius: how far a sphere travels from the pivot back along the orbit before
  it meets a mesh of the table. Without one it is the rest length.
- The table keeps one `AssetHandle<CollisionMesh>` a region, the handle of the region's pinned
  set whose ID is `collision_asset(region)`'s, and changes at `admit` and `release` alone. A set
  that names no collision keeps no entry; a handle that is index-only or of another kind is an
  error and keeps none; each `admit` replaces what the region had. No function of the table takes
  a world, a resource or a `Physics`, so a boom is asked while any world steps.
- Every mesh is asked and the least answer is the boom, which carries it over a region's border. A
  mesh gives no bounds, so nothing is pruned.
- One mesh's answer, with `back` for the orbit's `forward` negated:
  1. `cast_sphere` of the radius from the pivot along `back`, at most the rest length. No hit is
     the rest length, and a distance above zero is that distance.
  2. A distance of zero is a sphere that starts touching, whichever way it moves, so a ray is
     asked in its place, from the pivot along `back` for the rest length. No hit is the rest
     length. A hit is its distance less the radius measured across the triangle it meets,
     `distance - radius / |normal . back|`, and zero where that is not above zero: a ray along the
     triangle it meets has no quotient, and no boom.
  3. That is capped by what a sphere of half the radius travels, where that sphere starts free and
     meets something.

  The eye is then never past a surface the line meets, and keeps half the radius from every
  surface wherever the pivot does. A pivot 0.2 m from a wall has no boom into the wall, and a
  whole one along it or away from it.
- The boom is from zero to the rest length, never NaN, and with nothing met it is the rest length
  bit for bit. A rest length of zero asks no mesh. An orbit or a rest length that is not finite,
  and a radius that is not finite or not above zero, meet nothing, as the casts answer nothing for
  them: the boom is the rest length, infinite where that is.
- The boom has no state: it lengthens as it shortens, at once, with no easing. A caller that
  latches a newer sample than the schedule's asks again for that sample's orbit, and the answer
  replaces the schedule's, longer or shorter (section 5.3's recheck, the client's).
- As a pivot crosses the radius the rule equals the sphere's own limit where the sphere would
  first touch the face the ray meets, or where both meet nothing. Elsewhere the boom steps, by up
  to the rest length: where the line runs into the touched surface and ends, or passes its edge,
  before the ray meets it, which beside a wall's end or a post is about a hundred degrees of the
  level directions; and where an edge or a face farther along comes within the radius and the ray
  does not reach it. It steps again at half the radius, where the cap ends. A pivot nearer a
  surface than half the radius has the ray's answer alone. The ray's answer takes the triangle it
  meets for its whole plane, so it can shorten more than a sphere would.
- A pivot exactly on a triangle is outside the rule: its boom is within zero and the rest length,
  and no more is promised. The pinned backend was seen to give zero at a slant or straight into
  the wall's face, and the rest length along it or away from it.

**Remote rows** (architecture section 5.3)

- With a `RemoteView`, `frame` takes every row of the newer snapshot that has a `RemoteSlot`
  and a `MeshInstance`, and samples their slots in one `InterpolationReader::sample_batch`
  call at `RemoteView::at`, each slot once. A call on the same pair samples the same rows
  again at the new time.
- A remote row's placement exists only as its row in `remote`, so only a remote row with a
  mesh has one. A remote row without a `MeshInstance` is not sampled and gets no placement:
  a remote entity's light, decal, marker or `CameraRig` (a spectator's camera) is not placed
  by this crate, and `interpolate` is `None` on a `Client` world's pair, which holds no
  transform. Sampling those is a later milestone's; milestone 2 shows no remote world with
  lights.
- A sampled row's placement is `RenderTransform::from_sim` of the sample's position and
  rotation, `Interpolated` or `Held`. A row whose slot samples `Missing` (no state, or
  released and perhaps reused) keeps the placement it had in the previous frame's rows, as
  net-host asks; one with none is left out of the rows and counted in
  `ScheduleOutput::missing`.
- `remote` is ascending by key, each key once, so that each remote instance is written
  once a frame: the renderer counts a second write of one as a duplicate. Every row carries
  `no_interpolate` set: the renderer sets both placements of a remote row to the row's
  whatever the flag says, and nothing is drawn between two samples.
- Every remote instance with a placement is in the rows every frame, so the frame's remote
  batch writes each again after a `Client` full pass freed them (`lactose-renderer`, "Slots").
- `phases` has one entry for each row sampled, ascending by key, each key once, those left out
  of `remote` among them: the sample's status and its phase as the buffer gave them.
- A frame with no `RemoteView` has no remote rows and no phases, and drops the previous frame's
  placements.
- The sample allocates nothing in a steady frame: its buffers are kept between frames and grow
  only with the number of remote rows.

**The upload**

- `upload(ctx, rows, write)` calls `write` with every row in exactly one call, no call empty
  and none over 256 rows, and returns once every call has returned. Rows that fit one call are
  written from the calling job; more are written from forked child jobs of `ctx`, at once, in
  no stated order and on no stated thread (the calling job's among them).
- `write` must not need a lock or anything else the calling job holds across `upload`: a
  child may run on the calling job's thread, which does not return before every child has. A
  panic in `write` aborts the process, as any job's does (architecture section 5.1).
- `write` is `RemoteWriter::write` of the writer `Renderer::remote` makes, which may be called
  from several jobs at once and waits for nothing. Making that writer after the frame's
  `Client` pass has ended, and dropping it, which closes the frame's one remote batch, before
  `prepare`, are the frame's to order (`lactose-renderer`, "Slots" and "Concurrency").
  `upload` names nothing of the renderer: the writer reaches it as the closure. The pose
  names two things of it and calls none: `BoneTransform`, the type of a palette's entry,
  and `Mesh::BONES_MAX`, the most joints a render skeleton holds. A palette reaches
  `Renderer::palette` as the caller's closure too ("The pose").

## The render kinds

Two cooked kinds, read by the pose alone. `tools/cook` cooks both from a glTF source whose mesh
names a skin (`tools/cook/README.md`, "The render skeleton kind" and "The render clip kind");
this crate owns their types, their bytes and their loaders, since it is their one reader and
the renderer's kinds are `lactose-renderer`'s. Neither implements `SimulationAsset`, so no
code inside the determinism boundary can read either (architecture section 14).

Both keep the renderer's conventions for a cooked kind (`lactose-renderer`, "Cooked kinds"):
little-endian, no padding, nothing stored that the order implies; the format version first,
which `decode` answers with `VersionMismatch` when it is another; `InvalidData` for anything
else `decode` or `validate` refuses, naming the kind and the field as "the render skeleton's
{field}: ..." and "the render clip's {field}: ...". A value that passes `validate` has one
encoding: `decode(encode(v))` is `v`, and `encode(decode(b))` is `b`. Any change to a byte or
its meaning raises that kind's version alone.

**The render skeleton**

| | |
|---|---|
| Type | `RenderSkeleton`, its joints in the skin's `joints` order: joint `i` is palette entry `i` and skin-vertex joint index `i` |
| `Asset::KIND` | `AssetKind::from_name("presentation::render_skeleton")` |
| `FORMAT_VERSION` | 1 |
| Dependencies | none |
| Asset name | `<source path without .gltf>.render-skeleton` |

- The bytes: `0..4` the format version, `u32`; `4..8` the joint count `n`, `u32`; then `n`
  joints of 78 bytes each, in joint order: the parent, `u16`, a joint index below the
  joint's own or `0xFFFF` for a top joint; the rest translation, three `f32`; the rest
  rotation, four `f32`, `x, y, z, w`; the inverse bind transform, twelve `f32`, the three rows
  of a 3 by 4 matrix, each its three coefficients then its translation, as
  `BoneTransform::rows`. The length is `8 + 78 n`.
- A joint's rest is parent-local, its pose in its parent joint's space. A top joint's rest is
  in the asset's root space, turned to the engine's frame (`tools/cook/README.md`, "The
  engine's frame").
- A joint's inverse bind transform is the inverse of the joint's place at rest in the mesh's
  space: its rest composed from the top. A palette entry is the joint's posed place times it.
- `validate`, and so `decode`, refuses: no joint, or more than `Mesh::BONES_MAX` (256)
  (`joints`); a parent at or past the joint's own index (`parent`); a rest value that is not
  finite, or a rest rotation whose squared length, in `f64`, is more than `UNIT_TOLERANCE`
  from one (`rest`); an inverse bind value that is not finite, or an inverse bind transform
  that does not invert the joint's rest composed from the top (`inverse bind`). The last is
  held in `f64`: each entry of the place times the inverse bind transform is the identity's
  within `1e-4` on the turn, and within `1e-4` times one plus the place's farthest coordinate on
  the translation, the mesh kind's bind tolerance (`tools/cook/README.md`, "Skin"). So a
  skeleton made by hand cannot break the reach `Mesh::radius` is computed from.
- `decode` refuses bytes shorter or longer than `8 + 78 n`; `RenderSkeletonLoader` refuses a
  dependency list that is not empty (`dependencies`).

**The render clip**

| | |
|---|---|
| Type | `RenderClip`, cooked for one render skeleton, in its joint order and count |
| `Asset::KIND` | `AssetKind::from_name("presentation::render_clip")` |
| `FORMAT_VERSION` | 1 |
| Dependencies | its render skeleton, the one ID its bytes name |
| Asset name | `<source path without .gltf>.<name>.render-clip`, `<name>` the glTF animation's `name` |

- The bytes: `0..4` the format version, `u32`; `4..12` the render skeleton's `AssetId`,
  `u64`; `12..16` the frame count `f`, `u32`; `16..20` the joint count `n`, `u32`; `20`
  looping, one byte, 0 or 1; then `f n` samples of 28 bytes, frame-major (frame `k`'s joint
  `j` is sample `k n + j`), each a translation, three `f32`, then a rotation, four `f32`,
  `x, y, z, w`. The length is `21 + 28 f n`.
- A sample is parent-local, as a rest is; a top joint's is in root space, turned as its rest
  is. The frames are the source's keys, unresampled. A looping clip's frame after its last is
  frame zero; a one-shot holds its last.
- The ending is not `.clip`, so a simulation clip's processor takes `.clip` with no clash.
- `validate`, and so `decode`, refuses: frames below two, or below one for a looping clip
  (`frames`, anim's rule); no joint, or more than 256 (`joints`); the skeleton
  `AssetId::NONE` (`skeleton`); a sample count other than frames times joints, a value that is
  not finite, or a rotation whose squared length is more than `UNIT_TOLERANCE` from one
  (`samples`).
- `decode` refuses a looping byte other than 0 or 1 (`looping`), counts the remaining bytes
  cannot hold, checked before anything is allocated, and bytes left over.
  `RenderClipLoader` refuses a dependency list other than the one skeleton (`dependencies`).
- Which skeleton a clip is posed against is checked where a rig is made
  (`RenderRigs::insert`): the loader sees the skeleton's ID, not its joint count.

## The pose

The pose is evaluated in `f32` on the host, outside the boundary, from the rows of the pair the
frame acquired. It writes no component and publishes nothing: the palettes are its own, kept
in `Poses`, and leave only through the caller's closure.

**Which rows are posed**

- `pose` takes each row of the newer snapshot with an `AnimState` (`rows::<AnimState>()`,
  ascending by key), an `AnimRig` and a `MeshInstance`. A row without all three is no
  character and is passed over uncounted.
- A row is posed from the rig `RenderRigs` holds for its `AnimRig::machine` and its
  `MeshInstance::mesh`. No component names a row's render assets: the caller fills the table
  when the assets are published, not each frame. A rig's `clips` holds the render clip of each
  state of the machine by `StateIndex`; `None`, or an index past the end, is a state with no
  clip.
- `insert` replaces the rig of a pair it holds. It refuses, with `InvalidData` naming the
  skeleton or the state, what the loaders would refuse: a skeleton or a clip that `validate`
  refuses, so a hand-built handle is held to the loaders' rules. It refuses too, naming the
  state, a clip whose skeleton ID is not `rig.skeleton.id()` and a clip whose joint count is
  not the skeleton's. The table is then as it was. So no such skeleton or clip is met while
  posing. `remove` drops a pair's rig; its rows are left out of the next pose.
- A state's render clip must loop where its sim clip does: the phase wraps by the sim clip's
  mark, and the pose reads the render clip's. `insert` sees no sim clip and cannot check it.
  Where the two differ the row is still posed. A one-shot render clip over a looping sim clip,
  whose phase never reaches `Phase::END`, jumps at each wrap from a tick short of its end to
  its start, the frame that wraps showing the newer phase. A looping render clip of `f` frames
  over a one-shot sim clip shows, at `Phase::END`, frame `f - 1` blended toward frame zero by
  the weight `(2^32 - f) 2^-32` taken in `f32`, which is one for a clip of 128 frames or
  fewer: its first frame.
- Left out and counted in `PoseCounts`, each reason apart: `unrigged`, a row whose pair the
  table does not hold; `unclipped`, a row whose shown state, or whose outgoing state where a
  blend is drawn, has no clip. `posed` counts the palettes made.
- A row before its first advance (`AnimState::state()` is `None`) is posed at rest: each
  joint's sample is its rest. So is a remote row whose sample names no state.

**Sampling one clip** at a phase: anim's rule (`Clip::sample`), in `f32`.

- `intervals` is `f` for a looping clip of `f` frames, and `f - 1` for a one-shot.
- `position = phase * intervals`, in `u64`; frame `a = position >> 32`; and
  `t = position mod 2^32` as an `f32`, times `2^-32`.
- `Phase::END` on a one-shot is its last frame. A zero `t` is frame `a` alone. Frame `f` of a
  looping clip, the frame after its last, is frame zero.
- Between frames `a` and `a + 1`, a joint's translation is `a + (b - a) * t`, and its
  rotation the linear interpolation along the shorter arc (`b` negated where the dot product
  of the two is negative), divided by its length.

**A transition.** `AnimState::blend` gives the outgoing state, its phase and its weight. Each
joint's sample is blended toward the outgoing clip's sample, taken by the same rule, by the
weight, narrowed by `to_f32` once: the same translation and rotation rule with `t` the weight,
as `BonePose::blend` does.

**Composing.** The joints are taken in order. A top joint's posed place is its sample. Any
other joint's is its parent's composed with its sample: the rotation `p.r * s.r`, and the
translation `p.r` applied to `s.t`, plus `p.t`.

**The palette.** Entry `j` is the 3 by 4 matrix of joint `j`'s posed place times its inverse
bind transform: a `BoneTransform` that takes a vertex of the mesh at rest to its posed place in
the mesh's space (`lactose-renderer`, "Skinning"). A palette has the skeleton's joint count, in
its order.

**Which phase a frame shows.** A remote character shows the phase its sample carries, by the rule
of "A remote character's phase" below. Every other row shows a phase of the snapshots, by this
one. The frame shows the pair at its fraction `f`, clamped as
`interpolate` clamps it, to `[0, 1]` with NaN as one. `o` and `n` are the row's `AnimState`
in the older and the newer snapshot.

- The phase is interpolated where all of these hold:
  - the newer snapshot is not a cut (`PresentSnapshot::cut`);
  - the older snapshot holds the row's `AnimState`;
  - the newer snapshot's tick is `d` ticks after the older's, `d` at least one (the wrapping
    difference of the two ticks);
  - `n.state()` equals `o.state()` and is not `None`;
  - `o.ticks_in_state()` is at least one, and `n.ticks_in_state()` is
    `o.ticks_in_state() + d`, the sum taken in `u64`. So no state was entered between the
    two, the same state again among them, and no tick held the row. The older count is zero
    in a state only on a row that entered it on a tick its clip was missing.
- Then, with `looping` the state's render clip's mark:
  - `delta` is `n.phase().0.wrapping_sub(o.phase().0)` for a looping clip, and
    `n.phase().0 - o.phase().0` for a one-shot; a one-shot whose newer phase is below its
    older one shows the newer phase;
  - `step` is `delta * f`, the product rounded once in `f64`, then rounded down: never more
    than `delta`, since `f` is at most one;
  - the phase shown is `o.phase().0 + step`, wrapping for a looping clip. At `f = 0` it is the
    older phase and at `f = 1` the newer, bit for bit.
- Otherwise the phase shown is the newer snapshot's.
- A looping clip that advanced a whole clip or more between the two snapshots shows the
  advance less its whole clips: the phases are all the rule sees.
- A transition's outgoing state, its phase and its weight are the newer snapshot's at every
  fraction, so a blend steps at the tick rate ("Not in this crate yet").
- Neither `Teleported` nor the transform's `no_interpolate` enters the rule: a teleport moves
  the root, not the clip.
- Why interpolate at all: a character's root is drawn at the frame's fraction (`interpolate`,
  and the renderer's own rule for an instance), so a pose at the tick rate would lag the root
  it is drawn on by up to a tick.

**A remote character's phase** (D204). A remote row's `AnimState` in the snapshot is the newest
received, some ticks ahead of the time the row's root is sampled at, so a character's root and
its pose are taken from one sample.

- The rule holds for a row whose key has a sample in `RemotePhases` that is not `Missing`:
  `Interpolated`, and `Held` too, whose root stands at the state it is held at, before the first
  state after a spawn, around a teleport or past the newest. The row is posed from a copy of
  the newer snapshot's `AnimState` in which the `u32` at the offset `of` and the `u32` at the
  offset `phase` are the sample's. So the state shown is the one the sample names, at the
  sample's phase, wherever the newest row stands and at every fraction. There is no return to
  the newest row while the two differ: it is ahead of the root, and the phase would go back.
- Where the sample's `of` is the row's own `u32` there, the copy is the row but for its phase,
  and its blend is drawn as the row's. Where it is not, no blend is drawn: the outgoing state,
  its phase and its weight belong to the state the row is in.
- Every other row is posed by the rule before this one: a row sampled `Missing`, a row with no
  sample, and every row where `pose` is given `None`, as it is for a world with no remote view
  and for the prediction world.
- The offsets are the caller's, from the wire's form, and this crate holds no value for them. An
  offset that ends outside an `AnimState`, or a pair that is not of two of its words, is a
  caller's defect and may panic. The sample's own values never do: each is valid in its word,
  and one that names a state with no clip counts the row in `unclipped`.
- What is left, as the walker's round of 300 ticks shows it (walk, idle, wave, idle: four
  transitions, each a blend of 8 ticks), told every 4 ticks and sampled 6 ticks behind at 144
  frames a second, 720 frames:
  - The phase stands across a change of what is playing, at each transition and again at its
    blend's end, since the word at `of` names the outgoing state too. Between two states of
    different `of` the buffer gives the earlier's phase, and shows it for the 4 ticks between
    them: 66 to 79 of the 720 frames, by the tick the telling begins on.
  - Part of each blend is not drawn. The row is 2 to 6 ticks ahead of the sample, so its blend
    is drawn only until the row's own ends: of the 68 frames at a time the server's character
    blends, 48 to 63 draw none.
- A transition from a state to itself, of which the walker's machine has none, leaves the word at
  `of` as it was: the state is its own outgoing state in the blend of a restart, and with no
  blend too. So the buffer takes the two entries for one, and the phase runs forward through the
  rest of the clip and into the new entry within the gap between two received states; and the
  newest row's blend is drawn before the sample has reached the restart. A machine with restarts
  must cure both, with a word at `of` that tells one entry of a state from the next.
- `RemotePhases` says that the form has a phase, so a sample of `ReceivedPhase::NONE`, both words
  zero, is taken as what it is in such a form: state 0, with no blend, at its start. So a
  character that stands there is posed there until its sample leaves. The cost: an entity that
  gains its `AnimState` after its first received state, whose states before that say `NONE`,
  shows the start of state 0 for one gap, until the sampled time reaches the first state that has
  one.

**The pose's bound.** The test holds a palette entry in `f32` within `(8 d + 32) 2^-24` of the
same rule evaluated in `f64` on each of the turn's nine entries, `d` the skeleton's depth (the
most joints on a path from a top joint, the top joint counted), and that times `1 + 4 r` on
each translation entry, `r` its reach (the longest sum of rest link lengths on such a path, a
top joint's link its distance from the origin). Each composition rounds the turn by a few units
of `2^-24`, the sampling, the blend and the palette's product add a fixed number more, and a
translation's error is the turn's scaled by the distances it is applied to. For the walker
(`lactose-scene-gen`, "The characters"), `d` is 11 and `r` 2.2721 m: 7.15e-6 on the turn and
7.22e-5 on the translation. The worst measured, over 2,046 palettes at every phase and blend of
the reference test, is 1.70e-6 on the turn and 1.36e-6 on the translation; at rest, 2.38e-7. At
rest, with no clip, every entry is the identity's within the bound.

**Threads and memory**

- `pose` reads the rows serially, then poses them in batches of 16 characters, forked from the
  caller's `JobContext` as `upload` forks its writes; with 16 rows or fewer it poses them in
  the calling job. 16 characters of 64 joints are about a thousand joints, tens of microseconds
  of work, so a fork's cost is a small part of a batch's, and 256 characters make 16 batches
  to spread over the workers.
- Each batch writes a disjoint slice of one palette buffer kept between frames, split off with
  `split_at_mut`: no lock and no atomic. What the serial pass keeps of a row for its batch is
  its key, the index of its rig in the table, its slice and what it shows, which borrow
  nothing, so the row list is kept between frames too.
- A frame whose characters' joints fit the last frame's allocates nothing: the buffers grow
  only with the bones.
- On any number of workers the palettes are the same bits: each is a function of its row, and of
  its sample where it has one, alone.
- The samples and the rows are both in key order, so they are matched in one pass beside the
  serial one: no map, and no memory but the list of phases `Presentation` keeps.

**The hand-over**

- `hand_over` calls the caller's closure, `FnMut(WorldKind, StableKey, &[BoneTransform]) ->
  Result<()>`, once for each palette of the last pose, in ascending key order, with the newer
  snapshot's world kind. The client's frame passes `|kind, key, bones| renderer.palette(kind,
  key, bones)`; `pose` never calls `Renderer::palette` itself.
- A `ResourceExhausted` from the closure stops the hand-over, since the region's palettes are
  full (`Pool::PaletteBones`): that palette and every one after it are counted in
  `HandOver::exhausted`, and `handed` counts those before it. Any other error is returned at
  once.

## Not in this crate yet

- A boom that eases, or that knows a moving body: only the static collision of a region holds it.
- The visual blend of a correction (milestone 4); the prediction world's copy shadowing the
  replicated one, tested when `Client` holds both worlds (milestone 4); UI animation, the audio
  listener and markers (milestone 5). Decision 5.5.
- The presentation time of the remote rows: `RemoteView::at` is the caller's, from the
  client's clock, about three send intervals behind the server time of the states then
  arriving (net-host, D204).
- Device sources: every proof drives the camera with scripted samples.
- A blend between the ticks: a transition's outgoing phase and weight are the newer
  snapshot's at every fraction, so a blend steps at the tick rate, by one tick of its weight at
  most ("Which phase a frame shows").
- The blend of a transition at the time a remote character is sampled at: the buffer carries one
  phase, so what is drawn of a blend is the newest row's ("A remote character's phase").
- Fitting the render skeleton to `SimPose` (feet, hands, a ragdoll).

## Proof for milestone 2

The tests in `tests/`, one binary (D150), asserting on values, counts and orders and never on
timing.

| What | How |
|---|---|
| The camera rig's orbit (verification row 95, this crate's part) | `camera.rs`: for the six samples whose derived values `lactose-input` pins, and every 97th yaw unit at every 129th pitch unit with both limits, the raw sample at the sample's angles quantises back to it, and `Orbit::forward` and `Orbit::yaw_rotation` are its `aim` and `Yaw::rotation` within the angles' rounding; the cardinal directions of the world frame; the pose: the pivot is the rig's offset turned with the row from the interpolated transform, the boom with nothing to hold it the rest length, zero for a negative or NaN one, and no camera without a focus or a rig |
| A re-spawned body (verification row 99) | `interpolation.rs`: a prediction world's body despawned and spawned again under its key at x 10, from x 0: without `Teleported` the frame shows x 5 at fraction 0.5 and the camera's pivot with it; with `Teleported` at the newer snapshot's tick it shows x 10 at every fraction; one teleported at the older snapshot's tick blends. The fraction as the weight over a pair two ticks apart, its exact ends, the clamp and NaN; the rotation `slerp`ed; a pair of one tick shown as it is |
| The camera with the mesh it follows | `interpolation.rs`: a row with a mesh and a `CameraRig` moved 4 m a tick over one, two and five ticks between publications, extract's rows written to a model of the renderer's sink (present-api, "What the sink keeps"): at nine fractions of the frame the camera's pivot is where `FrameView::fraction`'s rule draws the mesh |
| Each remote slot written once a frame | `remote.rs`: a client world of 600 remote rows, a row with a slot and no mesh, one with a mesh and no slot, and one whose slot never received a state: every remote row once, ascending, with its mesh, at its sample, frame after frame with and without a publication; a released slot keeps its row where it was shown, one never shown is left out and counted; a despawned row is gone; a frame with no remote view has none. The upload of 0, 1, 256, 257 and 600 rows: each row in exactly one call, none empty, none over 256, the calls together the rows; and of 600 rows on four workers, each call waiting until two have been in progress at once: two were. That the rows are sampled in one `sample_batch` call, each slot once, is by inspection: no test counts the samples |
| Events delivered once | `events.rs`: a delivered event re-emitted by a rollback is not delivered again, and nothing is published for it; one whose re-simulated tick no longer emits it is cancelled once, in the next frame; a frame with nothing published since delivers nothing. Under four cadences of frames against publications with a two-tick rollback every eighth step: no key emitted or cancelled in two frames, and the net delivered of each key the net published |
| Outside the boundary | `cargo xtask boundary` passes with the crate outside `[lint_file_carriers]`: it declares nothing a world registers. The tests alone declare one system, `test::chirp`, which emits a sound request and writes no component |
| Cost (steering) | `cost.rs`, ignored, run by hand in release: 5,000 remote rows sampled and uploaded to a counting closure at 144 Hz for ten seconds, with a network thread pushing a state into every slot at 30 Hz; the median and the 99th percentile of the frame, and of the batch call made a second time after the frame, are printed. The ring's copy is not in it while `RemoteWriter::write` is the facade's. The median varies between runs, from about 0.26 to 1.8 ms, and the cause is not measured (the test's module comment) |

## Proof for milestone 3

The boom's tests are the module `boom.rs`. The pose's tests are modules of the one binary:
`cooked.rs` with `cooked/skeleton.rs` and `cooked/clip.rs`, `pose.rs` with `pose/rows.rs`, and a
case of `cost.rs`. Every rule of "The render kinds" and "The pose" fails one of them when it is
removed.

| What | How |
|---|---|
| The boom | `boom.rs`, over meshes that answer what a test told them and record what they were asked, since this crate may not name the backend: the schedule casts one sphere from the pivot in simulation space, of the view's radius, back along the view's orbit at four yaws and two pitches, for the rest length; the least of three meshes in every order of admission, and a released region not asked; no mesh and no hit the rest length bit for bit, and an answer past it no more; an orbit and a radius that are no cast's; a rig with no rest length asking nothing; each arm of the touching rule, a grazing normal's zero, and the cap of half the radius where that sphere starts free, touches too and meets nothing; `admit`'s and `release`'s entries. Over cooked meshes and the shipped backend: `lactose-app-client`'s `tests/boom.rs` |
| Golden bytes for both kinds, at version 1 | `cooked/skeleton.rs`: a three-joint skeleton, a top joint turned half a turn with a child and a branch, written by hand as 242 bytes; `cooked/clip.rs`: a two-frame one-shot of two joints (189 bytes) and a one-frame looping clip of three (105 bytes). Each module: the round trip both ways; another version a `VersionMismatch`; every prefix, a byte more and counts the bytes cannot hold refused; each refusal of `validate` one at a time by the field it names, with the tolerances' edges held on both sides; the loader given another dependency set |
| A pose equals a reference evaluated from the clip's keys | `pose.rs`, `the_pose_is_the_reference_at_every_phase_and_blend`: the test's own `f64` code, written from "The pose", composes the walker's rests from `lactose-scene-gen`'s values, inverts the binds, turns the top joint, samples each clip's keys and blends; the palettes made from the walker as `Character::cook()` cooks it are held to it within "The pose's bound" at phase zero, each frame, each interval's midpoint, one unit below a looping clip's wrap and `Phase::END` of the one-shot, and at blends between two looping clips and between a looping clip and the one-shot, at weights 1, 3/4, 1/2 and 1/4 and after the blend ends; and on a copy of the idle clip whose every other frame is negated, so consecutive keys differ in sign. It prints the bound and the worst measured |
| At rest | `a_palette_at_rest_is_the_identity`: the walker before its first advance, and the knight's render skeleton, every entry the identity's within the bound |
| The reach (D176) | `every_skinned_vertex_is_within_the_meshs_radius`: at every phase of the reference test and at blend weights 0, 1/2 and 1, every vertex of the walker's mesh skinned by the reference in `f64`, its weights its bytes over 255, lies within `Mesh::radius` (the farthest at 2.1303 m of 2.3678 m) |
| The phase a frame shows | `pose/rows.rs`: a character posed from the newer snapshot; its phase interpolated over a pair one tick apart and several, across a looping clip's wrap, and to `Phase::END` of a one-shot, fractions zero and one the older and the newer phase bit for bit; none across a cut, a state change or a re-entry, nor for a state written whole, as a replicated one is, whose ticks follow the older's; the newer shown for a one-shot whose newer phase is below its older in one state with its ticks following (a slower row's state written whole, and a one-shot render clip over a looping sim clip across its wrap), for a row held between the two, one the older lacks, one unset in the older, and one whose older count is zero (a state entered on a tick its clip was missing); a blending row's outgoing side the newer's at every fraction; the fraction clamped, NaN, infinity and two shown as one and -0.5 and negative infinity as zero |
| Which rows are posed | `pose/rows.rs`: a row without a mesh or without a rig passed over uncounted; each reason a row is left out counted apart. `pose.rs`: `insert` refusing a skeleton `validate` refuses, naming the skeleton, and a clip `validate` refuses, a clip of another skeleton and one of another joint count, each naming the state, and replacing a pair; a refused clip leaving the pair's rig as it was, posed as before; a removed pair's rows left out and counted; an empty table counting every character out |
| The hand-over | `pose.rs`: a recording closure sees each palette once, ascending by key, under the world's kind; a closure answering `ResourceExhausted` at each palette in turn stops there, with `handed` and `exhausted` counted and no call after; another error is returned |
| Threads | `four_workers_pose_what_one_does_bit_for_bit`: more rows than three batches, so the pose forks; on four workers the palettes are the bits one worker makes, at every snapshot |
| Nothing of it is read by the simulation (architecture section 17) | The tiers: a backend crate, which no foundation or game crate may name, and in `[server_denylist]`: `cargo xtask tiers`. The boundary: outside `[lint_file_carriers]`, registering nothing in a world: `cargo xtask boundary`. No simulation read: neither kind is a `SimulationAsset`, and two `compile_fail` doctests of the crate root, `PinnedTable::get` of an `AssetRef<RenderSkeleton>` and of an `AssetRef<RenderClip>`, do not build (the workspace's doctests go from 35 to 37). No write back: the pose takes the pair by shared reference, writes no component and publishes nothing |
| Cost (steering) | `cost.rs`, `pose_of_256_walkers`, ignored, run by hand in release: 256 walkers, a quarter blending between the two looping clips, their phases spread, posed for 1,440 frames paced at 144 Hz over a 60 Hz world, on one frame worker and on four; the median and 99th percentile of the pose, and of the pose with the hand-over to a counting closure, are printed, with the palette bytes a frame (786,432) and `skin`'s pre-pass arithmetic. No budget: the device's cost is `skin`'s. On an M1, load averages 2.23 3.30 7.20 before the run: one worker 565 µs median and 647 µs p99, four workers 206 µs and 248 µs; the hand-over adds under 2 µs |

## Proof for milestone 4

The tests are the module `pose/remote.rs` and a case of `cost.rs`.

| What | How |
|---|---|
| A remote character in the state and at the phase its sample names | `a_remote_walkers_round_is_posed_in_the_state_and_at_the_phase_its_sample_names`: a walker of the session's script and machine, its `AnimState` at each tick from a `Server` world; a `Client` world told of it every 4 ticks, from each of the four ticks the telling can begin on, by the staged row and by a state pushed to the buffer with the phase read at the offsets the registry gives; 768 frames at 144 Hz sampled 6 ticks behind. Every frame is sampled `Interpolated`, is held to the `f64` reference in the state the character was last told in at the sampled time and at the sample's phase, with the row's blend where the two are of one state, and is not what the snapshots alone would show; in one state the phase never goes back; and the states are shown in the order walk, idle, wave, idle, walk |
| The two remainders, counted | The same test, for each beginning of the telling, over the 720 frames of the round: those whose phase stands, those at a time the server's character blends which draw none, and those that draw one |
| Every other row is posed by the snapshots, bit for bit | `a_row_with_no_sampled_state_is_posed_by_the_snapshots_and_every_other_by_its_sample`: rows whose phase the pair interpolates, posed with the samples and without, at four fractions: one with no slot, one whose slot was released and one whose slot never had a state are the same bits; beside them one sampled between two states, one held at its newest state, one held before a teleport and one whose words are both zero are not, and are the reference's at the sample; remote rows that are no characters are passed over; a frame with no remote view lends no phase and poses every row by the snapshots |
| A held character's pose and root are of one tick | `a_held_character_is_posed_at_the_tick_its_root_is_drawn_at`: a walking character first told at tick 40 and teleported at 62, between two states, shown at 144 Hz from six ticks before the first: its root placed at `x` equal to the tick, each frame's phase is the walk's at the tick the root is drawn at, held in 24 frames, in 14 of them with a newer state staged, and it never goes back |
| Standing at the start of state 0 | `a_character_that_stands_at_the_start_of_state_0_leaves_it_when_its_sample_does`: a state 0 whose speed is a parameter, zero and then one: posed at its start for as long as the sample is, 5 frames of them with a newest state that has left, and then onward and never back |
| The clips a sampled row needs | `a_sampled_row_needs_the_clips_of_what_it_shows`: over a rig with no idle clip, the row left out is the one whose sample idles or whose drawn blend comes from the idle, not the one whose newest state does; a sample that names no state is posed at rest |
| Cost (steering) | `cost.rs`, `pose_of_5k_remote_walkers`, ignored, run by hand in release: 5,000 remote walkers, each at a tick of its walk so that none blends either way, 200 frames, each posed by the snapshots and by the samples in alternating order, on one frame worker and on four. On an M1 under other load, three runs, load averages 23 to 28 over one minute: one worker 11.4 to 12.5 ms median by either, the samples 21 to 34 µs more within a frame; four workers 3.7 to 3.8 ms by either, the samples 42 to 45 µs more |
