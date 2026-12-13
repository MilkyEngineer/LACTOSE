//! The submit: every check of the contract's "Every backend" column a submit can be
//! refused by, under one hold of the records with the queue's lock taken; the submit
//! stamped in the same hold; then its command buffers chained and committed, under the
//! queue's lock, in the order the stamps give.
//!
//! A submit's command buffers are its head, made and counted before the queue's lock, so that
//! a queue holding as many command buffers as its bound refuses the submit and never blocks
//! in Metal (`Shared::command_buffer`), and each encoder's that recorded a command. The
//! command buffers of one queue may run at once (the native Metal spike), so the chain is
//! made of events:
//!
//! - the head waits for the submit's points, then signals each encoder's gate, which its
//!   command buffer's first command waits for;
//! - each encoder's command buffer, after its commands, waits for the one before it to end
//!   (that one's gate, signalled one past its generation as it ends), then signals its own;
//! - the last waits for the queue's event to reach the stamp before this one, then signals it
//!   to this stamp, then the submit's points.
//!
//! The queue's event therefore reaches a stamp once every command buffer of that submit and
//! of every submit before it on the queue has ended. A submit with no command recorded is its
//! head alone, which waits and signals in that order.

use core::any::Any;
use std::sync::{Arc, MutexGuard};

use lactose_core::Result;
use lactose_rhi_api::{QueueRole, Rule, Submit, TimelinePoint};
use objc2::rc::Retained;
use objc2_metal::MTLCommandBuffer;

use crate::device::{Flight, Shared, TimelineObj, alive, lost};
use crate::encoder::{CommandBuffer, MetalEncoder};
use crate::lock;
use crate::raw::{Committed, Mtl, as_event, retain};
use crate::records::{Records, Release, stale};

/// The encoders of `submit` as Metal's, `None` for one of another backend.
fn encoders<'a>(submit: &'a Submit<'_>) -> impl Iterator<Item = Option<&'a MetalEncoder>> {
    submit.encoders.iter().map(|encoder| {
        let any: &dyn Any = &**encoder;
        any.downcast_ref::<MetalEncoder>()
    })
}

/// Checks every encoder of a submit to `role` against the records.
fn check(shared: &Shared, records: &Records, role: QueueRole, submit: &Submit<'_>) -> Result<()> {
    for encoder in encoders(submit) {
        let Some(encoder) = encoder else {
            return Err(Rule::Encoding.refuse("an encoder of another backend"));
        };
        if !core::ptr::eq(Arc::as_ptr(&encoder.shared), shared) {
            return Err(Rule::Encoding.refuse("an encoder of another device"));
        }
        if encoder.role != role {
            return Err(Rule::Encoding.refuse(format!(
                "an encoder of the {:?} role in a submit to {role:?}",
                encoder.role
            )));
        }
        if encoder.submitted.is_some() {
            return Err(Rule::Encoding.refuse("an encoder submitted again with no reset"));
        }
        if let Some(error) = &encoder.failure {
            return Err(lactose_core::Error::new(error.kind(), error.message().to_owned()));
        }
        if let Some((rule, detail)) = &encoder.breach {
            return Err(rule.refuse(detail.clone()));
        }
        if encoder.open() {
            return Err(Rule::Encoding.refuse("an encoder with a pass left open"));
        }
        let stale_handle = encoder.buffers.keys().any(|h| records.buffers.get(*h).is_none())
            || encoder.images.keys().any(|h| records.images.get(*h).is_none())
            || encoder.graphics.keys().any(|h| records.graphics.get(*h).is_none())
            || encoder.compute.keys().any(|h| records.compute.get(*h).is_none());
        if stale_handle {
            return Err(Rule::Destroyed.refuse("a handle destroyed after it was recorded"));
        }
        let drawable =
            encoder.images.keys().any(|h| records.images.get(*h).is_some_and(|rec| rec.swapchain));
        if drawable && role != QueueRole::Present {
            return Err(
                Rule::PresentQueue.refuse("a swapchain image on an encoder of another role")
            );
        }
        for &(slot, image) in &encoder.slots {
            records.check_slot(slot.0 as usize, image)?;
        }
        for (handle, (_, touch)) in &encoder.buffers {
            let host = records.buffers.get(*handle).is_some_and(|rec| !rec.host.is_empty());
            if touch.written && host {
                return Err(
                    Rule::HostOverlap.refuse("a submit that writes a buffer during a host access")
                );
            }
        }
    }
    Ok(())
}

