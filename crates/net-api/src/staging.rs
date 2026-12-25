//! The replication gather (architecture section 9.3): the exclusive pass system in
//! `Pass::Gather` that copies every replicated row whose tick advanced, and the structural
//! log since its cursor, into a [`StagingFrame`] that per-client packing reads off the
//! critical path, never against live chunks. [`GatherState`] holds the gather's mark, cursor
//! and the frame under construction, in a service resource of a type private to this crate;
//! `app` takes the frame between runs through [`gather_state`](crate::gather_state) and
//! hands it to the packer.
//!
//! Boundary code may use this module: it reads the world through `columns_erased` and the
//! structural log, keys every row by `StableKey`, and computes nothing from a float.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use lactose_core::{ComponentKey, NetId, PlayerId, PredictionKey, Result, StableKey, Tick};
use lactose_ecs::{
    ChangeMark, ClaimedBy, ErasedColumn, Job, LogCursor, LogEntry, PredictedOrigin, RegionId,
    ResMut, StructuralChange, World, system,
};
use lactose_reflect::{Persistence, Reflect, TypeRole, decode};

use crate::staged::after;
use crate::staged::append;

/// What one gather produced: the rows of every replicated column whose tick advanced
/// since the previous gather, in one byte arena, grouped by region so that co-located
/// clients share per-region dirty lists, and the structural log entries since the
/// previous gather.
///
/// Rows are in ascending (region, origin key, component key) order once
/// [`finish`](Self::finish) has run, which [`GatherState::gather`] and
/// [`merge`](Self::merge) do; the order is a function of the keys, never of chunk layout
/// or worker count, so two servers with equal state produce equal frames.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StagingFrame {
    /// The world's tick when the gather ran, between ticks: every row is from an earlier
    /// tick.
    pub tick: Tick,
    /// Whether this frame is a full pass: the gather's mark or cursor was stale (a
    /// whole-world load or the change-stamp rebase, architecture section 6), so every row
    /// of every replicated column is here, `structural` is empty, and every client's
    /// acked ticks are void: the packer resyncs every client from it.
    pub full: bool,
    /// The transient components entities have, those that are not replicated, by origin
    /// key, as the gather found them: what the packer's mirror keeps beside an entity's
    /// rows, so that it can state them to the client that has the entity claimed
    /// ([`StagedFrame::transient`](crate::StagedFrame::transient), D141). Presence and
    /// never a value: the gather copies rows of replicated columns alone, and such a column
    /// is zero at every input sync point.
    ///
    /// A full frame states every entity that has at least one, and an entity it does not
    /// state has none. An incremental frame states, of the entities live at the gather,
    /// each one the structural log since the cursor spawned that has at least one, and
    /// each one whose set that log changed (an `Added` or a `Removed` entry of such a
    /// component), with the set the entity has at the gather, which for a changed one may
    /// be empty. An entity it does not state has none if the log spawned it and is
    /// unchanged otherwise. A set is read by key, never by chunk or row, so it is the same
    /// under every layout.
    ///
    /// [`merge`](Self::merge) keeps the newer frame's statement of an entity, drops the
    /// statement of an entity the newer frame despawned, takes a full newer frame's
    /// statements alone, and leaves a full frame with no empty set, since a full frame
    /// states an entity that has none by not stating it.
    pub transient: BTreeMap<StableKey, BTreeSet<ComponentKey>>,
    /// Who has claimed what, by origin key, as the gather found `ClaimedBy`: the fact, and
    /// no rule about who may claim. `ClaimedBy` is derived and in no row, so this is the
    /// only place a sender learns of a claim.
    ///
    /// A full frame states every entity that has the component, and an entity it does not
    /// state is claimed by nobody. An incremental frame states, of the entities live at the
    /// gather, each one whose claim is not the claim it had at the gather before, and each
    /// one the structural log since the cursor spawned that has the component: `None` for
    /// one that has none. An entity it does not state is unclaimed if the log spawned it
    /// and unchanged otherwise. A statement may repeat the claim an entity had.
    ///
    /// [`merge`](Self::merge) keeps the newer frame's statement of an entity, drops the
    /// statement of an entity the newer frame despawned, takes a full newer frame's
    /// statements alone, and leaves a full frame with no `None`. It is not always what one
    /// gather over both windows states, and says the same of every entity.
    pub claims: BTreeMap<StableKey, Option<PlayerId>>,
    /// The `NetId` the server bound to each entity whose origin key is `Predicted`, by that
    /// key: what a sender keys [`StagedFrame::spawns`](crate::StagedFrame::spawns) by for an
    /// entity whose rows and log entries name its prediction key, the key itself being
    /// [`StagedSpawn::origin`](crate::StagedSpawn::origin).
    ///
    /// A full frame states every such entity live at the gather; an incremental frame those
    /// of them the structural log since the cursor spawned. A bind does not change while its
    /// entity lives, so [`merge`](Self::merge) keeps the union, less the entities the newer
    /// frame despawned, or a full newer frame's alone.
    pub binds: BTreeMap<PredictionKey, NetId>,
    rows: Vec<RowEntry>,
    bytes: Vec<u8>,
    structural: Vec<LogEntry>,
    finished: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct RowEntry {
    region: RegionId,
    key: StableKey,
    component: ComponentKey,
    tick: Tick,
    start: u32,
    len: u32,
}

