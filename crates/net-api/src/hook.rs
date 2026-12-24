//! The replicated world's staged-state hook (README, "The staged frame"; architecture
//! sections 9.2 and 9.3): what a client's `WorldKind::Client` world does at the input sync
//! point with the frames the server sent. It is here and not in `lactose-net`, which is
//! outside the determinism boundary and applies nothing to a world (D200).

use std::sync::Arc;

use lactose_bundle::ComponentData;
use lactose_core::{ComponentKey, Error, ErrorKind, NetId, Result, StableKey, Tick};
use lactose_ecs::{RegionId, World};
use lactose_reflect::TypeRole;
use lactose_sim::StagedState;

use crate::staged::{RemoteSlot, StagedFrame, StagedInbox, StagedSpawn, TombstoneCause};
use crate::step::StepChanges;

/// The replicated world's `StagedState` hook, given to `SimulationBuilder::staged_state`.
///
/// Each step it takes every frame due at the step's tick from the world's [`StagedInbox`]
/// before it applies any, then applies them oldest first: spawns, moves, removals, rows and
/// tombstones, in that order and each ascending by key, as the README states, but for the
/// entries a later frame of the step unmakes ([`StepChanges`]). It writes replicated
/// components and [`RemoteSlot`] alone, and applies a move and a tombstone to the one entity
/// named. An entry that is not applied is reported and the rest of the frame applies; the
/// hook fails only if the world holds no inbox.
pub struct ReplicatedHook {
    report: Box<dyn FnMut(Unapplied) + Send + Sync>,
}

impl ReplicatedHook {
    /// The hook, handing `report` everything a frame named that it did not apply, as it
    /// meets it and inside the tick. This crate logs nothing itself, so `report` is where an
    /// entry is logged: a [`LeftOut`](UnappliedReason::LeftOut) one below warning, any other
    /// at warning. It is told of the world and cannot reach it, so it decides no state.
    pub fn new(report: impl FnMut(Unapplied) + Send + Sync + 'static) -> Self {
        Self { report: Box::new(report) }
    }
}

/// An entry of a staged frame that [`ReplicatedHook`] did not apply, or a component of a
/// spawn it applied the rest of.
#[derive(Debug)]
pub struct Unapplied {
    /// The frame's tick.
    pub tick: Tick,
    /// The entry.
    pub entry: FrameEntry,
    /// The entity it names, by origin key.
    pub key: StableKey,
    /// Why it was not applied.
    pub reason: UnappliedReason,
}

/// Which entry of a staged frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameEntry {
    /// A spawn, in the region it names.
    Spawn(RegionId),
    /// A move, into the region it names.
    Move(RegionId),
    /// The removal of a component.
    Removal(ComponentKey),
    /// A row of a component.
    Row(ComponentKey),
    /// A tombstone.
    Tombstone,
}

/// Why [`ReplicatedHook`] did not apply an entry.
#[derive(Debug)]
pub enum UnappliedReason {
    /// A later frame of the same step changes the relevance of this region, the one the
    /// entry names or the one its entity resides in ([`StepChanges`]). No fault: the region
    /// itself settles the entity.
    LeftOut(RegionId),
    /// The frame names this component, which the registry lacks or holds as unreplicated: a
    /// defect of the sender. The rest of a spawn that carries it applies.
    Unreplicated(ComponentKey),
    /// The world refused the entry.
    Refused(Error),
}

impl StagedState for ReplicatedHook {
    fn apply(&mut self, world: &mut World, tick: Tick) -> Result<()> {
        let inbox = world.service_mut::<StagedInbox>().ok_or_else(|| {
            Error::new(ErrorKind::NotFound, "the replicated world holds no `StagedInbox`")
        })?;
        let frames: Vec<Arc<StagedFrame>> =
            core::iter::from_fn(|| inbox.pop_through(tick)).collect();
        let changes = StepChanges::of(&frames);
        for (at, frame) in frames.iter().enumerate() {
            Application { world, frame, at, changes: &changes, report: &mut *self.report }.run();
        }
        Ok(())
    }
}

/// One frame being applied, `at` its place among the step's.
struct Application<'a> {
    world: &'a mut World,
    frame: &'a StagedFrame,
    at: usize,
    changes: &'a StepChanges,
    report: &'a mut (dyn FnMut(Unapplied) + Send + Sync),
}

