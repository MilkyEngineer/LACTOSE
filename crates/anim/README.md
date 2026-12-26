# lactose-anim

Animation inside the determinism boundary (architecture section 17): the state machine and
phase a character's clips play by, the events and root motion a clip carries, and the
deterministic sim skeleton that gives the simulation its sockets, hands, feet, head and
ragdoll bodies. Full pose evaluation and skinning are presentation and renderer work and are
not here.

| | |
|---|---|
| Tier | foundation |
| Determinism boundary | inside |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: implemented for milestone 1.** Every body runs, and every row of "Proof for
milestone 1" names the tests that hold it. Every sentence under "Behaviour the signatures
cannot express" is one a dependent crate may rely on. Architecture sections 4, 5.3, 6, 6.1, 8.2, 9.4, 13, 14, 15.1, 16, 17 and 22 are
the design; where this file and the architecture disagree, the architecture wins and this
file is wrong. Decision D128 records the choices those sections left open.
`crates/ecs/README.md`, `crates/sim/README.md`, `crates/physics-api/README.md`,
`crates/predict/README.md` and `crates/asset-api/README.md` are the contracts this crate
builds on and never restates: what they say about commands, events, transient columns,
stages and sets, bodies and the write-back, the prediction world's filter and build check,
and pinned asset tables holds here unchanged.

Amending a signature is allowed in the change that needs it. Say so in the change
description and list what changed, because `game-sim`, `predict`, `net`, `presentation`,
`present-api`, `cook` and `app` are written against this surface. `tests/consumers.rs` is
a compile-only sketch of what each of them writes, and its one test builds the schedule of
every world kind: a change that breaks it is a signature change to list.

## Surface

| Item | Purpose |
|---|---|
| `AnimRig` | Which state machine and sim skeleton a character animates with: two `AssetRef`s, persistent, replicated, extracted |
| `AnimState`, `Blend`, `StateIndex` | Where the state machine is: the state, its phase before and after this tick, the outgoing state and phase of a blend, ticks in state, entered (and whether the entry set the phase), finished, held; `phase_crossed` is section 6.1's test; persistent, replicated, extracted, all integers |
| `AnimParams`, `ParamIndex`, `PARAM_SLOTS` | What the game tells the machine: eight scalar values, level flags, one-tick triggers, the bits checked; `quantise` for a solver-derived value (D124); persistent, replicated |
| `RootMotion` | What the clip moved the root by this tick, in the character's space at the tick's start, for the movement system to apply: `apply` for a kinematic root, `velocity` for a dynamic one; transient |
| `SimPose`, `BonePose`, `BoneIndex`, `Outgoing`, `MAX_SIM_BONES` | The evaluated sim skeleton, root-local, at most sixteen bones; `world` and `socket` place a bone by a root `Transform`; `evaluate` is the per-character work; transient, extracted |
| `Phase` | A clip fraction in units of `1 / 2^32`: wrapping for a loop, saturating at `END` for a one-shot; `rate` (integer, from a Q16.16 speed), `advanced`, `passed`, `fraction` |
| `AnimEvent`, `AnimEventKey` | An authored clip event the phase passed this tick, emitted to the character's own key |
| `Bones`, `BoneLink`, `BoneMoved` | A character's bone rows (kinematic bodies swept to the pose, or limp and driving it), the row's link back, and the event a limp bone reports its stepped transform with |
| `Clip`, `RootSample`, `ClipEvent`, `ClipLoader` | A clip cooked for one skeleton: parent-local samples per bone, a root track, events; kind `anim::clip` |
| `StateMachine`, `State`, `Transition`, `Condition`, `StateKey`, `StateMachineLoader` | States playing clips and the ordered transitions between them; kind `anim::state_machine` |
| `Skeleton`, `Bone`, `BoneRole`, `BoneBody`, `BoneJoint`, `Socket`, `BoneKey`, `SkeletonLoader` | The sim bones (parents first), their roles, rest poses and ragdoll bodies, and the sockets hung off them; kind `anim::skeleton` |
| `register_types`, `register_systems`, `sets::{DRIVE, ADVANCE, EVALUATE, REPORT, FIT, BONES}` | What `app` adds to a `SimulationBuilder`, and the six sets a game orders itself by |

Hidden plumbing: none. The five systems live in a private module and `sets` is the only
way to order against them; `SimPose::set_bone` is crate-private, the ragdoll fit's write.
What the implementation may reshape without a signature change: the bodies of
`Clip::sample`, `Clip::root_motion`, `SimPose::evaluate`, `SimPose::rest`, `Bones::spawn`,
`Bones::set_limp` and the three `validate`s, each of whose contract is its doc comment and
the sections below. The cooked byte form ("Assets" below) changes only with its kind's
`FORMAT_VERSION`.

## What each consumer needs, and where this surface gives it