impl StagingFrame {
    /// An empty, finished frame for `tick`.
    #[must_use]
    pub fn new(tick: Tick) -> Self {
        Self {
            tick,
            full: false,
            transient: BTreeMap::new(),
            claims: BTreeMap::new(),
            binds: BTreeMap::new(),
            rows: Vec::new(),
            bytes: Vec::new(),
            structural: Vec::new(),
            finished: true,
        }
    }

    /// Appends the component `component` of `key`, residing in `region`, as its row tick
    /// `tick` and bytes `bytes` (the component's image as laid out in memory). The frame
    /// is unordered from here until [`finish`](Self::finish).
    pub fn push_row(
        &mut self,
        region: RegionId,
        key: StableKey,
        component: ComponentKey,
        tick: Tick,
        bytes: &[u8],
    ) {
        let (start, len) = append(&mut self.bytes, bytes);
        self.rows.push(RowEntry { region, key, component, tick, start, len });
        self.finished = false;
    }

    /// Appends a structural log entry, in log order.
    pub fn push_structural(&mut self, entry: LogEntry) {
        self.structural.push(entry);
    }

    /// Sorts the rows into (region, key, component) order and, where one (key,
    /// component) was pushed more than once, keeps the row with the newest tick (ties by
    /// the later push). Idempotent.
    pub fn finish(&mut self) {
        if self.finished {
            return;
        }
        // A stable sort by (key, component) leaves each pair's pushes in push order, so the
        // later of two equal ticks is met last and kept.
        let mut order: Vec<RowEntry> = self.rows.clone();
        order.sort_by_key(|row| (row.key, row.component));
        let mut kept: Vec<RowEntry> = Vec::with_capacity(order.len());
        for row in order {
            match kept.last_mut() {
                Some(last) if (last.key, last.component) == (row.key, row.component) => {
                    if !after(last.tick, row.tick) {
                        *last = row;
                    }
                }
                _ => kept.push(row),
            }
        }
        kept.sort_unstable_by_key(|row| (row.region, row.key, row.component));
        // The arena is rebuilt in row order, so a finished frame's representation is a
        // function of its rows alone and equal frames compare equal.
        let mut bytes = Vec::with_capacity(kept.iter().map(|row| row.len as usize).sum());
        for row in &mut kept {
            let old = &self.bytes[row.start as usize..(row.start + row.len) as usize];
            (row.start, row.len) = append(&mut bytes, old);
        }
        self.rows = kept;
        self.bytes = bytes;
        self.finished = true;
    }

