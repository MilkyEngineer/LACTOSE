//! The interpolation buffer (architecture sections 5.3 and 9.3): per remote entity, the
//! received states by server tick, written by the network thread and sampled by the
//! presentation schedule each frame, about three send intervals in the past, through a
//! sequence lock per slot and a batch call that fills the caller's buffer without
//! locking. It never feeds simulation rows.
//!
//! Host-only: the sampler runs on the render side and the writer on the network thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use lactose_core::{Error, ErrorKind, Result, Tick};
use lactose_math::{Quat, Scalar, ScalarBits, Vec3};
use lactose_net_api::InterpolationSlot;

use crate::seqlock::{self, Native};

/// How many received states one slot keeps: the newest eight by tick, about 270
/// milliseconds at a 30 Hz send rate, so the sampling point three send intervals back has
/// a state on either side under jitter.
pub const STATES_PER_SLOT: usize = 8;

/// The words one state occupies: the tick and the teleport tick packed in one, then three
/// for the position and four for the rotation, each scalar as its canonical bits widened
/// to 64, then the phase and what it is of packed in one.
const STATE_WORDS: usize = 9;

/// A cyclic phase a received state carries beside its transform, and what it is a phase
/// of: for an animated entity, how far through its clip it is. This crate names no
/// component of another crate, so both words are the network thread's to fill from the
/// entity's rows, by a parameter `lactose-net` is given; an entity with nothing cyclic
/// carries [`ReceivedPhase::NONE`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct ReceivedPhase {
    /// What the phase is of, opaque here: two states blend their phases only if these are
    /// equal. For an animation, a value that changes whenever the clip does.
    pub of: u32,
    /// The phase, in 2^32 units a cycle, wrapping.
    pub phase: u32,
}

impl ReceivedPhase {
    /// No phase.
    pub const NONE: Self = Self { of: 0, phase: 0 };

    /// The phase `elapsed` of the way through `span` from `self` to `later`, both in the
    /// same unit and `elapsed` below `span`: the advance from one to the other is taken
    /// forward and as less than one cycle, in integers, so the result depends on no
    /// float. `self` if the two are not phases of the same thing: nothing blends across a
    /// change of what is playing.
    ///
    /// The limit: two states a whole cycle or more apart blend as if less than one cycle
    /// had passed, since the phase alone cannot say how many. So a cycle shorter than the
    /// gap between two states of one entity plays at a wrong rate between them, and an
    /// entity whose states arrive a second apart (a crowd under milestone 4's budget)
    /// shows any cycle of a second or less so. Presentation that needs such a cycle right
    /// advances it by its own clock and takes the received phase as a correction.
    #[must_use]
    pub const fn toward(self, later: Self, elapsed: u64, span: u64) -> Self {
        if self.of != later.of || span == 0 {
            return self;
        }
        let advance = later.phase.wrapping_sub(self.phase) as u128;
        let part = (advance * elapsed as u128 / span as u128) as u32;
        Self { of: self.of, phase: self.phase.wrapping_add(part) }
    }
}

/// One received state of one remote entity, in world space: the network thread
/// dequantises the wire position, adds the region origin and hands this to the writer.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ReceivedState {
    /// The server tick the state is from.
    pub tick: Tick,
    /// The no-interpolate flag of architecture section 5.3 as D119 defines it: the
    /// `Teleported` value of the entity's row, the last tick it was placed without a
    /// sweep, zero for never. A tick rather than a flag, so a teleport is told from its
    /// states whatever order they arrive in: the sampler never blends across it ("The
    /// sampler" in the README).
    pub teleported: Tick,
    /// The position, in world metres.
    pub position: Vec3,
    /// The rotation, a unit quaternion.
    pub rotation: Quat,
    /// The cyclic phase of the same tick, [`ReceivedPhase::NONE`] for an entity with none.
    pub phase: ReceivedPhase,
}

/// A point in server time to sample at: a tick and a fraction of the way to the next, in
/// 65536ths. The presentation schedule computes it from the client's clock, about three
/// send intervals behind the server time of the states then arriving (D204).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct PresentationTime {
    /// The tick.
    pub tick: Tick,
    /// The fraction of the way from `tick` to the next, in 65536ths.
    pub fraction: u16,
}

/// How a sample was produced.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SampleStatus {
    /// Blended between the two received states around the presentation time.
    Interpolated,
    /// The newest state, because the presentation time is at or past it (the entity's
    /// updates are late), or the oldest, because the time is before every state kept, or
    /// one of the two states around a teleport, since nothing blends across one.
    Held,
    /// The slot holds no state, or it was released and perhaps reused: the caller keeps
    /// whatever it showed last.
    Missing,
}

