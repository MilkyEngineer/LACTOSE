//! The submit: every check of the contract's "Every backend" column a submit can be
//! refused by, under one hold of the records with the queue's lock taken; the submit
//! stamped in the same hold; then its command buffers chained and committed, under the
//! queue's lock, in the order the stamps give.
//!
//! A submit's command buffers are its head, made before the checks, and each encoder's
//! that recorded a command. The command buffers of one queue may run at once (the native
//! Metal spike), so the chain is made of events:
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
use std::sync::Arc;

use lactose_core::Result;
use lactose_rhi_api::{QueueRole, Rule, Submit, TimelinePoint};
use objc2::rc::Retained;
use objc2_metal::MTLCommandBuffer;

use crate::device::{Shared, TimelineObj, alive, lost};
use crate::encoder::{CommandBuffer, MetalEncoder};
use crate::lock;
use crate::raw::{Committed, as_event, retain};
use crate::records::{Records, stale};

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

/// Submits to the queue that serves `role`.
pub(crate) fn submit(shared: &Shared, role: QueueRole, submit: Submit<'_>) -> Result<()> {
    if role == QueueRole::Present {
        alive(&shared.records())?;
        return Err(Rule::PresentQueue
            .refuse("a submit to the present role, which is reached through the swapchain alone"));
    }
    let mut submit = submit;
    let queue = shared.queue_of(role);
    let _queue = lock(&shared.queues[queue]);
    // Made before the checks, so that nothing after the stamp can fail: a refused submit
    // releases it uncommitted.
    let head = shared.command_buffer(queue)?;
    let read = shared.read_queues();
    let points: Vec<_> = submit
        .waits
        .iter()
        .chain(submit.signals)
        .filter_map(|point| shared.read_timeline(point.timeline))
        .collect();
    let (seq, waits, signals) = {
        let mut records = shared.records();
        alive(&records)?;
        records.fold(&read, &points);
        check(shared, &records, role, &submit)?;
        records.check_points(queue, submit.waits, submit.signals)?;
        let waits = events(shared, submit.waits)?;
        let signals = events(shared, submit.signals)?;
        let seq = records.stamp(queue, submit.waits, submit.signals);
        commit(&mut records, queue, seq, &mut submit);
        (seq, waits, signals)
    };
    for (object, value) in &waits {
        head.encodeWaitForEvent_value(as_event(&object.event), *value);
    }
    // The encoders that recorded a command, in the submit's order, each with its command
    // encoder ended: their command buffers are the submit's after the head.
    let mut chain: Vec<(Retained<CommandBuffer>, &MetalEncoder)> = Vec::new();
    for encoder in submit.encoders.iter_mut() {
        let any: &mut dyn Any = &mut **encoder;
        let Some(encoder) = any.downcast_mut::<MetalEncoder>() else { continue };
        encoder.close();
        if let Some(buffer) = &encoder.command_buffer {
            let buffer = retain(buffer);
            head.encodeSignalEvent_value(&encoder.gate, encoder.generation);
            chain.push((buffer, &*encoder));
        }
    }
    let own = as_event(&shared.events[queue]);
    let last = chain.last().map_or(&*head, |(buffer, _)| &**buffer);
    for (at, (buffer, encoder)) in chain.iter().enumerate() {
        if let Some((_, before)) = at.checked_sub(1).map(|before| &chain[before]) {
            buffer.encodeWaitForEvent_value(&before.gate, before.generation + 1);
        }
        if at + 1 < chain.len() {
            buffer.encodeSignalEvent_value(&encoder.gate, encoder.generation + 1);
        }
    }
    last.encodeWaitForEvent_value(own, seq - 1);
    last.encodeSignalEvent_value(own, seq);
    for (object, value) in &signals {
        last.encodeSignalEvent_value(as_event(&object.event), *value);
    }
    // Committed in the stamps' order under the queue's lock: Metal's hazard tracking and the
    // blocks' fences follow the order of commits on a queue.
    let mut committed = Vec::with_capacity(chain.len() + 1);
    head.commit();
    committed.push(Committed(retain(&head)));
    for (buffer, _) in &chain {
        buffer.commit();
        committed.push(Committed(retain(buffer)));
    }
    drop(chain);
    drop(waits);
    drop(signals);
    shared.keep(queue, seq, committed);
    let mut records = shared.records();
    records.received(queue, seq, false);
    if records.lost {
        return Err(lost());
    }
    Ok(())
}