    /// Folds `newer`, a later gather's frame, into this one, for a packer that fell behind
    /// and finds two frames: of two rows for one (key, component), the row with the later
    /// tick wins, and on equal ticks `newer`'s; `newer`'s structural entries follow this
    /// frame's, `tick` becomes `newer.tick`, and a full `newer` makes the result full with
    /// `newer`'s rows alone. `newer`'s structural entries also apply to the rows here: a row of
    /// an entity it despawned or of a component it removed is dropped, and a row of an entity
    /// it moved resides in the entity's new region. A full frame here stays full and keeps no
    /// structural entry. The statements fold as [`transient`](Self::transient),
    /// [`claims`](Self::claims) and [`binds`](Self::binds) state. Nothing is lost, the result
    /// never holds two values of one row, and but for the claims it is the frame one gather
    /// over both windows produces: which claims are stated can differ both ways, and a reader
    /// ends with the same ones (README, "The gather").
    pub fn merge(&mut self, mut newer: Self) {
        if newer.full {
            newer.finish();
            *self = newer;
            return;
        }
        // Before `newer`'s structural entries join this frame's: the spawns here are read
        // from this frame's own.
        self.merge_statements(&mut newer);
        // The rows here predate every structural entry of `newer`: a row of an entity it
        // despawned, or of a component it removed, goes, and a row of an entity it moved
        // resides where the entity does now, so the result is what one gather over both
        // windows holds whichever order the packer reads structure and rows in.
        let mut despawned = BTreeSet::new();
        let mut removed = BTreeSet::new();
        let mut moved = BTreeMap::new();
        for entry in &newer.structural {
            match entry.change {
                StructuralChange::Despawned { key, .. } => {
                    despawned.insert(key);
                }
                StructuralChange::Removed { key, component } => {
                    removed.insert((key, component));
                }
                StructuralChange::Moved { key, to, .. } => {
                    moved.insert(key, to);
                }
                StructuralChange::Spawned { .. } | StructuralChange::Added { .. } => {}
            }
        }
        if !(despawned.is_empty() && removed.is_empty() && moved.is_empty()) {
            self.rows.retain(|row| {
                !despawned.contains(&row.key) && !removed.contains(&(row.key, row.component))
            });
            for row in &mut self.rows {
                if let Some(&to) = moved.get(&row.key) {
                    row.region = to;
                }
            }
            self.finished = false;
        }
        if !self.full {
            self.structural.append(&mut newer.structural);
        }
        self.tick = newer.tick;
        self.extend_rows(&newer);
        self.finish();
    }

    /// Folds `newer`'s statements, an incremental frame's, into this frame's. An empty set in
    /// `newer` is an entity whose set its window changed to none; it is kept only where an
    /// entity left unstated would not have none, so the result states what one gather over
    /// both windows states.
    fn merge_statements(&mut self, newer: &mut Self) {
        // The entities this frame's window spawned and left live; a full frame stands for
        // the spawn of every entity it holds.
        let mut spawned = BTreeSet::new();
        if !self.full {
            for entry in &self.structural {
                match entry.change {
                    StructuralChange::Spawned { key, .. } => {
                        spawned.insert(key);
                    }
                    StructuralChange::Despawned { key, .. } => {
                        spawned.remove(&key);
                    }
                    _ => {}
                }
            }
        }
        for entry in &newer.structural {
            if let StructuralChange::Despawned { key, .. } = entry.change {
                self.transient.remove(&key);
                self.claims.remove(&key);
                if let StableKey::Predicted(predicted) = key {
                    self.binds.remove(&predicted);
                }
                spawned.remove(&key);
            }
        }
        for (key, set) in core::mem::take(&mut newer.transient) {
            if set.is_empty() && (self.full || spawned.contains(&key)) {
                self.transient.remove(&key);
            } else {
                self.transient.insert(key, set);
            }
        }
        for (key, claim) in core::mem::take(&mut newer.claims) {
            if claim.is_none() && self.full {
                self.claims.remove(&key);
            } else {
                self.claims.insert(key, claim);
            }
        }
        self.binds.append(&mut newer.binds);
    }

    /// Appends every row of `other` after this frame's, in `other`'s order.
    fn extend_rows(&mut self, other: &Self) {
        if other.rows.is_empty() {
            return;
        }
        let base = append(&mut self.bytes, &other.bytes).0;
        self.rows.extend(other.rows.iter().map(|row| RowEntry { start: base + row.start, ..*row }));
        self.finished = false;
    }