| Consumer | Needs | Where |
|---|---|---|
| Game crates (`game-sim`, milestone 5; the milestone 1 spike's predicted character) | A state machine and phase advanced per tick from simulation inputs | `AnimParams` written in `sets::DRIVE` (`Mut`, `set_if_neq`); `anim::advance` in `sets::ADVANCE` reads them and writes `AnimState`; the machine is the `AnimRig`'s asset |
| | Phase crossings and authored events as deterministic events, exactly once per pass | `AnimState::phase_crossed(mark)` in any system after `sets::ADVANCE`; `Events<AnimEvent>` with `for_target(*key)` ("Phase and crossings" below) |
| | Root motion as a displacement the movement system applies, to a kinematic or a dynamic root | `RootMotion` after `sets::ADVANCE`: `apply(&Transform)` is the kinematic sweep target, `velocity(&Transform, &Velocity, dt)` the dynamic body's horizontal and yaw `Velocity`, its vertical kept ("Root motion" below); this crate never moves the root |
| | Hand, foot, head and socket transforms for hit volumes and placement | `SimPose::world(&root, bone)` and `SimPose::socket(..)` with `Skeleton::bone_of(BoneRole)` and `Skeleton::socket(BoneKey)`, after `sets::EVALUATE` in `Stage::Simulation` (animated characters) or after `sets::BONES` in `Stage::Post` with the stepped root (every character, the fitted ragdoll included in a server world) |
| | Everything in fixed point or `lactose_math` scalars, keyed by `StableKey`, under section 8.2 | `Phase` and every `AnimState` field are integers; values are `Scalar`; keys are origin keys ("Keys and units" below) |
| | A ragdoll, and bodies to hit | `Bones::spawn` and `Bones::set_limp` from a server-only kernel of the character; bone rows exist in the server world alone, so predicted queries hit capsules only ("Bones and ragdolls" below) |
| `predict`, `net-api` | Which components are persistent and replicated, that every simulation-read field compares at full precision, and that no replicated field is derived from a solver-written value (D124) | `AnimRig`, `AnimState`, `AnimParams`, `Bones` and `BoneLink` are `persistent, replicated`; `RootMotion` and `SimPose` are `transient`; the replicated integers compare by bytes, the parameter scalars by canonical bits, so a solver-derived parameter goes through `AnimParams::quantise`; bone rows are the server's alone and, once `net-api`'s `Unreplicated` marker lands, are not sent; until then `Bones` is not for a networked session ("Prediction and replication" below); a claimed character the stream builds has `RootMotion` and `SimPose` by the frame's statement of its transient components, and this crate adds neither (D141); nothing holds state outside rows and no channel exists |
| `physics-api` | The ragdoll bodies as bodies or colliders, the direction, and a collider rule that keeps them off their owner | Bone rows with `Transform`, `RigidBody` and `Collider`, joints as `Joint` rows: the pose drives kinematic bodies through `Commands::set` of `Transform` in `Stage::Post`; limp, dynamic bodies drive the pose through `BoneMoved` events; a bone collider admits no bone and no capsule ("Bones and ragdolls" below) |
| Presentation (milestones 2 and 3) | The sim skeleton's evaluated transforms as rows the presentation schedule reads | `SimPose` (`extracted`, root-local, the fitted pose for a limp character in a server world, empty in a prediction world) beside the extracted root `Transform`; `AnimRig` and `AnimState` extracted for the render pose ("Presentation" below); a row with any of the three is a presented row, so the presentation snapshot holds them beside the root's `Transform` (`crates/present-api/README.md`, "The snapshot") |
| Assets (`asset`, `cook`) | The authored clip, machine and skeleton data as `asset-api` kinds, and the cooked form | `Clip`, `StateMachine`, `Skeleton` with `KIND` and `FORMAT_VERSION`; `ClipLoader`, `StateMachineLoader`, `SkeletonLoader` through `ErasedLoader::new`; the byte form ("Assets" below) |
| `sim`, SOUR | Systems placed in the stages, readers after them, every type registered | `register_systems` puts `ADVANCE` and `EVALUATE` in `Stage::Simulation` and `REPORT`, `FIT`, `BONES` in `Stage::Post`; `register_types` ("The tick" below) |
| `app` | Registration beside every other crate's, in every world kind | `register_types` and `register_systems`; no setup function, no resource |

## The registration a game crate writes

```rust
use lactose_anim::{AnimParams, AnimState, Phase, RootMotion, SimPose, sets};
use lactose_ecs::{Mut, PresentEvents, StableKeyOf, SystemSet, system};
use lactose_physics_api::Transform;
use lactose_sim::{Registration, Stage};

/// Section 6.1's `footsteps` goes here: after the advance, which writes the state it reads.
pub static ANIM_READERS: SystemSet = SystemSet::new("game_sim::anim_readers").after(&[&sets::ADVANCE]);
/// Readers of the state, the root motion and the events, in `Stage::Simulation`.
pub static MOVEMENT: SystemSet = SystemSet::new("game_sim::movement").after(&[&sets::EVALUATE]);
/// Readers of the stepped pose, in `Stage::Post`.
pub static HITS: SystemSet = SystemSet::new("game_sim::hits").after(&[&sets::BONES]);

/// The game's parameter writer goes in this crate's `DRIVE` set, before the advance.
#[system(name = "game_sim::drive_anim", worlds = [server, prediction], in_set = sets::DRIVE)]
fn drive_anim(params: Mut<AnimParams> /* , the game's inputs */) { /* params.set_if_neq(..) */ }

#[system(name = "game_sim::footsteps", worlds = [server, prediction], in_set = ANIM_READERS)]
fn footsteps(present: PresentEvents, key: StableKeyOf, anim: &AnimState) {
    if anim.phase_crossed(Phase::HALF) { /* present.emit(*key, AudioRequest::at(sound, position)) */ }
}

#[system(name = "game_sim::apply_root_motion", worlds = [server, prediction], in_set = MOVEMENT)]
fn apply_root_motion(motion: &RootMotion, pos: Mut<Transform>) {
    let next = motion.apply(&pos);
    pos.set_if_neq(next);
}

pub fn register_systems(registration: &mut Registration) {
    registration
        .stage(Stage::Simulation)
        .sets(&[&ANIM_READERS, &MOVEMENT])
        .add(&DRIVE_ANIM)
        .add(&FOOTSTEPS)
        .add(&APPLY_ROOT_MOTION);
    registration.stage(Stage::Post).sets(&[&HITS]);
}
```

`app` calls `lactose_anim::register_types` on the `TypeTable` beside
`lactose_physics_api::register_types` (the bone rows' components are physics-api's) and
adds `lactose_anim::register_systems` with `SimulationBuilder::systems`. There is no setup
function: this crate holds no resource. A character is spawned with the five components
(`AnimRig`, `AnimState::UNSET`, `AnimParams::ZERO`, `RootMotion::ZERO`, `SimPose::EMPTY`)
beside its `Transform`; `tests/consumers.rs` is the whole of it, section 6.1's `footsteps`
included as the architecture writes it.

## Behaviour the signatures cannot express

**Keys and units** (architecture sections 7 and 8.2)

- Every entity named here is an origin `StableKey`: `AnimEvent::target` and
  `BoneMoved::owner` are what `StableKeyOf` yields, and `BoneLink::owner` and the keys
  `Bones` holds are `EntityRef`s written through commands, so storage holds origin keys and
  a bind changes no bytes. A bone, a state or a parameter is named by its index into the
  rig's assets, never by a key; the keys (`BoneKey`, `StateKey`, `AnimEventKey`, each the
  xxh64 of an authored name with seed zero) live in the assets, where a game looks an index
  up once.
- A phase is a `u32` fraction of its clip in units of `1 / 2^32`; every other quantity is a
  `Scalar`, `Vec3` or `Quat` of `lactose_math`. No float of the platform library is
  computed, no clock is read, no map is iterated, and nothing but rows carries state across
  a tick: the assets are immutable, pinned by the region, and read through `Ctx::assets`.
- Character space is the simulation's: right-handed, `+Y` up, `-Z` forward at yaw zero, a
  positive yaw turning left (architecture section 5.3). A clip's samples are in it; a
  clip's root track is in it as it was at the clip's start; `RootMotion` is in it as it is
  at the start of the tick; a `SimPose` is in it relative to the root. The cooker turns
  glTF's `+Z` forward half a turn about `+Y` as it does for meshes.
- Every component is its scalars then a tail that is a multiple of eight bytes, sizes
  asserted in `lib.rs` for both scalar widths; a field added later takes the next free ID
  and never renumbers another. `AnimParams` checks its bits: a flag or trigger bit of 32 or
  more is a debug assertion, and in a release build the flag reads false and the write does
  nothing.

**The tick** (architecture sections 5.2, 6.1 and 16; `crates/sim/README.md`, the stages)

Five systems in six sets: the two of `Stage::Simulation` declare
`worlds = [server, prediction]`, the three of `Stage::Post` `worlds = [server]`, since bone
rows exist in the server world alone ("Prediction and replication" below). In
`Stage::Simulation`, in this order: the game's parameter writers in `sets::DRIVE` (this
crate places nothing there); `anim::advance` in `sets::ADVANCE` (`Ctx`, `StableKeyOf`,
`EventWriter<AnimEvent>`, `&AnimRig`, `Mut<AnimParams>`, `Mut<AnimState>`,
`Mut<RootMotion>`); `anim::evaluate` in `sets::EVALUATE` (`Ctx`, `&AnimRig`, `&AnimState`,
`Option<&Bones>`, `Mut<SimPose>`). In `Stage::Post`, after the physics write-back, which is
exclusive and needs no edge: `anim::report_bones` in `sets::REPORT`
(`EventWriter<BoneMoved>`, `&BoneLink`, `&Transform`); `anim::fit_ragdoll` in `sets::FIT`
(`Ctx`, `Events<BoneMoved>`, `StableKeyOf`, `&AnimRig`, `&AnimState`, `&Bones`,
`&Transform`, `Mut<SimPose>`); `anim::drive_bones` in `sets::BONES` (`Commands`, `&Bones`,
`&SimPose`, `&Transform`, no declared write).

- The rule a game follows, which the schedule enforces by refusing the build on an
  unordered conflict: a `Stage::Simulation` system that touches `AnimParams`, `AnimState`,
  `RootMotion` or `SimPose` is in `sets::DRIVE` (a parameter writer) or in a set declared
  `.after(&[&sets::ADVANCE])` or `.after(&[&sets::EVALUATE])`; a `Stage::Post` system that
  reads `SimPose`, or that declares a write of `Bones`, `BoneLink` or `RigidBody` (the
  ragdoll helpers), is in a set declared `.after(&[&sets::BONES])`. A `Stage::Post` reader
  of `Transform` needs no edge against this crate: `anim::drive_bones` writes bone
  transforms through commands, which apply at the stage's closing sync point after every
  system has run, so it declares no write and physics-api's "every other `Stage::Post`
  system reads the stepped rows after the write-back with no edge" stays true with this
  crate registered. `sets::DRIVE` is the one set another crate's systems are placed in;
  `app` may instead order the game's own set before `sets::ADVANCE` with
  `Registration::order`.