/// Stamps what a checked submit's encoders name with `seq` on `queue`, and marks the
/// encoders taken.
fn commit(records: &mut Records, queue: usize, seq: u64, submit: &mut Submit<'_>) {
    for encoder in submit.encoders.iter_mut() {
        let any: &mut dyn Any = &mut **encoder;
        let Some(encoder) = any.downcast_mut::<MetalEncoder>() else { continue };
        for (handle, (_, touch)) in &encoder.buffers {
            if let Some(rec) = records.buffers.get_mut(*handle) {
                rec.stamps[queue] = seq;
                if touch.written {
                    rec.writers[queue] = seq;
                }
                if touch.written || touch.changed {
                    rec.changed[queue] = seq;
                }
            }
        }
        for handle in encoder.images.keys() {
            if let Some(rec) = records.images.get_mut(*handle) {
                rec.stamps[queue] = seq;
            }
        }
        for handle in encoder.graphics.keys() {
            if let Some(rec) = records.graphics.get_mut(*handle) {
                rec.stamps[queue] = seq;
            }
        }
        for handle in encoder.compute.keys() {
            if let Some(rec) = records.compute.get_mut(*handle) {
                rec.stamps[queue] = seq;
            }
        }
        for (slot, _) in &encoder.slots {
            records.slots[slot.0 as usize].stamps[queue] = seq;
        }
        encoder.submitted = Some((queue, seq));
    }
}

/// The events of a submit's points, kept alive through the encoding of the commands that
/// name them.
fn events(shared: &Shared, points: &[TimelinePoint]) -> Result<Vec<(Arc<TimelineObj>, u64)>> {
    points
        .iter()
        .map(|point| {
            let object =
                shared.timelines.resolve(point.timeline).ok_or_else(|| stale("a timeline"))?;
            Ok((object, point.value))
        })
        .collect()
}

/// A submit's head, counted among its queue's command buffers: given back where the submit
/// is refused and the head released uncommitted.
struct Head<'a> {
    shared: &'a Shared,
    queue: usize,
    buffer: Option<Retained<CommandBuffer>>,
}

impl Head<'_> {
    fn buffer(&self) -> &CommandBuffer {
        self.buffer.as_deref().expect("a head is taken once, at its commit")
    }
}

impl Drop for Head<'_> {
    fn drop(&mut self) {
        if self.buffer.take().is_some() {
            self.shared.give_back(self.queue, 1);
        }
    }
}

/// A submit checked and stamped in its hold, holding its queue's lock, which its commits are
/// made under: what [`send`] chains and commits.
pub(crate) struct Staged<'a> {
    shared: &'a Shared,
    queue: usize,
    seq: u64,
    waits: Vec<(Arc<TimelineObj>, u64)>,
    signals: Vec<(Arc<TimelineObj>, u64)>,
    head: Head<'a>,
    _queue: MutexGuard<'a, ()>,
}

impl Staged<'_> {
    /// The submit's stamp on its queue.
    pub(crate) const fn seq(&self) -> u64 {
        self.seq
    }
}

/// What [`stage`] made of a submit.
pub(crate) enum Staging<'a> {
    Staged(Staged<'a>),
    /// A present's walk left this point undecided: nothing is stamped, and the queue's lock is
    /// given up with the staging.
    Undecided(TimelinePoint),
}

/// Submits to the queue that serves `role`. In a pool of its own: nothing Metal returns
/// autoreleased outlives the call (`SAFETY.md`, "Autorelease").
pub(crate) fn submit(shared: &Shared, role: QueueRole, submit: Submit<'_>) -> Result<()> {
    objc2::rc::autoreleasepool(|_| {
        if role == QueueRole::Present {
            alive(&shared.records())?;
            return Err(Rule::PresentQueue.refuse(
                "a submit to the present role, which is reached through the swapchain alone",
            ));
        }
        let mut submit = submit;
        match stage(shared, role, &mut submit, false)? {
            Staging::Staged(staged) => send(staged, &mut submit, |_| {}),
            Staging::Undecided(_) => unreachable!("a submit with no walk is never undecided"),
        }
    })
}