    /// Every row, in ascending (region, key, component) order.
    #[must_use]
    pub fn rows(&self) -> GatheredRows<'_> {
        debug_assert!(self.finished, "a frame is read after `finish`");
        GatheredRows { entries: self.rows.iter(), bytes: &self.bytes }
    }

    /// The rows residing in `region`, in ascending (key, component) order: the region's
    /// dirty list, which every client to whom the region is relevant reads.
    #[must_use]
    pub fn region(&self, region: RegionId) -> GatheredRows<'_> {
        debug_assert!(self.finished, "a frame is read after `finish`");
        let start = self.rows.partition_point(|row| row.region < region);
        let end = start + self.rows[start..].partition_point(|row| row.region == region);
        GatheredRows { entries: self.rows[start..end].iter(), bytes: &self.bytes }
    }

    /// The structural log entries since the previous gather, in log order.
    #[must_use]
    pub fn structural(&self) -> &[LogEntry] {
        &self.structural
    }

    /// How many rows the frame holds.
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Whether the frame holds nothing a packer reads and is not full. A frame may hold a
    /// claim alone: one written over another changes no row and logs nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.full
            && self.rows.is_empty()
            && self.structural.is_empty()
            && self.transient.is_empty()
            && self.claims.is_empty()
            && self.binds.is_empty()
    }
}

/// One gathered row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GatheredRow<'a> {
    /// The region the entity resides in.
    pub region: RegionId,
    /// The entity's origin key.
    pub key: StableKey,
    /// The component.
    pub component: ComponentKey,
    /// The tick the row last changed at.
    pub tick: Tick,
    /// The component's bytes, as laid out in memory.
    pub bytes: &'a [u8],
}

/// Iterates gathered rows in ascending (region, key, component) order.
pub struct GatheredRows<'a> {
    entries: core::slice::Iter<'a, RowEntry>,
    bytes: &'a [u8],
}

impl<'a> Iterator for GatheredRows<'a> {
    type Item = GatheredRow<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let entry = self.entries.next()?;
        Some(GatheredRow {
            region: entry.region,
            key: entry.key,
            component: entry.component,
            tick: entry.tick,
            bytes: &self.bytes[entry.start as usize..(entry.start + entry.len) as usize],
        })
    }
}

/// The gather's state beside the world: its change mark and log cursor, the claims it last
/// read, and the frame under construction. [`setup`](crate::setup) inserts it in a service
/// resource of a type private to this crate, which the `net::gather` system takes and no
/// other system can name: a tick system that read it would read what a pass left, or run a
/// gather inside a tick. `app` reaches it through [`gather_state`](crate::gather_state)
/// between runs to [`take`](Self::take) the frame.
#[derive(Debug)]
pub struct GatherState {
    mark: Option<ChangeMark>,
    cursor: Option<LogCursor>,
    /// Every claim the world held at the last gather, which the next one compares with.
    claims: BTreeMap<StableKey, PlayerId>,
    frame: StagingFrame,
}

impl GatherState {
    /// A gather that has not run: its first run is a full pass.
    #[must_use]
    pub fn new() -> Self {
        Self {
            mark: None,
            cursor: None,
            claims: BTreeMap::new(),
            frame: StagingFrame::new(Tick(0)),
        }
    }