- `RootMotion` and `SimPose` are transient: zeroed at the input sync point, written by
  `anim::advance` and `anim::evaluate` through `Mut` every tick, and the schedule refuses a
  reader not ordered after one of those writers (`TransientBeforeWriter`), so no system
  reads a zeroed pose by mistake. In the server world `anim::fit_ragdoll` is a second
  declared writer of `SimPose`, in `Stage::Post`, so a `Stage::Post` reader after
  `sets::BONES` is after a writer in its own stage as well; in the prediction world it is
  after `anim::evaluate` alone.
- A `Client` world runs none of the five (it runs no simulation system); `register_systems`
  there declares the sets alone, so one registration function serves every kind. The
  prediction world runs `anim::advance` and `anim::evaluate` over the claimed rows, the
  local player's character, and declares the three `Stage::Post` sets with nothing in them,
  so a game's set ordered after `sets::BONES` builds in every world kind.
- `anim::advance` stamps `AnimState` every tick it advances (the phase changes) and on the
  first tick of a hold (the held mark), and `AnimParams` only when it clears a trigger,
  through `set_if_neq`; `anim::evaluate` and `anim::fit_ragdoll` stamp `SimPose` every tick
  they write it. A game writer of `AnimParams` uses `set_if_neq` so an unchanged tick
  replicates nothing.

**The state machine** (architecture sections 17 and 18)

`anim::advance` does the following for one character, in this order, and nothing else:

1. Looks the rig's `StateMachine` up in the region's pinned table (`Ctx::assets`). If the
   table has not entered or the machine is missing or of the wrong kind, it marks
   `AnimState` held and leaves the rest of it and `AnimParams` as they are, writes
   `RootMotion::ZERO`, emits nothing and logs at target `anim` ("What is logged" below). The
   tick runs; this is a hold. A held row keeps the last advance's phases and entry, so
   `phase_crossed`, `entered` and `entry_was_set` read false while it is marked held, and
   the hold repeats none of that advance's crossings. A hold marks the row held unless step
   2 entered on this tick, which only step 4's hold can follow.
2. If the state is `UNSET` or its index is out of the machine's range, enters
   `StateMachine::initial` at `Phase::ZERO`: entered with the phase set, ticks in state zero
   (one after step 6), no blend, not finished, not held. No transition is tried on that
   tick.
3. If a blend is in progress and its outgoing state is out of range, or its clip is
   missing, the blend ends (the outgoing state set equal to the state) and the tick goes
   on: a save or a replicated state taken mid-blend against a machine with fewer states
   plays on.
4. Looks the state's `Clip` up (and the outgoing state's, during a blend). If either is
   missing or of the wrong kind: a hold, as in step 1, with the state as steps 2 and 3 left
   it, except that a hold on a tick whose step 2 entered does not mark the row held: that
   tick reports the entry, and its entry phase as crossed, once, with `ticks_in_state` zero,
   and no `ClipEvent` fires, the clip's events not being there; the held ticks after it
   report nothing, and the first advance once the clip is there
   passes `(ZERO, phase]` and does not report the entry phase again.
5. Otherwise, unless the state was entered in step 2, tries the transitions in the
   machine's order, with `AnimState` and `AnimParams` as they are before this tick's
   advance (the phase of the previous tick, the triggers the game set since). A transition
   applies when `from` is the current state (a `from` equal to `to` is a restart and
   applies in the current state), or `from` is `None` and `to` is not the current state;
   it is taken when every one of its conditions holds (`Condition` names each); the first
   taken ends the search, so at most one transition is taken per tick. Taking it: the
   state becomes `to`, entered; its phase is `entry_phase`, with the entry marked as set,
   or, with `keep_phase`, the phase it had, with the entry marked as kept;
   `previous_phase` is set to that entry phase; finished is cleared; with `blend_ticks`
   above zero the outgoing state and its phase are kept as the blend, with the blend's
   length, else the blend is none. If the clip of `to` is missing or of the wrong kind, the
   transition stands and the tick ends there as step 4's hold on an entry tick does: the
   row is not marked held, `ticks_in_state` stays zero, `RootMotion::ZERO` is written,
   nothing is emitted, the triggers are consumed (step 10, since the transitions were
   tried), and the tick reports the entry, and a set entry phase as crossed, once, with no
   `ClipEvent` fired, the clip's events not being there; the ticks after it, until the clip is there, are step 4's holds, and the first advance then
   passes `(entry phase, phase]`. Not taking any: entered is cleared and `previous_phase`
   becomes the phase.
6. `ticks_in_state` is incremented, saturating, and the held mark is cleared.
7. The phase advances by `Phase::rate(clip.duration_ticks, state.speed * value)` where
   `value` is `AnimParams::values[speed_param]` or one, wrapping for a looping clip and
   saturating at `END` otherwise (`Phase::advanced`); a one-shot that holds `END` after the
   advance is finished, and stays so until the state changes. During a blend the outgoing
   state's phase advances likewise by its own rate, and the blend ends, its outgoing state
   set equal to the state, on the tick `ticks_in_state` reaches the blend's length.
8. `RootMotion` is written as `clip.root_motion(previous_phase, phase)`; during a blend it
   is blended with the outgoing clip's root motion over its own advance, translation and
   yaw each interpolated by the outgoing weight.
9. One `AnimEvent` is emitted for every `ClipEvent` of the current clip the advance passed
   ("Phase and crossings" below), in the order it passed them (ascending by phase; across
   a wrap those in `(from, END]` ascending, then those in `[ZERO, to]` ascending), to the
   character's own key; none for the outgoing clip.
10. If step 5 tried the transitions and any trigger was set, `AnimParams` is rewritten
    with `triggers` zero through `set_if_neq`; values and flags are never written by this
    crate.

The trigger rule that follows: a trigger is consumed by the first advance that tries
transitions after it was set (step 5), whether or not a transition took it. The entry
advance (step 2) and a hold (steps 1 and 4) try none and consume none, so a trigger the
game sets before the character's first advance, or while its assets are missing, waits for
the first advance that tries, which may be later than the game expects; a game that wants a
trigger to lapse clears it itself. So a trigger set by the game in `sets::DRIVE` fires a
transition in the same tick's advance and is gone by the next; a `Finished` transition is
taken the tick after the one-shot reached its end, which is one tick of holding the last
frame; a restart (`from == to`) re-enters the state, with a blend between the clip at its
two phases when `blend_ticks` is set; a negative or non-finite speed is refused at load and
a negative or non-finite `speed * value` holds the phase (rate zero); and a state the game
never leaves loops forever.

**Phase and crossings** (architecture section 6.1)

- `Phase::rate(duration_ticks, speed)` is an integer ceiling from a fixed-point speed:
  `q = clamp(to_i64(speed * 2^16), 0, 2^32 - 1)` (toward zero; the one float operation is a
  product by a power of two, exact in both scalar widths), then
  `min(ceil(2^32 * q / (duration_ticks * 2^16)), u32::MAX)` in 128-bit integers; zero for a
  speed that is not finite, negative or zero, for a finite positive speed below `2^-16`
  (under one Q16.16 unit) and for a zero duration. The ceiling is part of the contract and
  gives, for `d` up to `2^16` ticks (18.2 minutes at 60 Hz): a one-shot of `d` ticks holds `END` on tick `d` of its state;
  `Phase::from_fraction(f, d)` is crossed on tick `f`; a loop of `d` ticks wraps on tick `d`
  of each cycle until the lead the ceiling adds, `d * rate - 2^32` units a cycle, sums to a
  rate: its `m`-th wrap, `m = ceil(rate / (d * rate - 2^32))`, comes one tick early, on tick
  `m * d - 1` of the state, never sooner than `2^32 / (d - 1)` ticks in. At 60 Hz that is
  452 hours at `d = 60`, 191 hours at `d = 600` and `d = 1800`, 10.4 hours at `d = 3600`,
  and 2.78 hours at the shortest among loops up to two minutes (`d = 7161`); a game that
  needs a loop exact to the tick for longer restarts the state. Both scalar widths give one
  rate for any speed both hold. The clamp is part of it too: a speed of `duration_ticks`
  cycles per tick or more gives `u32::MAX`, under which a one-shot reaches `END` in one tick
  and a loop's phase moves back one unit a tick, which is meaningless; a machine's speeds
  are authored below its clips' durations and a `speed_param` that could exceed them is the
  game's to bound, since the clip is another asset and neither `Phase::rate` nor the
  machine's validation sees its duration.
