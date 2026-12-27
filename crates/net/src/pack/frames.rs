//! A connection's full frames: when it wants one, the place in the join budget it holds
//! while one is made and on its way, the cut, the documents, and what a frame that cannot
//! be queued as it was cut becomes.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_core::{StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_net_api::RegionRelevance;
use lactose_net_host::message::{EndReason, JoinAccepted, MessageSequence};
use lactose_net_host::wire::{FRAGMENT_PAYLOAD_BYTES, UNREPORTED_STALL_SECONDS};
use lactose_sim::TimeScale;

use super::client::{Client, Held, HeldBack};
use super::{
    CUT_RETRY_TICKS, CutId, MAX_FULL_FRAME_RECUTS, PackerOutput, RESYNC_SPACING_TICKS, Shared,
    entries, tick_after,
};
use crate::wire::{FullFrame, ServerMessage};

/// How long a place is held without progress.
const STALL: Duration = Duration::from_secs(UNREPORTED_STALL_SECONDS);

/// A full frame a connection wants and has no place for.
struct Want {
    /// Whether a `ResyncRequest` made the connection want it, and no gather since.
    asked: bool,
    /// Its place in the order of asking, once it asks: a request that comes too soon, and
    /// one whose region the server did not have, ask later.
    order: Option<u64>,
    /// The count of gathered frames from which it asks.
    from: u64,
}

/// What a connection with a place in the join budget holds it for.
enum Stage {
    /// The cut is asked for.
    Asked { request: CutId, regions: Vec<RegionId> },
    /// The frame is cut and lacks documents.
    Cut(Cut),
    /// The frame is queued.
    Queued {
        message: MessageSequence,
        fragments: u32,
        /// When the place is given back whatever the client reports, from the first
        /// [`pack`](super::Packer::pack) after the queueing.
        until: Option<Instant>,
    },
}

struct Cut {
    request: CutId,
    tick: Tick,
    /// The frame, which lacks its regions; `None` once it was found not to fit.
    frame: Option<FullFrame>,
    awaited: BTreeSet<RegionId>,
    documents: BTreeMap<RegionId, Arc<RegionRelevance>>,
    /// The regions whose documents cannot be made.
    refused: BTreeSet<RegionId>,
    void: Option<Void>,
}

/// Why a cut is to be asked for again.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Void {
    /// A region of it was left out.
    LeftOut,
    /// A gather started over: the frame is of a world that was replaced.
    Regathered,
}

/// See the module's text.
#[derive(Default)]
pub(super) struct Frames {
    want: Option<Want>,
    stage: Option<Stage>,
    /// Whether the frame of `stage` is one the client asked for.
    asked: bool,
    /// Whether a full frame was cut for the connection.
    cut: bool,
    /// Whether the mirror was replaced since the last cut.
    stale: bool,
    /// Whether the connection was queued its `JoinAccepted`.
    accepted: bool,
    /// The count of gathered frames at the last cut of a frame the client asked for.
    pub(super) last_asked: Option<u64>,
    /// How many times the present frame's request was made again for what it held.
    recuts: u32,
    /// The regions left out of the present frame, which stay out until it is queued.
    left_out: BTreeSet<RegionId>,
    /// What waits behind a frame that is cut and not queued.
    behind: Option<Vec<Held>>,
    /// When the place last made progress before its frame was queued; `None` until the
    /// next `pack`, for what an input has moved since the last.
    progress: Option<Instant>,
}

impl Frames {
    /// Whether a full frame was cut for the connection.
    pub(super) fn is_cut(&self) -> bool {
        self.cut
    }

    /// Whether the mirror was replaced since the last cut: the handles of the interest name
    /// nothing the packer has.
    pub(super) fn is_stale(&self) -> bool {
        self.stale
    }

    /// Whether a cut is asked for and not answered. No state datagram leaves meanwhile: one of
    /// the tick the frame comes to be cut at would have a client that awaits no frame, because
    /// another one answered its request on the way, refuse this one for its tick.
    pub(super) fn is_asked(&self) -> bool {
        matches!(self.stage, Some(Stage::Asked { .. }))
    }

    /// Whether a cut is asked for, or was made of a frame that is not queued.
    pub(super) fn is_awaited(&self) -> bool {
        self.holds_back() || self.is_asked()
    }

    /// Whether the connection is queued nothing: from a cut to the queueing of the frame,
    /// through every cut that is made again.
    pub(super) fn holds_back(&self) -> bool {
        self.behind.is_some()
    }