impl Application<'_> {
    fn run(&mut self) {
        let frame = self.frame;
        for (&net, spawn) in &frame.spawns {
            let key = spawn.key(net);
            let entry = FrameEntry::Spawn(spawn.region);
            if !self.left_out(entry, key, Some(spawn.region)) {
                let result = self.spawn(key, net, spawn);
                self.refused(entry, key, result);
            }
        }
        for (&key, &region) in &frame.moves {
            let entry = FrameEntry::Move(region);
            if !self.left_out(entry, key, Some(region))
                && self.world.region_of(key).is_some_and(|resides| resides != region)
            {
                let result = self.world.move_alone_to_region(key, region);
                self.refused(entry, key, result);
            }
        }
        for &(key, component) in &frame.removed {
            let entry = FrameEntry::Removal(component);
            if !self.left_out(entry, key, None) && self.world.contains(key) {
                let result = self.world.remove_erased(key, component).map(drop);
                self.refused(entry, key, result);
            }
        }
        // One buffer for every row, since the world takes a component's bytes owned.
        let mut data = ComponentData { component: ComponentKey(0), bytes: Vec::new() };
        for row in frame.rows() {
            let entry = FrameEntry::Row(row.component);
            if self.left_out(entry, row.key, None)
                || !self.replicated(entry, row.key, row.component)
                || !self.world.contains(row.key)
            {
                continue;
            }
            data.component = row.component;
            data.bytes.clear();
            data.bytes.extend_from_slice(row.bytes);
            let result = self.world.insert_erased(row.key, &data).map(drop);
            self.refused(entry, row.key, result);
        }
        for (&key, tombstone) in &frame.despawns {
            // An entity that left the client's set into the region it resides in here is that
            // region's to settle: its unload is still to come, or a load placed it.
            let settled = tombstone.cause == TombstoneCause::Left
                && self.world.region_of(key) == Some(tombstone.region);
            if !self.left_out(FrameEntry::Tombstone, key, None)
                && !settled
                && self.world.contains(key)
            {
                let result = self.world.despawn_alone(key);
                self.refused(FrameEntry::Tombstone, key, result);
            }
        }
    }

    /// The spawn of `key`: an upsert if it is live, else the entity with its bind and slot.
    fn spawn(&mut self, key: StableKey, net: NetId, spawn: &StagedSpawn) -> Result<()> {
        let entry = FrameEntry::Spawn(spawn.region);
        let mut components = Vec::with_capacity(spawn.components.len());
        for data in &spawn.components {
            if self.replicated(entry, key, data.component) {
                components.push(data.clone());
            }
        }
        if !self.world.contains(key) {
            self.world.spawn_erased(key, spawn.region, &components)?;
            if let Some(origin) = spawn.origin {
                self.world.bind(origin, net)?;
            }
            return match spawn.slot {
                Some(slot) => self.world.insert(key, RemoteSlot { slot }),
                None => Ok(()),
            };
        }
        for data in &components {
            self.world.insert_erased(key, data)?;
        }
        let Some(slot) = spawn.slot else {
            return self.world.remove::<RemoteSlot>(key).map(drop);
        };
        match self.world.get_mut::<RemoteSlot>(key) {
            Some(mut held) => {
                held.set_if_neq(RemoteSlot { slot });
                Ok(())
            }
            None => self.world.insert(key, RemoteSlot { slot }),
        }
    }

    /// Whether the step's later frames leave the entry out, reported if so.
    fn left_out(&mut self, entry: FrameEntry, key: StableKey, into: Option<RegionId>) -> bool {
        let region = self.changes.left_out(self.at, self.world, key, into);
        if let Some(region) = region {
            self.unapplied(entry, key, UnappliedReason::LeftOut(region));
        }
        region.is_some()
    }

    /// Whether `component` is one a frame writes, reported if not.
    fn replicated(&mut self, entry: FrameEntry, key: StableKey, component: ComponentKey) -> bool {
        let replicated =
            self.world.registry().get(component).is_some_and(|info| {
                info.role() == TypeRole::Component && info.tracking().replicated
            });
        if !replicated {
            self.unapplied(entry, key, UnappliedReason::Unreplicated(component));
        }
        replicated
    }

    fn refused(&mut self, entry: FrameEntry, key: StableKey, result: Result<()>) {
        if let Err(error) = result {
            self.unapplied(entry, key, UnappliedReason::Refused(error));
        }
    }

    fn unapplied(&mut self, entry: FrameEntry, key: StableKey, reason: UnappliedReason) {
        (self.report)(Unapplied { tick: self.frame.tick, entry, key, reason });
    }
}