- `Phase::passed(from, to, mark)` is `mark` in `(from, to]` when `to >= from`, and in
  `(from, END] ∪ [ZERO, to]` when `to < from` (a loop that wrapped; an advance wraps at most
  once). `AnimState::phase_crossed(mark)` is `passed(previous_phase, phase, mark)`, plus, on
  the tick the state was entered with its phase set (the initial state, or a transition
  without `keep_phase`), a mark equal to the entry phase (a footstep authored at phase zero
  plays when the cycle starts). A kept phase was already passed by the tick that reached it,
  so the entry tick of a `keep_phase` transition reports only what its own advance passed,
  and a walk-to-run transition on the tick after the walk landed on a mark does not double
  the footstep. `AnimState::entry_was_set` tells the two entries apart. Each pass over a
  mark is therefore reported exactly once, by the system that reads the state this tick,
  whatever the rate, and a tick with no advance reports nothing: at rate zero the two phases
  are equal, and a held tick reads false for every mark (step 1).
- `ClipEvent`s are passed by the same rule, so an authored event and a game's own mark at
  the same phase fire on the same tick, except on an entry tick whose clip is missing,
  where `phase_crossed` reports a set entry phase and no `ClipEvent` fires, the clip's
  events not being there (steps 4 and 5): an authored event at the entry phase is not
  emitted for that entry, and the first advance once the clip is there passes only
  `(entry phase, phase]`.
- `Phase::fraction` is in `[0, 1]`: below one for every phase at eight-byte scalars, and
  `END` rounds to one at four-byte scalars.
- A phase is a fraction, not a frame, so a re-cooked clip with another sample count or
  another `duration_ticks` entering at the input sync point (architecture section 14)
  changes what a stored phase samples and how fast it moves, never whether it is valid, and
  a saved or replicated `AnimState` is valid against any version of its machine's assets
  whose state count covers its index (step 2 re-enters the initial state otherwise, step 3
  ends a blend it cannot continue).

**Root motion** (architecture section 17)