    /// Keeps `held` behind the frame that is cut and not queued, if there is one, or drops
    /// a message that frame has: one stamped at or before its cut. `Err` gives it back where
    /// nothing is held back.
    pub(super) fn hold_back(&mut self, held: Held) -> Result<(), Held> {
        let Some(behind) = &mut self.behind else { return Err(held) };
        let stated = matches!(held.what, HeldBack::Message(_))
            && matches!(&self.stage, Some(Stage::Cut(cut)) if !tick_after(held.stamp, cut.tick));
        if !stated {
            behind.push(held);
        }
        Ok(())
    }

    /// Whether the next [`pack`](super::Packer::pack) asks for the present frame again.
    pub(super) fn is_void(&self) -> bool {
        matches!(&self.stage, Some(Stage::Cut(cut)) if cut.void.is_some())
    }

    /// Whether the connection holds a place in the join budget.
    pub(super) fn has_place(&self) -> bool {
        self.stage.is_some()
    }

    /// The message of the frame the connection holds a place for, once it is queued.
    pub(super) fn in_place(&self) -> Option<MessageSequence> {
        match self.stage {
            Some(Stage::Queued { message, .. }) => Some(message),
            _ => None,
        }
    }

    /// The order the connection asks in, if it asks for a place.
    pub(super) fn asking(&self) -> Option<u64> {
        self.want.as_ref().filter(|_| !self.has_place())?.order
    }

    /// Where the connection stands among those that want a frame and have no place: those
    /// that ask in their order, then the others by when they will.
    pub(super) fn waiting(&self) -> Option<(bool, u64)> {
        let want = self.want.as_ref().filter(|_| !self.has_place())?;
        Some(want.order.map_or((true, want.from), |order| (false, order)))
    }

    /// The connection is admitted.
    pub(super) fn admit(&mut self, order: u64) {
        self.want = Some(Want { asked: false, order: Some(order), from: 0 });
    }

    /// A gather started over: the connection wants a frame, which none of its clients asked
    /// for and which answers a request that waits.
    pub(super) fn regather(&mut self, shared: &mut Shared) {
        self.stale = self.cut;
        match &mut self.stage {
            Some(Stage::Asked { .. }) => self.asked = false,
            Some(Stage::Cut(cut)) => {
                cut.void = Some(Void::Regathered);
                self.asked = false;
            }
            Some(Stage::Queued { .. }) | None => {
                let order = self.want.take().and_then(|want| want.order);
                let order = order.unwrap_or_else(|| shared.next_order());
                self.want = Some(Want { asked: false, order: Some(order), from: 0 });
            }
        }
    }

    /// The client asks for a frame. It changes nothing for one that wants a frame already,
    /// be it one that waits, or one that is asked for and not queued.
    pub(super) fn request(&mut self, shared: &mut Shared) {
        if self.want.is_some() || matches!(self.stage, Some(Stage::Asked { .. } | Stage::Cut(_))) {
            return;
        }
        let from = self.last_asked.map_or(0, |cut| cut + u64::from(RESYNC_SPACING_TICKS));
        let order = (shared.frames >= from).then(|| shared.next_order());
        self.want = Some(Want { asked: true, order, from });
    }

    /// Has a want that waited for its time ask, once that has come.
    pub(super) fn come_due(&mut self, shared: &mut Shared) {
        if let Some(want) = &mut self.want
            && want.order.is_none()
            && shared.frames >= want.from
        {
            want.order = Some(shared.next_order());
        }
    }

    /// A message was reported delivered: the place of the frame it holds is given back.
    pub(super) fn delivered(&mut self, message: MessageSequence) {
        if self.in_place() == Some(message) {
            self.stage = None;
        }
    }

    /// The time scale at the tick of a cut that is not queued was given after the cut.
    pub(super) fn correct_time_scale(&mut self, from: Tick, scale: TimeScale) {
        if let Some(Stage::Cut(Cut { tick, frame: Some(frame), .. })) = &mut self.stage
            && !tick_after(from, *tick)
        {
            frame.time_scale = scale;
        }
    }

    /// Whether `request` is the one the present frame waits for.
    pub(super) fn awaits(&self, request: CutId) -> bool {
        match &self.stage {
            Some(Stage::Asked { request: asked, .. } | Stage::Cut(Cut { request: asked, .. })) => {
                *asked == request
            }
            _ => false,
        }
    }

    /// Gives the place back, for a frame that waits `CUT_RETRY_TICKS` to be asked for again.
    fn give_way(&mut self, shared: &Shared) {
        self.stage = None;
        self.recuts = 0;
        let from = shared.frames + u64::from(CUT_RETRY_TICKS);
        self.want = Some(Want { asked: self.asked, order: None, from });
    }