/// Checks a submit to the queue that serves `role`, stamps it and what its encoders name, and
/// marks the encoders taken, in one hold of the records under the queue's lock, which the
/// staging keeps. With `walk`, a present's, it stamps only once the records' walk finds the
/// submit released (`Records::release`), and otherwise gives up the queue's lock with the
/// point the walk could not decide. Called in the caller's pool.
pub(crate) fn stage<'a>(
    shared: &'a Shared,
    role: QueueRole,
    submit: &mut Submit<'_>,
    walk: bool,
) -> Result<Staging<'a>> {
    let queue = shared.queue_of(role);
    // Read before the head is counted: a read gives back the queue's ended command buffers.
    let read = shared.read_queues();
    alive(&shared.records())?;
    // Made and counted before the queue's lock and the checks: past the queue's bound it is
    // refused here, so that no submit blocks in Metal, under the lock least of all; and
    // nothing after the stamp can fail. A refused submit releases it uncommitted.
    let head = Head { shared, queue, buffer: Some(shared.command_buffer(queue)?) };
    let held = lock(&shared.queues[queue]);
    let points: Vec<_> = submit
        .waits
        .iter()
        .chain(submit.signals)
        .filter_map(|point| shared.read_timeline(point.timeline))
        .collect();
    let mut records = shared.records();
    alive(&records)?;
    records.fold(&read, &points);
    check(shared, &records, role, submit)?;
    records.check_points(queue, submit.waits, submit.signals)?;
    if walk && let Release::Undecided(point) = records.release(queue, submit.waits)? {
        return Ok(Staging::Undecided(point));
    }
    let waits = events(shared, submit.waits)?;
    let signals = events(shared, submit.signals)?;
    let seq = records.stamp(queue, submit.waits, submit.signals);
    commit(&mut records, queue, seq, submit);
    drop(records);
    Ok(Staging::Staged(Staged { shared, queue, seq, waits, signals, head, _queue: held }))
}

/// Chains a staged submit's command buffers and commits them, under its queue's lock, after
/// `last` has encoded on its last command buffer: a present's `presentDrawable:`, which
/// Metal takes before the commit alone. Keeps the command buffers and receives the stamp in
/// one hold after the commits.
pub(crate) fn send(
    staged: Staged<'_>,
    submit: &mut Submit<'_>,
    last: impl FnOnce(&CommandBuffer),
) -> Result<()> {
    let Staged { shared, queue, seq, waits, signals, mut head, _queue } = staged;
    for (object, value) in &waits {
        head.buffer().encodeWaitForEvent_value(as_event(&object.event), *value);
    }
    // The encoders that recorded a command, in the submit's order, each with its command
    // encoder ended and its command buffer taken: their command buffers are the submit's
    // after the head, and their counts the submit's.
    let mut chain: Vec<(Retained<CommandBuffer>, &MetalEncoder)> = Vec::new();
    let mut reached: Vec<Arc<dyn Any + Send + Sync>> = Vec::new();
    let mut gates = Vec::new();
    for encoder in submit.encoders.iter_mut() {
        let any: &mut dyn Any = &mut **encoder;
        let Some(encoder) = any.downcast_mut::<MetalEncoder>() else { continue };
        encoder.close();
        reached.extend(encoder.reached());
        gates.push(Mtl::new(retain(&encoder.gate)));
        if let Some(buffer) = encoder.command_buffer.take() {
            head.buffer().encodeSignalEvent_value(&encoder.gate, encoder.generation);
            chain.push((retain(&buffer), &*encoder));
        }
    }
    let own = as_event(&shared.events[queue]);
    let ending = chain.last().map_or(head.buffer(), |(buffer, _)| &**buffer);
    for (at, (buffer, encoder)) in chain.iter().enumerate() {
        if let Some((_, before)) = at.checked_sub(1).map(|before| &chain[before]) {
            buffer.encodeWaitForEvent_value(&before.gate, before.generation + 1);
        }
        if at + 1 < chain.len() {
            buffer.encodeSignalEvent_value(&encoder.gate, encoder.generation + 1);
        }
    }
    ending.encodeWaitForEvent_value(own, seq - 1);
    ending.encodeSignalEvent_value(own, seq);
    for (object, value) in &signals {
        ending.encodeSignalEvent_value(as_event(&object.event), *value);
    }
    last(ending);
    for (object, _) in waits.into_iter().chain(signals) {
        reached.push(object);
    }
    // Committed in the stamps' order under the queue's lock: Metal's hazard tracking and the
    // blocks' fences follow the order of commits on a queue.
    let head = head.buffer.take().expect("a head is taken once, at its commit");
    let mut buffers = Vec::with_capacity(chain.len() + 1);
    head.commit();
    buffers.push(Committed(head));
    for (buffer, _) in chain {
        buffer.commit();
        buffers.push(Committed(buffer));
    }
    let mut records = shared.records();
    let signals = submit.signals.to_vec();
    Shared::keep(&mut records, queue, Flight { seq, signals, buffers, reached, gates });
    records.received(queue, seq, false);
    if records.lost {
        return Err(lost());
    }
    Ok(())
}