- A clip's root track is the root's pose per frame in character space at the clip's start,
  `frames + 1` entries for a loop (the last where the cycle ends: sample zero displaced by
  the cycle's total motion) and `frames` for a one-shot, or empty. Entry zero is the
  identity, the character at the clip's start, which `Clip::validate` checks: below, each
  translation is turned back by the yaw since entry zero and the wrap takes the last
  entry's yaw as the cycle's turn, so a turned entry zero would turn the translation of
  every motion by its yaw, one-shots included, as well as add it to the cycle's turn.
  `Clip::root_motion(from, to)` gives the motion in the character's space at `from`, turning the track's difference
  back by the yaw already turned: `translation = R(-yaw(from)) * (track(to) - track(from))`
  and `yaw = yaw(to) - yaw(from)`, with `track` and `yaw` sampled by the rule of
  `Clip::sample` and `R(a)` the rotation by `a` about `+Y`; across a wrap (`to < from`),
  `R(-yaw(from)) * (end - track(from)) + R(total - yaw(from)) * (track(to) - track(0))`
  and `total - yaw(from) + yaw(to)`, `end` and `total` the track's last entry and its yaw.
  So a looping walk's motion sums to its total over one cycle whatever the rate, a turning
  clip applied tick by tick ends where it was authored up to the rounding of each tick's
  application (about a unit in the last place per tick applied), and a one-shot's motion
  reaches its track's end.
- The displacement is the character's at the start of the tick. `RootMotion::apply(&root)`
  turns the translation into world space by the root's rotation and adds it, and applies the
  yaw about the world's `+Y` before the root's rotation: what a kinematic character writes
  to its `Transform` row, and the physics sync sweeps it there during the step.
  `RootMotion::velocity(&root, &current, dt)` is the root's `current` velocity with its
  horizontal and yaw parts replaced by those that cover this motion in one tick of `dt`
  seconds (`TickDelta`): `linear.x` and `linear.z` the translation turned into world space
  and divided by `dt`, `angular.y` the yaw divided by `dt` about the world's `+Y`. Every
  other component is the row's: the clip drives the horizontal and the yaw, the vertical is
  the game's (gravity, which the solver accumulates in `linear.y`, and jumps), and a clip's
  vertical motion is not applied to a dynamic root. A dynamic character writes that
  velocity: the solver moves and turns the body during the step with no placement and so no
  `Teleported`, falls as it would without the clip, and clients keep interpolating it. Such
  a character locks `ROTATION_X | ROTATION_Z` and leaves `ROTATION_Y` free (the spike's
  capsule locks all three and turns nothing), and takes the solver's own contribution to its
  yaw, contact torque and angular damping, as the price of being dynamic; a character that
  must turn exactly is kinematic. A game that steers by input ignores or scales either. This
  crate moves no root and declares no write of `Transform` or `Velocity`.

**The sim skeleton** (architecture sections 13 and 17)

- `SimPose::evaluate(skeleton, clip, phase, outgoing)` is, per bone in skeleton order:
  `clip.sample(phase, bone)`, blended toward `outgoing.clip.sample(outgoing.phase, bone)`
  by `outgoing.weight` when a blend is given (`BonePose::blend`: translation lerp,
  rotation nlerp along the shorter arc, never a slerp), composed onto the parent's
  already-composed pose (`BonePose::compose`), bone zero onto nothing. The result is
  root-local: a function of the state and the assets alone, valid for the whole tick, and
  a reader places a bone by the root `Transform` of the moment with `SimPose::world`, the
  stepped root in `Stage::Post`. `Clip::sample` reads the two frames the phase lies between
  (`phase * intervals / 2^32` in integer arithmetic, `intervals` the frame count for a
  loop and one less for a one-shot) and blends them by the fraction, one `lactose_math`
  division; `END` on a one-shot samples the last frame exactly, as does a phase whose
  position falls on a frame (a zero fraction), which is that frame's sample unblended.
  Allocates nothing: the
  pose is a fixed array, the clip is read in place.
- A clip is evaluated only against the skeleton it was cooked for (`Clip::skeleton`), with
  the skeleton's bone count; any other clip gives `SimPose::EMPTY`, as does a state that is
  `UNSET`. A character without `SimPose` is not evaluated at all: a non-player with a state
  machine and no skeleton spawns without the component and pays nothing.
- A limp character (`Bones::is_limp`) is not evaluated either: `anim::evaluate` writes
  `SimPose::EMPTY` and, in the server world, `anim::fit_ragdoll` writes the pose in
  `Stage::Post` from the bone rows ("Bones and ragdolls" below). So one evaluation serves an
  animated character's whole tick, and a limp character's pose exists in the server world
  from `sets::FIT` on: a `Stage::Simulation` reader finds it empty (`SimPose::world` gives
  `None`), a `Stage::Post` reader after `sets::BONES` and the server's extract find the
  fitted pose. In the prediction world a limp local character's pose stays empty all tick,
  and a client's presentation ragdolls it as it does a remote one ("Presentation" below). A
  hit volume read in `Stage::Simulation` therefore misses a ragdoll, which is what the
  bodies are for.
- `SimPose::EMPTY` and `BonePose::ZERO` are all zero bytes, the content of a zeroed
  transient column, so a tick that leaves a row empty stamps nothing.
- A socket is an offset on a bone, not a bone: `SimPose::socket` composes it on demand, so
  sockets are free at evaluation and do not count against `MAX_SIM_BONES`. Hands, feet
  and the head are bones found by `Skeleton::bone_of(BoneRole)`.
- The per-character work is bounded by `MAX_SIM_BONES`: sixteen bones, each two sample
  reads, a lerp and an nlerp, the same again and a blend during a cross-fade, and one
  compose; then a 904-byte row write at eight-byte scalars. Two binary searches in the
  pinned table find the assets. That is what "Proof for milestone 1" measures against the
  0.5 ms budget for 200 characters, and nothing else is in that budget.

**Bones and ragdolls** (architecture sections 16 and 17; `crates/physics-api/README.md`,
"Bodies" and "Joints")

- The direction: while a character is animated, the pose drives the bodies; when it is
  limp, the bodies drive the pose. Chosen because physics cannot be told a pose except
  through rows (a kinematic body sweeps to its `Transform` row during the step) and a kernel
  reads its own row only, so the only deterministic cross-row paths are commands and
  events: the character writes its bones' transforms through `Commands::set`, and a bone
  reports its stepped transform through an event. The alternative, the bones evaluating
  themselves, would need every bone kernel to read its owner's state and clips, which no
  kernel can.
- A bone row is spawned by `Bones::spawn` from a kernel of the character that declares
  `worlds = [server]`: for every skeleton bone with a `BoneBody`, a row with `Transform`
  (the bone placed by the root at the pose given), the body's `RigidBody` made kinematic,
  its `Collider`, `OwnedBy` the character (so it migrates and despawns with it) and a
  `BoneLink` back; for every such bone whose `BoneJoint` has an ancestor with a body, a
  `Joint` row owned by the bone row; and `Bones` written onto the character naming the rows,
  placeholders resolved at apply. The bone rows exist from the next sync point on and are
  bodies from the next physics sync point on, when the write-back also adds a `Velocity` to
  each swept row. The helper takes the character's current `Bones` and does nothing, logged,
  when it is `Some`: a character has one set of bone rows. It is called at most once per
  owner per tick: the `Bones` it reads is the row as of the last sync point, which a call
  earlier in the same tick has not written yet, so a second call in that tick records a
  second set of rows that `Bones` does not name and nothing sweeps. Called from a server-only system,
  the spawns are not predicted: each row's origin key is a runtime `NetId` and no claim
  passes on (`crates/ecs/README.md`, "Keys"), so `lactose-predict`'s destruction of an
  unechoed predicted spawn never applies to them. `Bones::set_limp` is called from a
  server-only system too.
- A bone collider touches no bone and no character capsule. Two colliders touch only when
  each one's `filter` meets the other's `membership` (physics-api's `CollisionGroups`, "and
  vice versa"), so the rule is on the bone group set, not on one collider: over a skeleton's
  bodies, the OR of the memberships and the OR of the filters share no bit, which
  `Skeleton::validate` checks, and no two bones of the skeleton make a contact, jointed or
  not. A skeleton's bones share one bone group set, and across skeletons it is the game's to
  keep: every skeleton's bone memberships within the set and its bone filters outside it, so
  no two characters' bones touch either. A bone's filter excludes the character capsule's
  membership, so no bone touches a capsule whatever the capsule's filter; that too is the
  game's bit assignment, as every group is. What hits a bone is a query, a sensor or a
  weapon collider in a group the bone's filter admits and whose filter admits the bone's
  membership. The rule exists because physics-api's `Joint` has no contacts flag and groups
  are per collider, not per pair: an animated kinematic bone overlapping its owner's dynamic
  capsule would push the capsule every step, and limp jointed bones would collide at every
  joint. A `Joint::contacts` flag is proposed to physics-api with D128 and would relax the
  joint half of the rule; the capsule half stands either way.
- `anim::drive_bones`, in `Stage::Post` after the write-back, records for an animated
  character `Commands::set` of each bone row's `Transform` at `SimPose::world` of the
  character's stepped root, its rotation normalised ("Assets" says why). The commands
  apply at the run's closing sync point and the next tick's physics sync sweeps the
  kinematic bodies there during its step: the bodies
  are where the pose was at the end of the previous tick, one step behind the root, which
  is the same lag a write in `Stage::Simulation` would have (the root moves during the
  step either way) without a `Transform` writer in the stage the game moves the root in.
  A kernel reading hit volumes from `SimPose::world` sees no lag; the bodies are for
  contacts, queries and being hit.
- `Bones::set_limp(.., true)` rewrites `Bones`, every bone row's `RigidBody` as the
  skeleton's body made dynamic and every `BoneLink` as limp, all through commands; the
  physics sync sees the body change at the next physics sync point and the joints hold the
  ragdoll together. From then on `anim::evaluate` leaves the character's `SimPose` empty,
  `anim::drive_bones` does nothing for it, `anim::report_bones` emits a `BoneMoved` from
  every limp bone row's stepped `Transform` in `Stage::Post`, and `anim::fit_ragdoll` writes
  the whole pose in skeleton order: a reported bone in root-local space against the
  character's own stepped `Transform`, and a bone no row reported (one without a body) as
  its parent-local sample from the state's clip at its phase, blended as the evaluation
  blends, composed onto its parent's fitted pose, so hands, feet and the sockets on them
  hang off the fallen limbs. What the character's root does when it is limp is the game's,
  and moving it has a cost for a local player's character: its root is claimed, a
  server-only system that moves it has no counterpart in the prediction world, and every
  frame the root moves on the server is a correction with a re-simulation, by bytes for a
  kinematic root and beyond D124's tolerance within a few ticks of a fall for a dynamic one,
  for as long as the ragdoll moves: the storm D124 rejects. By default, then, the server
  keeps a limp character's root still, so the motion lives in the pose and in presentation;
  moving the root to the hips is part of getting up, which is deferred ("Not in this crate
  yet" below). Alternatively the server releases the local player's claim while the
  character is limp, so its root follows the server's proxy rows
  (`crates/predict/README.md`, the hook row: "an entity released so follows the server's
  proxy rows"), and a server-only system may then move the root with a `Commands::set` of
  its `Transform` from the hips bone's `BoneMoved`, an event the server alone emits.
  `set_limp(.., false)` reverses all of it; the pose then sweeps the bodies back from
  wherever they lie, with no blend.
- An animated character's bone rows emit no event (`BoneLink::limp` is false), so a
  character that never ragdolls costs its bone commands alone; a character without
  `Bones` costs nothing in `Stage::Post`.
- The cost of bodies, outside the evaluation budget: each animated character with bones
  records one command per bone body per tick, which the closing sync point applies as a
  row write and the next physics sync pushes as a kinematic sweep. `tests/cost.rs`
  records it as its own figure, (c), for 200 characters with a body on each of sixteen
  bones (3,200 bodies), in two parts ("Proof for milestone 1", the budget row): with no
  physics, this crate's share (the bone commands, the report scan and their application at
  the sync point) is, on the quiet M1, 780.3 µs a tick on one worker and 641.8 µs on four,
  about 0.2 to 0.24 µs a body; over the physics test backend with its contact search off,
  2,698.2 µs and 2,611.8 µs, the difference being `physics-api`'s sync and write-back and
  the test backend's bookkeeping (`docs/results/sim-skeleton-apple-m1-2026-11-15.md`).
  Neither is Rapier's solver. On Rapier, `cost_of_bone_bodies_on_rapier` in
  `crates/app/tests/cost.rs` times the same bodies at 7,382.5 µs a tick on one worker and
  6,098.2 µs on four (`docs/results/bone-bodies-apple-m1-2026-11-15.md`). The levers are
  the number of bones with a `BoneBody` (hit volumes need few; a skeleton may give bodies to
  the head and hands alone) and whether a character has `Bones` at all; the sim pose itself
  costs none of it.
- Limited joints wait on the backend's verification item, as `physics-api` says; a
  `BoneJoint` with `limits` is authored data that the backend may refuse until then.

**Assets** (architecture section 14; `crates/asset-api/README.md`)

- Three simulation asset kinds: `anim::clip` (`Clip`), `anim::state_machine`
  (`StateMachine`) and `anim::skeleton` (`Skeleton`), each `FORMAT_VERSION` one. Their
  loaders are pure decoders of their bytes, bit-identical on every host, which is the
  promise `SimulationAsset` makes, and each validates what it decoded with the type's
  `validate` (the doc comments list the checks: among them a negative or non-finite speed
  refused, a restart transition allowed, a root track whose entry zero is not the identity
  refused, the bone collider rule, and every bone body one every physics backend accepts)
  and returns `InvalidData` otherwise. The body and pose rules are `lactose-physics-api`'s
  predicates and nothing of this crate's own (`crates/physics-api/README.md`, "Validity";
  D135): `RigidBody::validate` and `Collider::validate` on the body, `Joint::validate` on
  the joint row `Bones::spawn` writes, and `Transform::validate` on each rest, sample and
  socket pose as a row's transform; the error names the bone, then the predicate's field
  and rule (`` bone 1: `Shape::radius` is not positive ``). The field a message names is
  the row's, not the asset's: a pose's `translation` and `rotation` report as
  `Transform::translation` and `Transform::rotation`, `BoneBody::body` as `RigidBody::..`,
  `BoneBody::collider` as `Collider::..` and its shape as `Shape::..`, and a `BoneJoint`'s
  `anchor_parent`, `anchor_bone`, `axis` and `limits` as `Joint::anchor_a`,
  `Joint::anchor_b`, `Joint::axis` and `Joint::limit_min` and `Joint::limit_max`. A bone
  row's rotation is the
  product of rotations each held to the unit
  tolerance on its own, whose error grows with depth, so `Bones::spawn` and
  `anim::drive_bones` normalise it as they write the row and the backend accepts its
  `Transform` too. A clip's one dependency is its skeleton; a machine's are its states'
  clips; a skeleton has none.
- The cooked byte form, `FORMAT_VERSION` one for each kind: little-endian, every field at
  its fixed width in the order listed below with no alignment and no padding; a scalar is its
  canonical bits (`Canonical`) at the width of the build's `Scalar` (S bytes), a `Vec3`
  three of them, a `Quat` four (x, y, z, w), a pose its translation then its rotation; an
  asset reference is its `u64` ID; a `bool` is one byte, 0 or 1; an optional index is
  `0xFF` (`0xFFFF` for a state) for none; every list is a `u32` count before its elements.
  Each asset begins with a preamble of two `u32`s, the format version and S.
  - `Clip`: skeleton; `duration_ticks` and `frames` (`u32`); `looping` and `bones` (`u8`);
    the samples (poses, frame-major); the root track (translation, then yaw); the events
    (phase `u32`, key `u64`).
  - `StateMachine`: `initial` (`u16`); the states (key `u64`, clip, speed, `speed_param`
    `u8`); the transitions (`from`, `to` and `blend_ticks` `u16`, `keep_phase`,
    `entry_phase` `u32`, then the conditions, each a tag byte and its fields: 0
    `Finished`; 1 `PhaseAtLeast`, `u32`; 2 `TicksAtLeast`, `u32`; 3 `Above` and 4
    `Below`, parameter `u8` and value; 5 `Flag`, bit `u8` and `set`; 6 `Trigger`, bit
    `u8`).
  - `Skeleton`: the bones (key `u64`, parent `u8`, role `u8` in `BoneRole`'s declaration
    order from 0, rest pose, then a presence byte and the `BoneBody`) and the sockets (key
    `u64`, bone `u8`, offset pose). A `BoneBody` is the body's mass, linear and angular
    damping and gravity scale, then `body_type` (0 dynamic, 1 kinematic, 2 fixed),
    `locked_axes` and `can_sleep` as bytes; the collider's shape kind (0 sphere, 1
    capsule, 2 cuboid), half extents, radius, offset, rotation, friction, restitution,
    density and impact threshold, membership and filter `u32`, `sensor` and `events`,
    material `u16`; then a presence byte and the joint: kind (0 fixed, 1 spherical, 2
    revolute, 3 prismatic), the parent's and the bone's anchors, the axis, and a presence
    byte before the two limits. Every field of the body and the collider is written; their
    padding is not.

  A loader refuses another format version or S (`VersionMismatch`); bytes that end inside
  a field, a count the remaining bytes cannot hold (before allocating for it), bytes left
  over after the asset, a `bool` other than 0 or 1 and an unknown tag (`InvalidData`); a
  dependency list other than the set of assets the bytes name, `AssetId::NONE` left out
  (`InvalidData`); then whatever `validate` refuses. Decoding reads integers and canonical
  bits alone, so a decode is bit-identical on every host. `tools/cook` writes this form:
  RICOTTA's skeleton processor from a glTF source, and `lactose-cook`'s public functions a
  clip and a state machine from values built in code, each held to the golden bytes of
  `tests/format.rs`; no processor reads a clip or a machine from a source.
  `tests/format.rs` holds an encoder written from this statement. A clip is cooked for one
  skeleton, in that
  skeleton's bone order and count, with its samples already in character space convention
  and as the simulation scalar; a change of scalar width is a cook change, as it is for
  every simulation asset.
- A rig's machine and skeleton, and the machine's clips, are read from the region's
  exact-version table, so they are in the region's asset set (architecture section 14; the
  open item on spawned entities' assets in `docs/verification.md` applies to a character
  spawned at run time). Until the table has entered, or while an asset is missing, the
  character holds: steps 1 and 4 of the advance.