    /// What a place that makes no progress, or none fast enough, comes to at `now`. `false`
    /// ends the connection: the server could not make the frame.
    fn keeps_place(&mut self, now: Instant, shared: &mut Shared) -> bool {
        match &mut self.stage {
            None => {}
            Some(Stage::Asked { .. } | Stage::Cut(_)) => {
                let progress = *self.progress.get_or_insert(now);
                return now.saturating_duration_since(progress) < STALL;
            }
            Some(Stage::Queued { fragments, until, .. }) => {
                let rate = u32::from(shared.config.join.packets_per_second.max(1));
                let sent = Duration::from_secs(1) * *fragments / rate;
                if now >= *until.get_or_insert(now + STALL + 3 * sent) {
                    self.stage = None;
                    shared.counters.places_outlasted += 1;
                }
            }
        }
        true
    }

    /// The instant [`keeps_place`](Self::keeps_place) next has something to say.
    pub(super) fn place_due(&self) -> Option<Instant> {
        match self.stage.as_ref()? {
            Stage::Asked { .. } | Stage::Cut(_) => self.progress.map(|progress| progress + STALL),
            Stage::Queued { until, .. } => *until,
        }
    }
}

impl Client {
    /// Whether a frame can be cut: the mirror has the player's entity in a region of the
    /// atlas, which `JoinAccepted` promises, or the client was sent that already.
    pub(super) fn can_be_cut(&self, shared: &Shared) -> bool {
        self.home.is_some() && (self.frames.accepted || self.is_home(shared))
    }

    /// Whether its cut may be asked for now: the answer names the tick of the gathered frame
    /// given last, and a client that was sent something of that tick and awaits no frame
    /// would be handed one no newer than what it staged.
    pub(super) fn may_be_asked_for(&self, shared: &Shared) -> bool {
        self.can_be_cut(shared) && !self.stream.has_told(shared.frames)
    }

    /// Takes the place the connection was given.
    pub(super) fn take_place(&mut self, shared: &mut Shared, now: Instant) {
        let want = self.frames.want.take().expect("a place is given to one that wants it");
        self.frames.asked = want.asked;
        self.ask_frame(shared);
        self.frames.progress = Some(now);
    }

    /// Asks for the cut of the present frame: of every region the client wants but those
    /// left out of it, and of the player's own whatever becomes of the others.
    fn ask_frame(&mut self, shared: &mut Shared) {
        let own = self.home.expect("only a frame that can be cut is asked for");
        let mut regions = self.wanted(shared);
        regions.retain(|region| !self.frames.left_out.contains(region));
        if self.frames.recuts >= MAX_FULL_FRAME_RECUTS {
            regions.clear();
        }
        regions.insert(own);
        let regions: Vec<RegionId> = regions.into_iter().collect();
        // The frame brings what the entering regions would have.
        self.asked.clear();
        let request = shared.request(self.connection, regions.clone(), true);
        self.frames.stage = Some(Stage::Asked { request, regions });
        self.frames.progress = None;
    }

    /// Decides at `now` what the connection's place comes to, and asks again for a frame
    /// whose cut is void.
    pub(super) fn keep_place(&mut self, shared: &mut Shared, now: Instant) {
        if self.stalled(now) {
            shared.counters.stalled += u64::from(self.frames.has_place());
            self.end(EndReason::Protocol);
            return;
        }
        // The one region no frame goes without, if this cut is what lacks it and not one before,
        // when it was not the player's own.
        let (void, lacks_own) = match &self.frames.stage {
            Some(Stage::Cut(cut)) => {
                (cut.void, self.home.is_some_and(|own| cut.refused.contains(&own)))
            }
            _ => (None, false),
        };
        match void {
            None => {}
            Some(Void::Regathered) => {
                self.frames.recuts = 0;
                self.frames.left_out.clear();
                if self.can_be_cut(shared) {
                    self.ask_frame(shared);
                } else {
                    self.frames.stage = None;
                    self.frames.admit(shared.next_order());
                }
            }
            Some(Void::LeftOut) => {
                if lacks_own {
                    self.frames.give_way(shared);
                } else {
                    self.frames.recuts += 1;
                    self.ask_frame(shared);
                }
            }
        }
        if !self.frames.keeps_place(now, shared) {
            shared.counters.stalled += 1;
            self.end(EndReason::JoinEnded);
        }
    }