/// What the sampler produces for one slot.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RemoteSample {
    /// How it was produced.
    pub status: SampleStatus,
    /// The position, in world metres; `Vec3::ZERO` when missing.
    pub position: Vec3,
    /// The rotation; `Quat::IDENTITY` when missing.
    pub rotation: Quat,
    /// The phase; [`ReceivedPhase::NONE`] when missing. Blended forward between two
    /// states that are phases of the same thing ([`ReceivedPhase::toward`]); otherwise,
    /// and wherever the transform is held, the phase of the state held, or of the earlier
    /// of the two.
    pub phase: ReceivedPhase,
}

impl RemoteSample {
    /// The sample of a slot with nothing in it.
    pub const MISSING: Self = Self {
        status: SampleStatus::Missing,
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        phase: ReceivedPhase::NONE,
    };
}

/// One slot: a sequence lock over the ring of the [`STATES_PER_SLOT`] newest states, every
/// word an atomic so the lock needs no `unsafe` (`seqlock` states the orderings). Its
/// `generation` is the slot's current allocation, zero when free, and `allocate` and
/// `release` bump the sequence as `push` does.
type Slot = seqlock::Slot<Native, STATES_PER_SLOT, STATE_WORDS>;

const EMPTY_STATE: ReceivedState = ReceivedState {
    tick: Tick(0),
    teleported: Tick(0),
    position: Vec3::ZERO,
    rotation: Quat::IDENTITY,
    phase: ReceivedPhase::NONE,
};

/// A state as the slot's words: word 0's upper half is the tick, which orders the ring.
fn encode(state: &ReceivedState) -> [u64; STATE_WORDS] {
    let p = state.position;
    let r = state.rotation;
    [
        (u64::from(state.tick.0) << 32) | u64::from(state.teleported.0),
        widen(p.x.to_canonical_bits()),
        widen(p.y.to_canonical_bits()),
        widen(p.z.to_canonical_bits()),
        widen(r.x.to_canonical_bits()),
        widen(r.y.to_canonical_bits()),
        widen(r.z.to_canonical_bits()),
        widen(r.w.to_canonical_bits()),
        (u64::from(state.phase.of) << 32) | u64::from(state.phase.phase),
    ]
}

fn decode(words: &[u64; STATE_WORDS]) -> ReceivedState {
    let scalar = |word: u64| Scalar::from_canonical_bits(narrow(word));
    ReceivedState {
        tick: Tick(seqlock::tick(words)),
        teleported: Tick(words[0] as u32),
        position: Vec3::new(scalar(words[1]), scalar(words[2]), scalar(words[3])),
        rotation: Quat::new(scalar(words[4]), scalar(words[5]), scalar(words[6]), scalar(words[7])),
        phase: ReceivedPhase { of: (words[8] >> 32) as u32, phase: words[8] as u32 },
    }
}

/// A scalar's canonical bits as one word, whatever the scalar's width.
#[allow(clippy::useless_conversion, reason = "an identity under the 64-bit scalar")]
fn widen(bits: ScalarBits) -> u64 {
    u64::from(bits)
}

/// The inverse of [`widen`].
#[allow(
    clippy::useless_conversion,
    clippy::unnecessary_fallible_conversions,
    reason = "an identity under the 64-bit scalar; a word `widen` wrote always fits"
)]
fn narrow(word: u64) -> ScalarBits {
    ScalarBits::try_from(word).unwrap_or_default()
}

/// Whether `tick` is after `than` under the wrapping comparison the frames use.
const fn tick_after(tick: Tick, than: Tick) -> bool {
    seqlock::tick_after(tick.0, than.0)
}

/// The generation after `generation`, skipping zero, which marks a free slot.
const fn next_generation(generation: u32) -> u32 {
    if generation == u32::MAX { 1 } else { generation + 1 }
}

/// The buffer: a fixed number of slots, each a sequence-locked ring of received states.
/// Shared between its one [`InterpolationWriter`] and any number of
/// [`InterpolationReader`]s through an `Arc`.
pub struct InterpolationBuffer {
    slots: Box<[Slot]>,
    /// How many reads of a slot were retried, by every reader
    /// ([`InterpolationReader::retried_reads`]).
    retried: AtomicU64,
}

