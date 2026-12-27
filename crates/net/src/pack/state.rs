//! One connection's state datagrams: what is due of which entity, in what order it is
//! served, and the header.

use std::cmp::Reverse;
use std::collections::{BTreeMap, VecDeque};
use std::time::Instant;

use lactose_core::{StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_net_host::ClientInterest;
use lactose_net_host::packet::{
    AckField, EntityHandle, PacketRecord, PacketRing, PacketSequence, TickHeader,
};
use lactose_net_host::transport::MAX_DATAGRAM_BYTES;
use lactose_net_host::wire::{
    MAX_ENTITIES_PER_CLIENT, STATE_FIXED_BYTES_MAX, SUBSTITUTED_WINDOW_TICKS,
};

use super::client::{Client, interval};
use super::distance::Distance;
use super::entries::Draft;
use super::mirror::MirrorEntity;
use super::{PackerConfig, Shared, tick_after};
use crate::wire::StateDatagram;

/// What an entity that is due and not sent gains for each gathered frame it waits. An
/// entity that is always due, as a claimed one is, is sent in every datagram until others
/// have waited so much longer that they have gained more; so none waits for ever, however
/// small the budget.
mod weight {
    /// An entity the client's player has claimed, which prediction corrects by.
    pub(super) const CLAIMED: u32 = 64;
    /// An entity that ended or left: its handle and its slot are held until it is told.
    pub(super) const TOMBSTONE: u32 = 16;
    /// An unclaimed one within eight metres of the player's own, and within thirty-two.
    pub(super) const CLOSE: u32 = 128;
    pub(super) const AROUND: u32 = 12;
    /// Of any other, by the distance of its region from the player's own.
    pub(super) const NEAR: [u32; 2] = [4, 2];
    pub(super) const FAR: u32 = 1;
}

/// The most entities a client is named and owed the end of, together, before it is cut a full
/// frame, which owes none. Every datagram walks and sorts them all, so one for a client that
/// acknowledges nothing would cost what the server ever destroyed.
const MAX_NAMED_AND_OWED: usize = 2 * MAX_ENTITIES_PER_CLIENT;

/// What a state datagram that left is remembered by.
struct Sent {
    sequence: PacketSequence,
    tick: Tick,
    /// The substituted ticks it named, until it is acknowledged.
    named: Vec<Tick>,
}

/// See the module's text.
#[derive(Default)]
pub(super) struct Stream {
    /// The sequence of the next datagram.
    next: PacketSequence,
    /// The latest datagrams, whose sequences are consecutive.
    sent: VecDeque<Sent>,
    /// The latest acknowledgement of them.
    acked: Option<AckField>,
    /// The input datagrams received, and when the newest of them arrived.
    heard: Option<AckField>,
    heard_at: Option<Instant>,
    /// The newest tick a sample was applied at.
    applied: Option<Tick>,
    margin: i8,
    /// The ticks a substitute was applied at that no acknowledged datagram has named and
    /// that are not past the window, in the order they were applied.
    owed: Vec<Tick>,
    /// The tick of the last full frame's cut.
    cut: Tick,
    /// The count of gathered frames the last datagram, or the last cut, was made at.
    made_at: u64,
    /// The earliest instant the next datagram may leave at.
    due: Option<Instant>,
}

impl Stream {
    /// What the input queue gave at a tick.
    pub(super) fn applied(&mut self, tick: Tick, substituted: bool, margin: i8) {
        self.margin = margin;
        if substituted {
            if !self.owed.contains(&tick) {
                self.owed.push(tick);
            }
        } else if self.applied.is_none_or(|applied| tick_after(tick, applied)) {
            self.applied = Some(tick);
        }
    }

    /// An input datagram arrived.
    pub(super) fn heard(&mut self, sequence: PacketSequence, at: Instant) {
        if self.heard.is_none_or(|heard| sequence.after(heard.latest)) {
            self.heard_at = Some(at);
        }
        self.heard = Some(AckField::received(self.heard, sequence));
    }

    /// The datagrams of `ack` are staged. `false`, changing nothing, for one that begins at
    /// a datagram never sent.
    pub(super) fn acknowledged(&mut self, ack: AckField) -> bool {
        if !self.next.after(ack.latest) {
            return false;
        }
        match &mut self.acked {
            Some(acked) if acked.latest == ack.latest => acked.bits |= ack.bits,
            Some(acked) if !ack.latest.after(acked.latest) => {}
            acked => *acked = Some(ack),
        }
        for sent in &mut self.sent {
            if ack.covers(sent.sequence) {
                for tick in std::mem::take(&mut sent.named) {
                    self.owed.retain(|&owed| owed != tick);
                }
            }
        }
        true
    }

    /// The tick of a datagram that may still be staged: `None` for one that is lost, which
    /// any is once a later one was staged and it was not, since a client stages none whose
    /// tick is not after the newest it has.
    fn flying(&self, sequence: PacketSequence) -> Option<Tick> {
        if let Some(acked) = self.acked
            && acked.latest.after(sequence)
            && !acked.covers(sequence)
        {
            return None;
        }
        let first = self.sent.front()?.sequence;
        let at = usize::from(sequence.0.wrapping_sub(first.0));
        self.sent.get(at).map(|sent| sent.tick)
    }

    /// A gathered frame of `tick` came: a tick no datagram may name again is dropped.
    pub(super) fn gathered(&mut self, tick: Tick) {
        self.owed.retain(|&owed| tick_after(owed, tick) || in_window(owed, tick));
    }

    /// A full frame was cut at `tick`, the `frames`th gathered frame's: a datagram of that
    /// tick would never be staged.
    pub(super) fn cut(&mut self, tick: Tick, frames: u64) {
        self.cut = tick;
        self.made_at = frames;
    }

    /// Whether the connection was sent something of the `frames`th gathered frame, the one
    /// given last: a datagram, or a full frame cut at it.
    pub(super) fn has_told(&self, frames: u64) -> bool {
        self.made_at == frames
    }

    /// The tick a datagram or a full frame states as the newest a sample was applied at.
    pub(super) fn applied_input(&self) -> Tick {
        self.applied.unwrap_or(self.cut)
    }

    /// The datagram for `tick` at `now`, with no entry.
    fn datagram(&self, tick: Tick, epoch: u8, now: Instant) -> StateDatagram {
        let held = self.heard_at.map(|at| now.saturating_duration_since(at).as_millis());
        let mut substituted: Vec<Tick> =
            self.owed.iter().copied().filter(|&owed| in_window(owed, tick)).collect();
        substituted.sort_unstable_by_key(|owed| Reverse(tick.0.wrapping_sub(owed.0)));
        StateDatagram {
            header: TickHeader { sequence: self.next, tick, ack: self.heard },
            epoch,
            applied_input: self.applied_input(),
            margin: self.margin,
            held: held.map_or(0, |held| u8::try_from(held).unwrap_or(u8::MAX)),
            substituted,
            spawns: Vec::new(),
            moves: Vec::new(),
            removals: Vec::new(),
            rows: Vec::new(),
            tombstones: Vec::new(),
            key_tombstones: Vec::new(),
            statements: Vec::new(),
        }
    }

    fn sent(&mut self, tick: Tick, named: Vec<Tick>) {
        self.sent.push_back(Sent { sequence: self.next, tick, named });
        if self.sent.len() > PacketRing::DEFAULT_CAPACITY {
            self.sent.pop_front();
        }
        self.next = self.next.next();
    }
}

/// Whether a datagram of `tick` can name `owed`: it is not after it, and less than the
/// window before it.
fn in_window(owed: Tick, tick: Tick) -> bool {
    (tick.0.wrapping_sub(owed.0) as usize) < SUBSTITUTED_WINDOW_TICKS
}

/// What a state datagram has for its entries, its head taken at its longest.
pub(super) fn room(config: &PackerConfig) -> usize {
    let bytes = (config.budget.bytes_per_packet as usize).min(MAX_DATAGRAM_BYTES);
    bytes.saturating_sub(STATE_FIXED_BYTES_MAX)
}

/// One entity that is due.
struct Due {
    priority: u32,
    key: StableKey,
    handle: EntityHandle,
    /// `None` for one that ended or left.
    distance: Option<Distance>,
}

impl Client {
    /// Whether a state datagram is to be made for the connection: a frame was gathered
    /// since the last, and the client has or is being sent the handles it would name.
    fn has_state(&self, shared: &Shared) -> bool {
        self.frames.is_cut()
            && !self.frames.is_stale()
            && !self.frames.is_asked()
            && shared.frames > self.stream.made_at
            && shared.mirror.tick.is_some()
    }

    /// When the next state datagram leaves, `now` or later, if one is to be made.
    pub(super) fn state_due(&self, shared: &Shared, now: Instant) -> Option<Instant> {
        self.has_state(shared).then(|| self.stream.due.map_or(now, |due| due.max(now)))
    }

    /// The connection's state datagram, if one is due at `now`.
    pub(super) fn state(&mut self, shared: &mut Shared, now: Instant) -> Option<Vec<u8>> {
        if self.state_due(shared, now)? > now {
            return None;
        }
        let tick = shared.mirror.tick?;
        let interval = interval(shared.config.budget.packets_per_second);
        // On the grid of the one before, unless the caller is a whole interval late.
        let next = self.stream.due.unwrap_or(now) + interval;
        self.stream.due = Some(if next > now { next } else { now + interval });

        self.name_waiting(shared);
        let elapsed = u32::try_from(shared.frames - self.stream.made_at).unwrap_or(u32::MAX);
        self.stream.made_at = shared.frames;
        let (due, close) = self.due(shared, elapsed);
        if self.interest.entities.len() > MAX_NAMED_AND_OWED {
            // As if it had asked: under the same spacing, and for a place like any other.
            self.frames.request(shared);
        }

        let datagram = self.stream.datagram(tick, self.interest.epoch, now);
        let named = datagram.substituted.clone();
        let mut record =
            PacketRecord { sequence: self.stream.next, tick, ..PacketRecord::default() };
        let mut draft = Draft::new(&shared.config, datagram);
        for Due { key, handle, distance, .. } in due {
            if draft.is_full() {
                break;
            }
            let entity = &self.interest.entities[&key];
            if let Some(tombstone) = entity.tombstone {
                if draft.tombstone(key, handle, entity.tombstone_by_key(), tombstone) {
                    record.tombstones.push((handle, tombstone));
                }
            } else if let Some(mirrored) = shared.mirror.get(key)
                && draft.entity(key, handle, mirrored, entity.claimed, entity.acked)
            {
                record.entities.push((handle, tick));
                if let Some(distance) = distance {
                    let counters = &mut shared.counters;
                    self.last_sends.sent(counters, key, tick, distance, close);
                }
            }
        }
        let mut bytes = Vec::with_capacity(MAX_DATAGRAM_BYTES);
        draft.encode(&mut bytes);
        self.interest.sent(record);
        self.stream.sent(tick, named);
        shared.counters.datagrams += 1;
        Some(bytes)
    }

    /// Enters what is held unnamed, in ascending key order, as handles come free and as it
    /// fits, and counts what stays.
    fn name_waiting(&mut self, shared: &mut Shared) {
        let waiting: Vec<StableKey> = self.interest.unnamed.iter().copied().collect();
        for key in waiting {
            let Some(entity) = shared.mirror.get(key) else { continue };
            let regions = &self.interest.regions;
            if !regions.is_open(entity.region) || regions.withholds(key) {
                continue;
            }
            if entity.nameable() {
                self.name(&shared.mirror, key);
                shared.counters.over_cap += u64::from(self.interest.unnamed.contains(&key));
            } else {
                shared.counters.oversize += u64::from(!entity.fits);
            }
        }
    }

    /// The entities something is due of, the longest owed first and in ascending key order
    /// among equals, each having gained what `elapsed` more frames give it; and how many
    /// unclaimed ones stand within eight metres of the player's own, due or not.
    fn due(&mut self, shared: &Shared, elapsed: u32) -> (Vec<Due>, usize) {
        let near = self.nearness(shared);
        let mut close = 0;
        let ClientInterest { entities, regions, .. } = &mut self.interest;
        let mut due = Vec::new();
        for (&key, entity) in entities.iter_mut() {
            if entity.tombstone.is_some() {
                self.last_sends.forget(key);
            }
            if regions.withholds(key) {
                continue;
            }
            let flying = entity.in_flight.and_then(|sequence| self.stream.flying(sequence));
            let (weight, distance) = if entity.tombstone.is_some() {
                if flying.is_some() {
                    continue;
                }
                (weight::TOMBSTONE, None)
            } else {
                let Some(mirrored) = shared.mirror.get(key) else { continue };
                let distance = if entity.claimed {
                    Distance::Claimed
                } else {
                    let at = || mirrored.translation(&shared.config.schema);
                    Distance::between(self.own_at, self.own_at.and_then(|_| at()))
                };
                close += usize::from(distance == Distance::Close);
                let weight = match distance {
                    Distance::Claimed => weight::CLAIMED,
                    _ if !owes(mirrored, entity.acked, flying) => continue,
                    Distance::Close => weight::CLOSE,
                    Distance::Around => weight::AROUND,
                    Distance::Rest => near.get(&mirrored.region).copied().unwrap_or(weight::FAR),
                };
                (weight, Some(distance))
            };
            entity.priority.accumulate(weight.saturating_mul(elapsed));
            due.push(Due { priority: entity.priority.0, key, handle: entity.handle, distance });
        }
        due.sort_unstable_by_key(|due| (Reverse(due.priority), due.key));
        (due, close)
    }

    /// The weight of an entity by its region, for the regions of the interest.
    fn nearness(&self, shared: &Shared) -> BTreeMap<RegionId, u32> {
        let atlas = &shared.config.atlas;
        let home = self.home.and_then(|home| atlas.cell(home));
        let weight = |region| {
            let distance = home.zip(atlas.cell(region)).map(|(home, cell)| cell.distance(home));
            let near = distance.and_then(|distance| weight::NEAR.get(distance as usize));
            near.copied().unwrap_or(weight::FAR)
        };
        self.interest.regions.iter().map(|(region, _)| (region, weight(region))).collect()
    }
}

/// Whether an unclaimed entity has changed, in what an update tells of it, since the tick the
/// client acknowledged, or nothing of it is acknowledged, and no datagram on its way says so.
fn owes(entity: &MirrorEntity, acked: Option<Tick>, flying: Option<Tick>) -> bool {
    let after = |tick: Option<Tick>| tick.is_none_or(|tick| tick_after(entity.told, tick));
    after(acked) && after(flying)
}