    /// The answer to the request of a full frame's cut.
    pub(super) fn frame_cut(
        &mut self,
        shared: &mut Shared,
        request: CutId,
        tick: Tick,
        unavailable: &[RegionId],
    ) {
        let Some(Stage::Asked { regions, .. }) = &mut self.frames.stage else {
            // Answered twice.
            shared.counters.void_cuts += 1;
            return;
        };
        let mut regions = std::mem::take(regions);
        self.frames.progress = None;
        let own = self.home.expect("only a frame that can be cut is asked for");
        let current = shared.mirror.tick == Some(tick);
        if current {
            for &region in regions.iter().filter(|region| unavailable.contains(region)) {
                self.make_unavailable(shared, region);
            }
            if unavailable.contains(&own) {
                shared.counters.void_cuts += 1;
                self.frames.give_way(shared);
                return;
            }
        }
        if !current || !regions.contains(&own) || !self.can_be_cut(shared) {
            // Of another tick, or of a world in which the player's entity was elsewhere.
            shared.counters.void_cuts += 1;
            if self.can_be_cut(shared) {
                self.ask_frame(shared);
            } else {
                self.frames.stage = None;
                let order = Some(shared.next_order());
                self.frames.want = Some(Want { asked: self.frames.asked, order, from: 0 });
            }
            return;
        }
        regions.retain(|region| !unavailable.contains(region));
        self.cut_frame(shared, request, tick, regions);
    }

    /// Replaces the interest by `regions` and what resides in them, and keeps the frame
    /// that says so until its documents have arrived.
    fn cut_frame(
        &mut self,
        shared: &mut Shared,
        request: CutId,
        tick: Tick,
        regions: Vec<RegionId>,
    ) {
        let player = self.player();
        for (region, state) in self.interest.regions.iter() {
            if state.ready {
                let connection = self.connection;
                shared.changes.push(PackerOutput::Unready { connection, player, region });
            }
        }
        let mirror = &shared.mirror;
        // The player's own entity, then what the player has claimed, then the rest: what the
        // cap leaves unnamed is never the entity `JoinAccepted` names.
        let mut entities: Vec<(bool, Reverse<bool>, StableKey)> = Vec::new();
        let mut unfit = Vec::new();
        for key in regions.iter().flat_map(|&region| mirror.residents(region)) {
            let claimed = mirror.claimed_by(key, player);
            if mirror.get(key).is_some_and(super::mirror::MirrorEntity::nameable) {
                entities.push((key != self.entity, Reverse(claimed), key));
            } else {
                unfit.push(key);
            }
        }
        entities.sort_unstable();
        let entities = entities.into_iter().map(|(_, Reverse(claimed), key)| (key, claimed));
        self.interest.resync(tick, regions.iter().copied(), entities);
        self.interest.unnamed.extend(unfit);
        self.entering.clear();

        let named = self.interest.entities.iter();
        let mut named: Vec<_> =
            named.map(|(&key, entity)| (entity.handle, key, entity.claimed)).collect();
        named.sort_unstable_by_key(|(handle, ..)| handle.index);
        let entity = |key| mirror.get(key).expect("it resides in a region of the frame");
        let schema = &shared.config.schema;
        let spawns = named.iter().map(|&(handle, key, claimed)| {
            entries::spawn(schema, key, entity(key), handle, claimed)
        });
        let claimed = named.iter().filter(|(.., claimed)| *claimed);
        let statements = claimed.map(|&(handle, key, _)| (handle, entries::statement(entity(key))));
        self.stream.cut(tick, shared.frames);
        self.last_sends.clear();
        let frame = FullFrame {
            tick,
            epoch: self.interest.epoch,
            time_scale: shared.time_scale,
            applied_input: self.stream.applied_input(),
            regions: Vec::new(),
            spawns: spawns.collect(),
            statements: statements.collect(),
        };

        let frames = &mut self.frames;
        // What was stamped by the cut is in the frame. A client cut its first is owed what
        // was given before the cut and holds from after it.
        let first = if frames.cut { Vec::new() } else { shared.ahead.clone() };
        let behind = frames.behind.get_or_insert(first);
        behind.retain(|held| tick_after(held.stamp, tick));
        (frames.cut, frames.stale) = (true, false);
        if frames.asked {
            frames.last_asked = Some(shared.frames);
        }
        frames.stage = Some(Stage::Cut(Cut {
            request,
            tick,
            frame: Some(frame),
            awaited: regions.into_iter().collect(),
            documents: BTreeMap::new(),
            refused: BTreeSet::new(),
            void: None,
        }));
    }