impl InterpolationBuffer {
    /// A buffer of `capacity` slots, split into its one writer and a reader (which clones
    /// for more). Allocates once.
    #[must_use]
    pub fn split(capacity: u32) -> (InterpolationWriter, InterpolationReader) {
        let slots = (0..capacity).map(|_| Slot::new()).collect();
        let buffer = Arc::new(Self { slots, retried: AtomicU64::new(0) });
        let writer = InterpolationWriter {
            buffer: buffer.clone(),
            free: Vec::new(),
            next_unused: 0,
            generations: vec![0; capacity as usize],
        };
        (writer, InterpolationReader { buffer })
    }

    /// How many slots the buffer has.
    #[must_use]
    pub fn capacity(&self) -> u32 {
        self.slots.len() as u32
    }
}

impl core::fmt::Debug for InterpolationBuffer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("InterpolationBuffer").field("capacity", &self.capacity()).finish()
    }
}

/// The writer side, owned by the network thread: allocates a slot when a remote entity
/// first appears (the staged spawn carries it), pushes every received state, and
/// releases the slot on the entity's tombstone. One writer per buffer; `&mut self`
/// methods, so two threads cannot write at once.
pub struct InterpolationWriter {
    buffer: Arc<InterpolationBuffer>,
    free: Vec<u32>,
    next_unused: u32,
    generations: Vec<u32>,
}

impl InterpolationWriter {
    /// Allocates a free slot: the most recently released, else the next never-used, at a
    /// new generation (never zero, wrapping past `u32::MAX` to one). The slot starts
    /// empty. Fails with `ResourceExhausted` when every slot is allocated.
    pub fn allocate(&mut self) -> Result<InterpolationSlot> {
        let index = match self.free.pop() {
            Some(index) => index,
            None if self.next_unused < self.capacity() => {
                self.next_unused += 1;
                self.next_unused - 1
            }
            None => {
                return Err(Error::new(
                    ErrorKind::ResourceExhausted,
                    "every interpolation slot is allocated",
                ));
            }
        };
        let generation = next_generation(self.generations[index as usize]);
        self.generations[index as usize] = generation;
        self.buffer.slots[index as usize].reset(generation);
        Ok(InterpolationSlot { index, generation })
    }

    /// Pushes `state` into `slot`'s ring, which keeps the [`STATES_PER_SLOT`] newest
    /// states by tick: a state older than the oldest kept is dropped, one with the tick of
    /// a kept state replaces it, so arrival order does not matter. Readers never observe
    /// a half-written ring. Fails with `NotFound` if `slot` is stale or unallocated.
    pub fn push(&mut self, slot: InterpolationSlot, state: ReceivedState) -> Result<()> {
        self.allocated(slot)?.push(encode(&state));
        Ok(())
    }

    /// Releases `slot`: it reads as missing from now on, under this generation and the
    /// next, until reallocated. Fails with `NotFound` if `slot` is stale or unallocated.
    pub fn release(&mut self, slot: InterpolationSlot) -> Result<()> {
        let held = self.allocated(slot)?;
        held.reset(0);
        self.free.push(slot.index);
        Ok(())
    }

    /// The slot `slot` names, if it is allocated at `slot`'s generation.
    fn allocated(&self, slot: InterpolationSlot) -> Result<&Slot> {
        let held = self
            .buffer
            .slots
            .get(slot.index as usize)
            .filter(|held| slot.generation != 0 && held.generation() == slot.generation);
        held.ok_or_else(|| Error::new(ErrorKind::NotFound, "a stale or unallocated slot"))
    }

    /// How many slots the buffer has.
    #[must_use]
    pub fn capacity(&self) -> u32 {
        self.buffer.capacity()
    }
}

impl core::fmt::Debug for InterpolationWriter {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("InterpolationWriter").field("capacity", &self.capacity()).finish()
    }
}

/// The reader side, the `net-host` resource of architecture section 5.3: the presentation
/// schedule holds one and samples every frame. Cloneable; any number of threads may
/// sample at once without waiting on one another, and no sample allocates. A sample of a
/// slot the writer is writing retries until the write ends: a write stores at most the
/// slot's 72 state words and its count, but a network thread preempted inside one stalls
/// the samples of that slot for as long as it is preempted.
#[derive(Clone)]
pub struct InterpolationReader {
    buffer: Arc<InterpolationBuffer>,
}