- A hot reload of any of the three enters as a new table at the input sync point, where a
  stored `AnimState` stays valid as "Phase and crossings" says.

**Prediction and replication** (architecture sections 9.4 and 15.1;
`crates/predict/README.md`; D124)

- Policies: `AnimRig` `persistent, replicated, extracted`; `AnimState` `persistent,
  replicated, extracted`; `AnimParams`, `Bones` and `BoneLink` `persistent, replicated`;
  `RootMotion` `transient`; `SimPose` `transient, extracted`. Every component a
  `[server, prediction]` system of this crate names therefore passes
  `lactose_predict::check_prediction_reads`, which `tests/consumers.rs` runs over them.
- What the server sends for a predicted character compares at full precision and by bytes
  on every field but the parameter values, which compare by canonical bits as every scalar
  does: `AnimState` is integers, so a predicted state and phase agree with the server's or
  are corrected to it, never absorbed by a tolerance. The animation phase is persistent
  state (section 15.1) and saved with the row.
- D124's rule holds for the parameters: the tolerance absorbs a dynamic root's `Transform`
  and `Velocity` and nothing else, so a parameter derived from them (a speed from
  `Velocity::linear`) would mismatch by a bit on every absorbed residual and change the rate
  by a unit, a correction every frame a contact lasts. A game stores such a value quantised
  to an integer grid, `AnimParams::quantise(value, steps_per_unit)` (sixteen steps per unit
  per second is a walk-to-run blend's resolution), or takes it from the input sample; the
  build check cannot see this, so this sentence states it. The two sides' quantised values
  agree unless a grid midpoint lies between the two quantities; for a residual far below a
  step that straddle is rare, and it is an ordinary correction of `AnimParams` when it
  happens, not one every frame.
- Bone rows are the server's alone, in every session. `Bones::spawn` and `Bones::set_limp`
  are called from server-only systems and the three `Stage::Post` systems declare
  `worlds = [server]`, so the prediction world has no bone row and runs no bone kernel, and
  predicted queries hit capsules only: a predicted hit test sees no bone, and the server's,
  which does, is authoritative. A limp local character's pose is empty in the prediction
  world, a client's presentation ragdolls it as it ragdolls a remote character, and its root
  is kept still or its claim released ("Bones and ragdolls"). A `Bones::spawn` or `set_limp`
  reaches the local player's prediction world as the server's write of `Bones`, an ordinary
  correction. The rows are not to go on the wire either: sent, they would be the derived
  state D124 forbids (a kinematic bone's `Transform` is `SimPose::world` of a root whose
  residual the tolerance absorbed, with the write-back's `Velocity` beside it), and about
  150 KB a tick per client for 200 characters' eleven bones (a quantised `Transform` and a
  full-precision `Velocity` each, computed from `lactose-net-host`'s documented sizes and
  not measured). The mechanism is `lactose-net-api`'s proposed `Unreplicated` marker
  (`persistent`, so a save keeps it and a load needs no `on_load`; not replicated, so it is
  outside the handshake's covered set), which `Bones::spawn` puts on every bone and joint
  row and whose entity reaches no client: the gather skips it, so no spawn, row, move or
  tombstone of it enters a frame, and the region relevance message leaves out the entity and
  every record naming it (`lactose-persist`'s `RegionRecords::to_relevance`, proposed with
  D128), while a save keeps them. Until that marker lands, do not use `Bones` in a networked
  session: a bone row's `Transform`, `RigidBody`, `Collider` and `BoneLink` replicate today
  like any row's. The milestone 1 spike's character has no `Bones`, and the marker, the
  gather's skip and the relevance message's are built before milestone 5's characters.
- `Bones` is replicated because `anim::evaluate`, which reads it to leave a limp
  character's pose empty, runs in the prediction world (D121). Its value is the server's
  alone, since no prediction-world system writes it; on a client it names bone rows the
  client never receives, a reference the ECS keeps as it keeps one to an entity that has not
  arrived (`crates/ecs/README.md`, "Keys"), and no client system follows it. `BoneLink`
  sits on bone rows alone, which the marker keeps off the wire.
- The transient components are rebuilt every tick from the persistent ones and the assets,
  so a rollback restores `AnimState` and `AnimParams` and re-simulates `RootMotion` and
  `SimPose`; nothing of this crate is in a snapshot but rows, and no channel exists (D126).
- A character that reaches the prediction world through the stream, with no region
  document behind it (a claimed spawn of a key that is not live, a late echo, a
  correction's re-spawn), has `RootMotion` and `SimPose` exactly when the server's
  character has them (D141). The frame states a claimed entity's unreplicated
  transient components by key (`lactose-net-api`'s `StagedFrame::transient`), and
  `lactose-predict`'s hook and corrections insert each one the row lacks, zeroed, which is
  `RootMotion::ZERO` and `SimPose::EMPTY` (`crates/predict/README.md`, "What a row built
  from the stream has"). Without the statement neither kernel of this crate runs on such a
  row, since `anim::advance` names `Mut<RootMotion>` and `anim::evaluate` `Mut<SimPose>`,
  and its `AnimState` is corrected at every frame. This crate adds neither component
  itself, and has no kernel over the rows that lack one. Whether a character has `SimPose`
  is the game's choice ("The sim skeleton": one without it is not evaluated and pays
  nothing), which a kernel could not tell from a loss; and both are hashed columns, which
  a kernel that added them would write on a server row that was spawned without them. The
  statement carries the server's choice instead. A proxy is given neither by the stream,
  since no kernel runs on one.
- The RNG is not used: nothing here draws.
- The milestone 1 netcode spike's predicted character carries the five components; its
  root motion reaches the physics sync through the game's `Transform` or `Velocity` write,
  so a mispredicted phase is corrected as a mismatch of `AnimState`, and the step that
  follows moves the capsule from the corrected pose.

**Presentation** (architecture sections 5.3 and 13)

- Extract copies `AnimRig`, `AnimState` and `SimPose` beside the root `Transform`, at the
  end of the tick, so a limp character's extracted `SimPose` is the fitted one in a server
  world and empty in a prediction world. Presentation evaluates the render pose from the
  state, its phase and its blend (`AnimState::blend`) against the render clips, which is its
  full pose evaluation. It samples a clip by `Clip::sample`'s integer rule, a frame and a
  fraction from the phase's bits, and never calls `Phase::fraction`; the phase a frame shows
  between two snapshots is `lactose-presentation`'s (`crates/presentation/README.md`, "The
  pose"). It places the sim bones and sockets by the root
  it interpolates through `SimPose::world` and `SimPose::socket`, so a weapon mesh sits
  where the simulation says the grip is and the render skeleton can be fitted to the sim
  feet and hands, or to the fallen ragdoll. A root-local pose interpolates correctly between
  two snapshots of a moving character, which a world-space pose would not.
- A remote character's transform is not in the snapshot (section 5.3): presentation samples
  it from the interpolation buffer. Its `AnimRig` and `AnimState` are in the replicated
  world's snapshot as the last staged frame left them (`crates/present-api/README.md`, "The
  snapshot"); the phase between two received states is the interpolation buffer's sample, and
  `lactose-presentation` poses the character by it (D204). No character has bone rows on
  a client ("Prediction and replication" above): a remote character's render skeleton
  follows its state, and a ragdoll on a client, a remote character's or the local player's
  limp one (whose predicted `SimPose` is empty), is presentation's blend from the last
  state, which is listed under "Not in this crate yet".

**What is logged**

- At target `anim`: a rig whose table has not entered or whose assets are missing or of the
  wrong kind (at trace, since it repeats every tick); a transition the loader should have
  refused (at debug, every advance that meets it, since only a hand-built asset bypasses
  `validate` and a shipped game never logs it; likewise an initial state past the states,
  which holds, and a speed parameter past the slots, read as one); a `Bones::spawn` on a
  character that already has bones or with a skeleton of more than `MAX_SIM_BONES` bones
  (at warn, once per call, nothing spawned). `tracing` is the one third-party crate the
  library names, allowed by its entry in `crate-tiers.toml`'s
  `[boundary_third_party.direct]`.

## Not in this crate yet

- Blend trees and one-dimensional blend spaces (walk to run by speed): a state plays one
  clip; `State::speed_param` scales its rate, and a blend space is a `State` variant when a
  game needs one.
- Layers, masks and additive clips (an upper-body swing over a walk): one state machine per
  character; a second machine on a second rig component when needed.
- Inverse kinematics for foot placement and hand grabs (architecture section 17 names them
  among what needs bone transforms): the game's, from `SimPose` and physics queries, at
  milestone 5; a sim-side IK pass that writes `SimPose` after `sets::EVALUATE` is where it
  would go.
- Getting up: a limp ragdoll blended back into a clip, and the root moved to the hips
  first. `set_limp(.., false)` cuts, and a root kept still while limp stands up where it
  fell.
- Bone rows in a networked session: `lactose-net-api`'s `Unreplicated` marker, skipped by
  that crate's gather and left out of `lactose-persist`'s region relevance message
  (proposed with D128); until it lands, `Bones` is not used in a networked session.
- Bone rows in the prediction world: a local player's predicted ragdoll and predicted hits
  on bones. They would need predicted bone rows exempt from `lactose-predict`'s
  destruction of an unechoed predicted spawn and from the full frame's unload, and a way
  for the prediction world to spawn the rows of a character that arrives with `Bones`.
  Until then a ragdoll on a client, the local player's included, is presentation's.
- A `Joint::contacts` flag in physics-api (proposed with D128), which would let jointed
  bones share groups with other colliders; the collider rule above stands until then.
- The interpolation of a remote character's phase (`lactose-presentation`, D204) and the
  visual blend of a correction (presentation, milestone 2).
- The cooker's processors for a clip and a state machine, which would read them from an
  authored source (a glTF animation, the machine's source): RICOTTA's, with `tools/cook`. The
  skeleton's processor and the clip's and the machine's encoders exist, and the clips and the
  machine cooked at milestone 3 are built in code; cooked machines from a source wait for
  `game-content` (decision 5.13 of the milestone 3 plan).
- Clip compression and streaming of clip data: milestone 3's budgets.

## Proof for milestone 1

`tests/consumers.rs`, compile-only, whose one test builds the schedule of a server, a
prediction and a client world with this crate's systems beside a game sketch (a speed
quantised from the solver's velocity and a trigger driven from a sketch input, section 6.1's
`footsteps` as the amendment writes it, an authored event, root motion applied to a
kinematic root and as a dynamic root's horizontal and yaw velocity with its vertical kept, a
`Stage::Post` reader of `Transform` with no edge against this crate, a hit test from the
stepped pose, a server-only ragdoll, presentation reading the extracted rows), the
prediction world under `check_prediction_reads`; and the unit tests of the held mark in
`src/components.rs` (an entry whose clip is missing, reported on its tick and not on the
held ticks after it; a hold after an advance and after a transition, no crossing and no
entry reported). Beside them, the tests below, each a nextest test asserting on counts,
orders, bytes and hashes and never on timing (the budget's test prints its timings and is
ignored), the SOUR test recording under every mode; `tests/common/mod.rs` is their shared
support (authored data built in code, a store that publishes it, a one-region simulation
with recording systems, the physics test backend).

| What | How |
|---|---|
| The state machine | `tests/machine.rs`: a machine with a loop, a one-shot, a `keep_phase` transition, a restart and a trigger: the transition order, one per tick, the entry tick's fields, a trigger consumed by the first advance that tries (not by the entry advance, not by a hold), `Finished` one tick after `END`, a blend's weight per tick and its end, a blend ended by a machine with fewer states; under three layouts and one and four workers, hashes equal |
| Phase | `tests/phase.rs`: `rate` for the duration and speed cases in the contract, the Q16.16 path checked against a hand-computed f32 path for durations 1 to 600; a one-shot of `d` ticks at `END` on tick `d`, `from_fraction(f, d)` crossed on tick `f`, a loop wrapping on tick `d`; `advanced` wrapping and saturating; `passed` across the wrap and at `END`; `phase_crossed` once per pass at every rate, on the entry tick at a set entry phase (an entry whose clip is missing included), not at a kept one (the walk-to-run case), never on a held tick, and again on the first advance after a hold; the ceiling's one-shot consequence for every `d` up to `2^16` and sampled marks up to it, and the one-shot a tick early at `2^16 + 1` |
| Events | `tests/events.rs`: authored events emitted once per pass in the order passed, across a wrap included, to the character's key, read by a later system; none from the outgoing clip; none at the entry phase of an entry whose clip is missing (an initial entry and a transition), with `phase_crossed` true there, and the events at that phase next on the tick an advance passes them, a cycle on |
| Root motion | `tests/root_motion.rs`: a loop's motion over one cycle equals the track's total at every rate; a quarter-circle turning clip applied tick by tick with `apply` ends where it was authored within one unit in the last place per tick applied (measured at eight-byte scalars: 11 ulps after 60 ticks, 258 after 600); a one-shot's reaches its end; a blend interpolates; `apply` and `velocity` against a hand-composed transform; a looping turn's cycle sums to the track's turn, and a track whose entry zero is turned or moved refused |
| Evaluation | `tests/evaluation.rs`: `evaluate` equals a hand-composed pose for a two-bone chain at authored phases, with and without a blend, bit for bit; `rest`; a clip for another skeleton gives `EMPTY`; a limp character's row is `EMPTY` after `sets::EVALUATE` and the fitted pose after `sets::FIT` in a server world, `EMPTY` all tick in a prediction world; the same bits under every layout and worker count |
| Bones | `tests/bones.rs`: `spawn` from a server-only system records the stated rows and the `Bones` write, placeholders resolved, the rows' keys `NetId`s with no claim, nothing on a second call on a later tick; the three `Stage::Post` systems run in a server world and not in a prediction world; `drive_bones` sweeps the kinematic bodies to the previous tick's pose, seen by the physics test backend; `set_limp` makes them dynamic, `report_bones` emits from limp rows alone, `fit_ragdoll` writes every bone, the unreported ones composed onto their fitted parents; `Skeleton::validate` refuses bodies whose memberships meet their filters, a pair with (membership 1, filter 2) and (membership 2, filter 1) included; `Skeleton::validate` refuses a body the physics backend would refuse, one case per rule of `physics-api`'s predicates (a zero or negative extent of each shape, a non-unit collider rotation, a negative mass, damping or coefficient, an unknown locked-axes bit, limits with `min` above `max`, a zero revolute or prismatic axis, a NaN), each named by the bone and the predicate's field and rule, and accepts the edges the predicates accept; a 4-bone chain whose every rest and clip rotation is 0.9e-6 off unit, which both `validate`s accept and whose composed rotations leave the tolerance, gets every bone row a body the test backend accepts, created once, and only sweeps it applies; a character without bones costs no command |
| Prediction | `tests/prediction.rs`, over the real `Predictor`: the build check over this crate's systems; a predicted character rolled back and re-simulated with the ring's inputs hashes equal to the straight run; a corrected `AnimState` re-simulates from the server's phase; a quantised speed parameter over a sweep of speeds, each against itself plus residuals of the sizes the tolerance absorbs: the count of differing quantised values is the count of grid midpoints straddled, and is a small fraction of the sweep (rarity, not agreement). D141: `a_character_claimed_from_the_stream_is_advanced_and_evaluated`, in which a delta frame's claimed spawn of a key that is not live carries the character's replicated components and a `StagedFrame::transient` statement naming `RootMotion` and `SimPose`; the row has both, zeroed, in the predicted tick, `AnimState` leaves `UNSET` and the pose evaluates from that tick and after the correction at the frame's tick, the world hashes equal to a run in which a region document placed the character and the frame claimed it, and without the statement the row has neither and `AnimState` stays `UNSET`; the join frame of this file states the two in `transient` instead of carrying them as values |
| The cooked byte form | `tests/format.rs`, with an encoder written from "Assets": each kind round trips through its loader and through `ErasedLoader`, bit for bit, at the stated byte counts; every truncation, trailing bytes, another format version or scalar width, a dependency list other than the named assets, an unknown tag, a `bool` byte other than 0 or 1, a count the bytes cannot hold, and every `validate` failure of the three kinds refused; one asset of each kind against bytes written by hand, every two neighbouring fields of one width different in at least one asset and every condition tag, a transition from any state and a limited revolute joint among them, so a mistake the encoder and the decoder share is caught (a swap of `duration_ticks` and `frames`, or of a joint's anchors, made in both fails it); a machine of 65,534 states round trips and names its first repeated key |
| SOUR | `tests/sour.rs`: 200 characters with a sixteen-bone skeleton, a looping clip with events and root motion and a machine with triggers, 300 ticks, a game sketch driving the parameters and applying the root motion; a server crowd whose every twentieth character grows bones, goes limp and recovers over the physics test backend, and a prediction crowd rolled back at tick 100 and re-simulated; hashes recorded under workers, repeat, layout and chaos modes; `lactose-anim` listed under `[harness]` |
| The budget | `tests/cost.rs`, an ignored test run by hand in release on the M1 and the x86 desktop: 200 characters without `Bones`, each a sixteen-bone skeleton and a 60-sample looping clip, half of them mid cross-fade; (a) `SimPose::evaluate` over the 200 for 1,000 ticks, median and best microseconds per tick; (b) `Simulation::step` of the world holding them against the same world whose characters lack the `SimPose` component (a character without it is never evaluated), one and four workers, the difference per tick; (c) the same 200 with `Bones` and a body on every bone against the same scene without them, the bodies' cost per tick, twice: over the physics test backend with its contact search off (quadratic in the colliders, it would time the backend; every cost test over the backend turns it off), and with no physics at all, which leaves this crate's share (the bone commands, the report scan and their application); reported outside the criterion; all with `uptime`'s load averages. The criterion is section 22's: (b) at most 0.5 ms; (a) says how much of it is the evaluation and how much the ECS's dispatch, (c) what bodies add. If (b) misses, the first levers are the row write (skip `set_if_neq`-equal bones, which a holding character has) and the sample reads (a frame index cached per state), never the bone cap. Measured on the quiet M1 (`docs/results/sim-skeleton-apple-m1-2026-11-15.md`, `bef3455`, release, load averages 1.51 2.09 3.69 before and 1.51 2.07 3.66 after), each a median or a difference of medians: (a) 160.5 µs per tick; (b) 180.8 µs per tick at one worker (229.0 with `SimPose`, 48.2 without) and 98.4 µs at four (136.0, 37.5), inside the 0.5 ms criterion, most of it the evaluation (a); (c) over the test backend, contacts off, 2,698.2 µs per tick at one worker (2,952.1 with, 254.0 without) and 2,611.8 µs at four (2,769.4, 157.6); with no physics, 780.3 µs at one worker (1,031.1, 250.8) and 641.8 µs at four (775.8, 134.0). The lane's own run, before the bone-row rotation was normalised (one run, load averages 3.81 4.45 4.42 before and 3.10 4.23 4.34 after), gave (b) 196.9 and 189.3 µs. On Rapier the bodies of (c) are `cost_of_bone_bodies_on_rapier` in `crates/app/tests/cost.rs` (`docs/results/bone-bodies-apple-m1-2026-11-15.md`, `bef3455`, load averages 1.56 2.10 3.70 before and 1.51 2.09 3.69 after): 7,382.5 µs per tick at one worker (7,622.5 with, 239.9 without) and 6,098.2 µs at four (6,277.2, 179.0). The x86 desktop: session B, in milestone 2's desktop sitting (D151) |