    /// A document of the present frame. `false` if it is of no use to it.
    pub(super) fn frame_document(
        &mut self,
        shared: &mut Shared,
        document: Arc<RegionRelevance>,
    ) -> bool {
        let Some(Stage::Cut(cut)) = &mut self.frames.stage else { return false };
        if cut.void.is_some() || document.stamp != cut.tick || !cut.awaited.remove(&document.region)
        {
            return false;
        }
        cut.documents.insert(document.region, document);
        let whole = cut.awaited.is_empty();
        self.frames.progress = None;
        if whole {
            self.queue_frame(shared);
        }
        true
    }

    /// A document of the present frame cannot be made. `false` if the frame has no use for
    /// it. Every one that is told before the next `pack` leaves its region out of the one
    /// request made again.
    pub(super) fn frame_refused(&mut self, shared: &mut Shared, region: RegionId) -> bool {
        let Some(Stage::Cut(cut)) = &mut self.frames.stage else { return false };
        if cut.void == Some(Void::Regathered) || !cut.awaited.remove(&region) {
            return false;
        }
        cut.refused.insert(region);
        cut.void = Some(Void::LeftOut);
        self.frames.progress = None;
        self.leave_out(shared, region);
        true
    }

    fn leave_out(&mut self, shared: &Shared, region: RegionId) {
        self.frames.left_out.insert(region);
        self.make_unavailable(shared, region);
    }

    /// Queues the frame, whose documents have all arrived, and what waited behind it; or
    /// has it cut again, if it does not fit a message.
    fn queue_frame(&mut self, shared: &mut Shared) {
        let Some(Stage::Cut(cut)) = &mut self.frames.stage else { return };
        let Some(mut frame) = cut.frame.take() else { return };
        let tick = cut.tick;
        frame.regions = std::mem::take(&mut cut.documents).into_values().collect();
        let regions: Vec<RegionId> = frame.regions.iter().map(|document| document.region).collect();
        let Ok(bytes) = shared.encode(&ServerMessage::Full(frame)) else {
            cut.void = Some(Void::LeftOut);
            shared.counters.too_large += 1;
            match self.farthest(shared, &regions) {
                Some(region) => self.leave_out(shared, region),
                None => self.end(EndReason::JoinEnded),
            }
            return;
        };
        if !self.frames.accepted {
            let accepted = JoinAccepted { player: self.player(), tick, entity: self.entity };
            let accepted = shared.encode(&ServerMessage::Accepted(accepted));
            self.send(accepted.expect("a message of a few bytes"));
        }
        let fragments = bytes.len().div_ceil(FRAGMENT_PAYLOAD_BYTES) as u32;
        let Some(message) = self.send(bytes) else { return };
        shared.counters.full_frames += 1;
        let frames = &mut self.frames;
        frames.accepted = true;
        frames.recuts = 0;
        frames.left_out.clear();
        frames.stage = Some(Stage::Queued { message, fragments, until: None });
        self.release_held(shared, &regions, tick);
    }

    /// Of a frame's `regions`, the one farthest from the player's own, the greatest among
    /// equals, or `None` if there is no other than the player's own.
    fn farthest(&self, shared: &Shared, regions: &[RegionId]) -> Option<RegionId> {
        let atlas = &shared.config.atlas;
        let own = self.home?;
        let from = atlas.cell(own)?;
        let distance = |region| atlas.cell(region).map_or(u32::MAX, |cell| cell.distance(from));
        let others = regions.iter().copied().filter(|&region| region != own);
        others.max_by_key(|&region| (distance(region), region))
    }

    /// Queues what waited behind the frame of `tick`: each time scale, failure and leave,
    /// and the last of each kind of change of each of its regions, in the order they were
    /// given.
    fn release_held(&mut self, shared: &mut Shared, regions: &[RegionId], tick: Tick) {
        enum Next {
            Held(HeldBack),
            Change(RegionId, Option<Arc<[u8]>>),
        }
        let held = self.frames.behind.take().unwrap_or_default();
        let mut next: Vec<(u64, Tick, Next)> =
            held.into_iter().map(|held| (held.order, held.stamp, Next::Held(held.what))).collect();
        for &region in regions {
            for (order, bytes) in shared.kept.after(region, tick) {
                next.push((order, tick, Next::Change(region, bytes)));
            }
        }
        next.sort_by_key(|&(order, ..)| order);
        for (_, stamp, next) in next {
            match next {
                Next::Held(HeldBack::Message(bytes)) => {
                    self.send(bytes);
                }
                Next::Held(HeldBack::Leave(region)) => self.drop_region(shared, region, stamp),
                Next::Change(region, bytes) => {
                    if self.interest.regions.contains(region) {
                        self.region_changed(shared, region, stamp, bytes);
                    }
                }
            }
        }
    }
}