    /// One gather over `world`. It first decides full or incremental: with no mark, a
    /// stale mark (`World::is_current(mark)` false: a whole-world load or the change-stamp
    /// rebase) or a stale cursor (`StructuralLog::since` on a copy of the cursor returning
    /// `None`), the gather is a full pass and every row of every replicated column goes
    /// into the frame, `full` set and `structural` empty. Otherwise, incrementally: for
    /// every registered type whose tracking is `replicated` and whose role is
    /// `Component`, in ascending key order, every chunk of `World::columns_erased` whose
    /// column tick is not before the mark's tick is kept (the skip is by tick, before any
    /// fork, and costs nothing per row; only an incremental gather skips); the kept chunks
    /// are forked over inside `job`'s scope with `fork_range`; in each, the rows
    /// `ErasedColumn::changed_since(mark)` selects, by stamp and exactly as the typed
    /// `World::changed_since` would, are pushed into the frame with their region, key,
    /// row tick and bytes; then the structural log since the cursor is appended. Either
    /// way the transient components, the claims and the binds are stated as the frame's
    /// fields say, the claims from `ClaimedBy` itself, read whole at every gather and
    /// compared with what the gather before read, since a claim written over another is
    /// neither logged nor stamped. Then the frame is finished and a fresh mark and cursor
    /// are taken. The frame is merged into whatever `app` has not taken, so a frame not taken
    /// loses nothing. Keyed by `StableKey` throughout: the result is the same under every chunk
    /// layout and worker count, and a gather with nothing changed since the last is empty.
    pub fn gather(&mut self, world: &World, job: &mut Job<'_, '_>) -> Result<()> {
        let log = world.structural_log();
        // Decided before any row is read: a stale mark or cursor makes this a full pass.
        let mark = self.mark.filter(|&mark| world.is_current(mark));
        let mut cursor = self.cursor;
        let entries = cursor.as_mut().and_then(|cursor| log.since(cursor));
        let (mark, entries) = match (mark, entries) {
            (Some(mark), Some(entries)) => (Some(mark), Some(entries)),
            _ => (None, None),
        };
        let mut frame = StagingFrame::new(world.tick());
        frame.full = mark.is_none();

        let mut columns = Vec::new();
        for info in world.registry().iter() {
            if info.role() != TypeRole::Component || !info.tracking().replicated {
                continue;
            }
            columns.extend(world.columns_erased(info.key()).filter(|column| {
                mark.is_none_or(|mark| !tick_before(column.column_tick(), mark.tick()))
            }));
        }
        // One cell per kept chunk, each set by the one child whose range holds it; the
        // cells are read back in chunk order and `finish` sorts by key, so neither the
        // order the children ran in nor the chunk layout reaches the frame.
        let cells: Vec<OnceLock<StagingFrame>> = columns.iter().map(|_| OnceLock::new()).collect();
        let units = u32::try_from(columns.len()).expect("fewer than 2^32 chunks");
        job.context().scope(|scope| {
            scope.fork_range(0..units, |range, _| {
                for unit in range {
                    let index = unit as usize;
                    let partial = gather_column(&columns[index], mark);
                    assert!(cells[index].set(partial).is_ok(), "each chunk is gathered once");
                }
            });
        });
        for cell in cells {
            let partial = cell.into_inner().expect("every kept chunk was gathered");
            frame.extend_rows(&partial);
        }
        for entry in entries.into_iter().flatten() {
            frame.push_structural(*entry);
        }
        let window = (!frame.full).then_some(frame.structural());
        let held = held_claims(world)?;
        let claims = claims(world, window, &self.claims, &held);
        let binds = binds(world, window);
        frame.transient = statements(world, window);
        frame.claims = claims;
        frame.binds = binds;
        frame.finish();

        self.mark = Some(world.mark());
        self.cursor = Some(log.cursor());
        self.claims = held;
        self.frame.merge(frame);
        Ok(())
    }

    /// Takes the frame gathered since the last take, leaving an empty frame at the same
    /// tick. `app` calls it between runs and hands the frame to the packer, which owns and
    /// drops it; nothing else clears the frame.
    pub fn take(&mut self) -> StagingFrame {
        let tick = self.frame.tick;
        core::mem::replace(&mut self.frame, StagingFrame::new(tick))
    }

    /// The frame gathered since the last take.
    #[must_use]
    pub fn pending(&self) -> &StagingFrame {
        &self.frame
    }
}

impl Default for GatherState {
    fn default() -> Self {
        Self::new()
    }
}

/// The service resource that holds the [`GatherState`]: private to this crate, so no system
/// of another can take it as `Res` or `ResMut` (D157's rule for a pass's state).
pub(crate) struct GatherService(pub(crate) GatherState);

/// The replication gather of architecture section 9.3, placed in `Pass::Gather` on the
/// server by [`register_systems`](crate::register_systems): [`GatherState::gather`] over
/// the world.
#[system(name = "net::gather", worlds = [server], in_set = crate::sets::GATHER, exclusive)]
pub(crate) fn gather(world: &mut World, job: Job, state: ResMut<GatherService>) {
    let world: &World = world;
    state.0.gather(world, &mut job).expect("the gather reads a world it was given whole");
}

/// The rows of one chunk's column the gather takes: those `changed_since(mark)` selects,
/// or every row on a full pass (`mark` `None`).
fn gather_column(column: &ErasedColumn<'_>, mark: Option<ChangeMark>) -> StagingFrame {
    let mut partial = StagingFrame::new(Tick(0));
    let size = column.element_size();
    let mut push = |row: usize| {
        partial.push_row(
            column.regions()[row],
            column.keys()[row],
            column.component(),
            column.row_ticks().expect("a replicated column is tracked")[row],
            &column.bytes()[row * size..][..size],
        );
    };
    match mark {
        Some(mark) => {
            column.changed_since(mark).expect("the mark is current").for_each(&mut push);
        }
        None => (0..column.keys().len()).for_each(&mut push),
    }
    partial
}

