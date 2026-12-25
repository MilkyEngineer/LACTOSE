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
/// named. An entry that is not applied is logged at target `net-api` and the rest of the
/// frame applies: at debug one the step unmakes, which is no fault, and at warn one the
/// world refuses or a component that is not a replicated one. The hook fails only if the
/// world holds no inbox.
#[derive(Default, Debug)]
pub struct ReplicatedHook {
    _private: (),
}

impl ReplicatedHook {
    /// The hook. It keeps nothing between steps.
    #[must_use]
    pub const fn new() -> Self {
        Self { _private: () }
    }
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
            Application { world, frame, at, changes: &changes }.run();
        }
        Ok(())
    }
}

/// An entry of a frame: what a log calls it, the entity it names, and the region a spawn or
/// a move names.
#[derive(Clone, Copy)]
struct Entry {
    what: &'static str,
    key: StableKey,
    into: Option<RegionId>,
}

/// One frame being applied, `at` its place among the step's.
struct Application<'a> {
    world: &'a mut World,
    frame: &'a StagedFrame,
    at: usize,
    changes: &'a StepChanges,
}

impl Application<'_> {
    fn run(&mut self) {
        let frame = self.frame;
        for (&net, spawn) in &frame.spawns {
            let entry = Entry { what: "a spawn", key: spawn.key(net), into: Some(spawn.region) };
            if !self.leaves_out(entry) {
                let result = self.spawn(entry, net, spawn);
                self.refused(entry, result);
            }
        }
        for (&key, &region) in &frame.moves {
            let entry = Entry { what: "a move", key, into: Some(region) };
            if !self.leaves_out(entry)
                && self.world.region_of(key).is_some_and(|resides| resides != region)
            {
                let result = self.world.move_alone_to_region(key, region);
                self.refused(entry, result);
            }
        }
        for &(key, component) in &frame.removed {
            let entry = Entry { what: "a removal", key, into: None };
            if !self.leaves_out(entry) && self.world.contains(key) {
                let result = self.world.remove_erased(key, component).map(drop);
                self.refused(entry, result);
            }
        }
        // One buffer for every row, since the world takes a component's bytes owned.
        let mut data = ComponentData { component: ComponentKey(0), bytes: Vec::new() };
        for row in frame.rows() {
            let entry = Entry { what: "a row", key: row.key, into: None };
            if self.leaves_out(entry)
                || !self.replicated(entry, row.component)
                || !self.world.contains(row.key)
            {
                continue;
            }
            data.component = row.component;
            data.bytes.clear();
            data.bytes.extend_from_slice(row.bytes);
            let result = self.world.insert_erased(row.key, &data).map(drop);
            self.refused(entry, result);
        }
        for (&key, tombstone) in &frame.despawns {
            let entry = Entry { what: "a tombstone", key, into: None };
            // An entity that left the client's set into the region it resides in here is that
            // region's to settle: its unload is still to come, or a load placed it.
            let settled = tombstone.cause == TombstoneCause::Left
                && self.world.region_of(key) == Some(tombstone.region);
            if !self.leaves_out(entry) && !settled && self.world.contains(key) {
                let result = self.world.despawn_alone(key);
                self.refused(entry, result);
            }
        }
    }

    /// The spawn of `entry`: an upsert if its entity is live, else the entity with its bind
    /// and slot.
    fn spawn(&mut self, entry: Entry, net: NetId, spawn: &StagedSpawn) -> Result<()> {
        let key = entry.key;
        let mut components = Vec::with_capacity(spawn.components.len());
        for data in &spawn.components {
            if self.replicated(entry, data.component) {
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

    /// Whether a later frame of the step unmakes the entry ([`StepChanges::left_out`]).
    fn leaves_out(&self, entry: Entry) -> bool {
        let Entry { what, key, into } = entry;
        let region = self.changes.left_out(self.at, self.world, key, into);
        if let Some(region) = region {
            tracing::debug!(
                target: "net-api",
                tick = self.frame.tick.0,
                ?key,
                ?region,
                "{what} left out: a later frame of the step changes the region"
            );
        }
        region.is_some()
    }

    /// Whether `component` is one a frame writes: a registered replicated component. Any
    /// other is a defect of the sender, and the rest of a spawn that carries it applies.
    fn replicated(&self, entry: Entry, component: ComponentKey) -> bool {
        let replicated =
            self.world.registry().get(component).is_some_and(|info| {
                info.role() == TypeRole::Component && info.tracking().replicated
            });
        if !replicated {
            tracing::warn!(
                target: "net-api",
                tick = self.frame.tick.0,
                key = ?entry.key,
                component = component.0,
                "{} names a component that is not a registered replicated one: skipped",
                entry.what
            );
        }
        replicated
    }

    /// Logs an entry the world refused; the rest of the frame applies.
    fn refused(&self, entry: Entry, result: Result<()>) {
        if let Err(error) = result {
            tracing::warn!(
                target: "net-api",
                tick = self.frame.tick.0,
                key = ?entry.key,
                region = entry.into.map(tracing::field::debug),
                %error,
                "{} refused: skipped",
                entry.what
            );
        }
    }
}