impl InterpolationReader {
    /// The state of `slot` at `at`: `Interpolated` between the two kept states around
    /// `at` (position by `Vec3::lerp`, rotation by `Quat::nlerp`, the parameter being
    /// `at`'s distance from the earlier state over the two states' tick distance);
    /// `Held` at the newest state when `at` is not before it, at the oldest when `at` is
    /// before every kept state, and around a teleport: with `later.teleported` in
    /// `(earlier.tick, later.tick]`, at `earlier` while `at` is before `later.teleported`
    /// and at `later` from then on; `Missing` when the slot holds nothing or `slot` is
    /// stale. A read that overlaps a write of the slot is retried until it does not; the
    /// call takes no lock and allocates nothing.
    #[must_use]
    pub fn sample(&self, slot: InterpolationSlot, at: PresentationTime) -> RemoteSample {
        let Some(held) = self.buffer.slots.get(slot.index as usize) else {
            return RemoteSample::MISSING;
        };
        let (snapshot, retries) = held.read_counted();
        if retries > 0 {
            // A count for measurement alone: it orders nothing.
            self.buffer.retried.fetch_add(1, Ordering::Relaxed);
        }
        if slot.generation == 0 || snapshot.generation != slot.generation || snapshot.count == 0 {
            return RemoteSample::MISSING;
        }
        let mut states = [EMPTY_STATE; STATES_PER_SLOT];
        for (state, words) in states.iter_mut().zip(&snapshot.states[..snapshot.count]) {
            *state = decode(words);
        }
        let kept = &states[..snapshot.count];
        // `at` is `at.tick + fraction`, the fraction below one, so against an integer tick
        // the comparisons are those of `at.tick`.
        let later_at = kept.iter().position(|state| tick_after(state.tick, at.tick));
        let held_at = |state: &ReceivedState| RemoteSample {
            status: SampleStatus::Held,
            position: state.position,
            rotation: state.rotation,
            phase: state.phase,
        };
        let (earlier, later) = match later_at {
            None => return held_at(&kept[kept.len() - 1]),
            Some(0) => return held_at(&kept[0]),
            Some(later) => (&kept[later - 1], &kept[later]),
        };
        let teleport = later.teleported;
        if tick_after(teleport, earlier.tick) && !tick_after(teleport, later.tick) {
            return held_at(if tick_after(teleport, at.tick) { earlier } else { later });
        }
        let elapsed = Scalar::from_u32(at.tick.0.wrapping_sub(earlier.tick.0))
            + Scalar::from_u32(u32::from(at.fraction)) / Scalar::from_u32(1 << 16);
        let span = later.tick.0.wrapping_sub(earlier.tick.0);
        let t = elapsed / Scalar::from_u32(span);
        let elapsed_units =
            (u64::from(at.tick.0.wrapping_sub(earlier.tick.0)) << 16) | u64::from(at.fraction);
        RemoteSample {
            status: SampleStatus::Interpolated,
            position: earlier.position.lerp(later.position, t),
            rotation: earlier.rotation.nlerp(later.rotation, t),
            phase: earlier.phase.toward(later.phase, elapsed_units, u64::from(span) << 16),
        }
    }

    /// [`sample`](Self::sample) for every slot of `slots` into `out[i]`, which must be at
    /// least as long; the batch call of architecture section 5.3. Allocates nothing.
    pub fn sample_batch(
        &self,
        slots: &[InterpolationSlot],
        at: PresentationTime,
        out: &mut [RemoteSample],
    ) {
        assert!(out.len() >= slots.len(), "the output is shorter than the slots");
        for (sample, &slot) in out.iter_mut().zip(slots) {
            *sample = self.sample(slot, at);
        }
    }

    /// How many slots the buffer has.
    #[must_use]
    pub fn capacity(&self) -> u32 {
        self.buffer.capacity()
    }

    /// How many reads of a slot, by any of the buffer's readers since the buffer was split,
    /// were retried because a write of the slot overlapped them, each counted once however
    /// long it waited: a count for measurement (`remote-upload-5k`'s retry rate), kept with
    /// no ordering and added to only by a retried read, so a read no write overlaps costs
    /// nothing more.
    #[must_use]
    pub fn retried_reads(&self) -> u64 {
        self.buffer.retried.load(Ordering::Relaxed)
    }

    /// The bytes the buffer's slots occupy: its footprint, for measurement
    /// (`remote-upload-5k`).
    #[must_use]
    pub fn bytes(&self) -> usize {
        core::mem::size_of_val(&*self.buffer.slots)
    }
}

impl core::fmt::Debug for InterpolationReader {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("InterpolationReader").field("capacity", &self.capacity()).finish()
    }
}