/// [`StagingFrame::transient`] of a gather: over every entity on a full pass (`window`
/// `None`), otherwise over the entities the window's structural entries spawned or whose
/// set they changed, read by key.
fn statements(
    world: &World,
    window: Option<&[LogEntry]>,
) -> BTreeMap<StableKey, BTreeSet<ComponentKey>> {
    let stated: Vec<ComponentKey> = world
        .registry()
        .iter()
        .filter(|info| {
            info.role() == TypeRole::Component
                && info.persistence() == Persistence::Transient
                && !info.tracking().replicated
        })
        .map(|info| info.key())
        .collect();
    let mut statements: BTreeMap<StableKey, BTreeSet<ComponentKey>> = BTreeMap::new();
    let Some(window) = window else {
        for &component in &stated {
            for column in world.columns_erased(component) {
                for &key in column.keys() {
                    statements.entry(key).or_default().insert(component);
                }
            }
        }
        return statements;
    };
    // Each entity the window names, and whether its last spawn is in the window: then the
    // entity is stated only if it has one, since an unstated spawn has none.
    let mut named: BTreeMap<StableKey, bool> = BTreeMap::new();
    for entry in window {
        match entry.change {
            StructuralChange::Spawned { key, .. } => {
                named.insert(key, true);
            }
            StructuralChange::Despawned { key, .. } => {
                named.remove(&key);
            }
            StructuralChange::Added { key, component }
            | StructuralChange::Removed { key, component }
                if stated.contains(&component) =>
            {
                named.entry(key).or_insert(false);
            }
            _ => {}
        }
    }
    for (key, spawned) in named {
        // The log ends at the gather, so an entity it names last by a spawn or a change is
        // live.
        let set: BTreeSet<ComponentKey> = stated
            .iter()
            .copied()
            .filter(|&component| world.get_erased(key, component).is_some())
            .collect();
        if !(spawned && set.is_empty()) {
            statements.insert(key, set);
        }
    }
    statements
}

/// Every claim `world` holds, by origin key.
fn held_claims(world: &World) -> Result<BTreeMap<StableKey, PlayerId>> {
    let mut held = BTreeMap::new();
    for column in world.columns_erased(ClaimedBy::KEY) {
        let size = column.element_size();
        for (row, &key) in column.keys().iter().enumerate() {
            let claim: ClaimedBy = decode(&column.bytes()[row * size..][..size])?;
            held.insert(key, claim.player);
        }
    }
    Ok(held)
}

/// [`StagingFrame::claims`] of a gather that found `held`: all of it on a full pass (`window`
/// `None`), otherwise what differs from `before`, which the gather before found, and the
/// claim of every entity the window's structural entries spawned.
fn claims(
    world: &World,
    window: Option<&[LogEntry]>,
    before: &BTreeMap<StableKey, PlayerId>,
    held: &BTreeMap<StableKey, PlayerId>,
) -> BTreeMap<StableKey, Option<PlayerId>> {
    let Some(window) = window else {
        return held.iter().map(|(&key, &player)| (key, Some(player))).collect();
    };
    let mut claims: BTreeMap<StableKey, Option<PlayerId>> = held
        .iter()
        .filter(|&(key, player)| before.get(key) != Some(player))
        .map(|(&key, &player)| (key, Some(player)))
        .collect();
    for &key in before.keys() {
        if !held.contains_key(&key) && world.contains(key) {
            claims.insert(key, None);
        }
    }
    // An entity despawned and spawned again with the claim it had differs in nothing here,
    // and whoever reads the log forgot its claim with it.
    for entry in window {
        if let StructuralChange::Spawned { key, .. } = entry.change
            && let Some(&player) = held.get(&key)
        {
            claims.insert(key, Some(player));
        }
    }
    claims
}

/// [`StagingFrame::binds`] of a gather: of every live entity whose origin key is `Predicted`
/// on a full pass (`window` `None`), otherwise of those the window's structural entries
/// spawned and left live.
fn binds(world: &World, window: Option<&[LogEntry]>) -> BTreeMap<PredictionKey, NetId> {
    let bind = |key: StableKey| match key {
        StableKey::Predicted(predicted) => world.alias(predicted).map(|net| (predicted, net)),
        _ => None,
    };
    let Some(window) = window else {
        return world
            .columns_erased(PredictedOrigin::KEY)
            .flat_map(|column| column.keys().iter().copied().filter_map(bind).collect::<Vec<_>>())
            .collect();
    };
    window
        .iter()
        .filter_map(|entry| match entry.change {
            StructuralChange::Spawned { key, .. } if world.contains(key) => bind(key),
            _ => None,
        })
        .collect()
}

/// Whether tick `tick` is before tick `than`, across the wrap, as the world orders change
/// ticks.
const fn tick_before(tick: Tick, than: Tick) -> bool {
    tick.0.wrapping_sub(than.0) >= 1 << 31
}

#[cfg(test)]
mod tests {
    use super::*;
    use lactose_core::NetId;
    use lactose_ecs::{Executor, RegionConfig, RegionMode, WorldKind};
    use lactose_reflect::component;
    use lactose_sim::{RegionControl, Simulation, SimulationBuilder, TickInput, TypeTable};

    #[component(key = "net_api_test::value", persistent, replicated)]
    struct Value(#[field(id = 1)] u64);

    fn key(n: u64) -> StableKey {
        StableKey::Net(NetId::cooked(n))
    }

    fn passes(executor: &Executor, simulation: Simulation) -> Simulation {
        executor.block_on(simulation.run_passes(executor)).unwrap()
    }

    fn state(simulation: &mut Simulation) -> &mut GatherState {
        crate::gather_state(simulation).unwrap()
    }

    /// A server that has gathered twice, the second time incrementally, with one row
    /// written since.
    fn gathered() -> (Executor, Simulation) {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let mut types = TypeTable::new();
        types.register::<Value>().unwrap();
        let mut simulation = SimulationBuilder::new(WorldKind::Server, types)
            .regions(RegionControl::Directed)
            .setup(crate::setup)
            .systems(crate::register_systems)
            .build()
            .unwrap();
        let world = simulation.world_mut();
        let config = RegionConfig { id: RegionId(1), seed: 1, mode: RegionMode::Simulated };
        world.create_region(config).unwrap();
        for n in 1..=3 {
            world.spawn(key(n), RegionId(1), (Value(n),)).unwrap();
        }
        simulation = executor.block_on(simulation.step(&executor, TickInput::default())).unwrap();
        simulation = passes(&executor, simulation);
        assert!(state(&mut simulation).take().full);
        simulation.world_mut().insert(key(2), Value(20)).unwrap();
        (executor, simulation)
    }

    #[test]
    fn a_stale_mark_with_a_current_cursor_is_a_full_pass_with_every_row() {
        let (executor, mut simulation) = gathered();
        // Every epoch change also resets the log, so the public operations only ever make
        // both stale at once; the pair is set here as the decision must handle it.
        let stale = simulation.world().mark();
        let next = Tick(simulation.tick().0 + 1);
        simulation.world_mut().set_tick(next).unwrap();
        let cursor = simulation.world().structural_log().cursor();
        assert!(!simulation.world().is_current(stale));
        let gather = state(&mut simulation);
        gather.mark = Some(stale);
        gather.cursor = Some(cursor);
        simulation = passes(&executor, simulation);
        let frame = state(&mut simulation).take();
        assert!(frame.full);
        assert!(frame.structural().is_empty());
        let rows: Vec<_> = frame.rows().map(|row| (row.key, row.bytes.to_vec())).collect();
        let expected: Vec<_> = [(1, 1), (2, 20), (3, 3)]
            .into_iter()
            .map(|(n, value): (u64, u64)| (key(n), value.to_ne_bytes().to_vec()))
            .collect();
        assert_eq!(rows, expected);
    }

    #[test]
    fn a_current_mark_and_cursor_gather_incrementally() {
        let (executor, mut simulation) = gathered();
        simulation = passes(&executor, simulation);
        let frame = state(&mut simulation).take();
        assert!(!frame.full);
        assert_eq!(frame.rows().map(|row| row.key).collect::<Vec<_>>(), vec![key(2)]);
    }
}
