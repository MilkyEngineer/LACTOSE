//! The mirror of the gathered frames: every entity they named, as the frame given last has
//! it, whichever client is to be told of it.

use std::collections::{BTreeMap, BTreeSet};

use lactose_core::{ComponentKey, NetId, PlayerId, StableKey, Tick};
use lactose_ecs::{RegionId, StructuralChange};
use lactose_math::Vec3;
use lactose_net_api::StagingFrame;

use super::{PackerConfig, entries, state};
use crate::wire::WireSchema;

/// The most components an entity's entries may count: each list of them has a length of
/// one byte on the wire.
const MOST_COMPONENTS: usize = u8::MAX as usize;

/// One replicated row.
pub(super) struct MirrorRow {
    /// The tick of the frame that last changed it.
    pub(super) changed: Tick,
    /// The tick of the frame in which the entity gained the component, by its spawn or later.
    pub(super) gained: Tick,
    pub(super) bytes: Vec<u8>,
}

/// One entity.
pub(super) struct MirrorEntity {
    /// The region it resides in.
    pub(super) region: RegionId,
    /// The tick of the gathered frame that put it there: its spawn's, or its last move's. A
    /// document of the region cut at or after it placed the entity.
    pub(super) since: Tick,
    pub(super) rows: BTreeMap<ComponentKey, MirrorRow>,
    /// Each replicated component removed since it last had a row, with the frame's tick.
    pub(super) removed: BTreeMap<ComponentKey, Tick>,
    /// The latest tick of a change in `rows` and `removed`.
    pub(super) changed: Tick,
    /// The same without the changes that an update leaves out of an unclaimed entity: what
    /// makes one due.
    pub(super) told: Tick,
    /// The transient components a statement names.
    pub(super) transient: BTreeSet<ComponentKey>,
    /// The player that has claimed it.
    pub(super) claim: Option<PlayerId>,
    /// The `NetId` bound to it, which for an entity under a `NetId` is that one.
    pub(super) net: Option<NetId>,
    /// Whether its largest send fits one state datagram.
    pub(super) fits: bool,
}

impl MirrorEntity {
    fn new(key: StableKey, region: RegionId, since: Tick) -> Self {
        let net = match key {
            StableKey::Net(net) => Some(net),
            StableKey::Predicted(_) | StableKey::Placeholder(_) => None,
        };
        Self {
            region,
            since,
            rows: BTreeMap::new(),
            removed: BTreeMap::new(),
            changed: since,
            told: since,
            transient: BTreeSet::new(),
            claim: None,
            net,
            fits: true,
        }
    }

    /// Whether a client can be named the entity: what is sent of it fits, and it has the
    /// `NetId` a spawn carries.
    pub(super) fn nameable(&self) -> bool {
        self.fits && self.net.is_some()
    }

    /// Where its transform has it, if it has one.
    pub(super) fn translation(&self, schema: &WireSchema) -> Option<Vec3> {
        let form = schema.form().transform?;
        self.rows.get(&form.component).map(|row| schema.translation(form, &row.bytes))
    }
}

/// What a frame did to the entities, in the order of its log: what each client's interest
/// is told once the whole frame is in the mirror.
#[derive(Clone, Copy)]
pub(super) enum Effect {
    Spawned { key: StableKey, region: RegionId },
    Despawned { key: StableKey, region: RegionId, resided: Option<(RegionId, Tick)> },
    Moved { key: StableKey, to: RegionId, resided: Option<(RegionId, Tick)> },
}

/// What a frame left for the clients to be told.
#[derive(Default)]
pub(super) struct Absorbed {
    pub(super) effects: Vec<Effect>,
    /// Each entity whose claim the frame stated or forgot, ascending.
    pub(super) claims: BTreeSet<StableKey>,
    /// Each entity the frame touched that cannot be named as it is now, ascending.
    pub(super) unnameable: BTreeSet<StableKey>,
}

/// See the module's text.
#[derive(Default)]
pub(super) struct Mirror {
    pub(super) entities: BTreeMap<StableKey, MirrorEntity>,
    residents: BTreeMap<RegionId, BTreeSet<StableKey>>,
    /// The tick of the frame given last.
    pub(super) tick: Option<Tick>,
}

impl Mirror {
    pub(super) fn get(&self, key: StableKey) -> Option<&MirrorEntity> {
        self.entities.get(&key)
    }

    /// The region the entity resides in, or `None` if the world has none such.
    pub(super) fn region_of(&self, key: StableKey) -> Option<RegionId> {
        self.get(key).map(|entity| entity.region)
    }

    /// The entities that reside in `region`, ascending.
    pub(super) fn residents(&self, region: RegionId) -> impl Iterator<Item = StableKey> {
        self.residents.get(&region).into_iter().flatten().copied()
    }

    /// Whether `player` has claimed the entity.
    pub(super) fn claimed_by(&self, key: StableKey, player: PlayerId) -> bool {
        self.get(key).is_some_and(|entity| entity.claim == Some(player))
    }

    /// Takes one gathered frame.
    pub(super) fn absorb(&mut self, frame: &StagingFrame, config: &PackerConfig) -> Absorbed {
        let (schema, room) = (&*config.schema, state::room(config));
        let tick = frame.tick;
        self.tick = Some(tick);
        let mut absorbed = Absorbed::default();
        // What an entity's largest send is measured from changed.
        let mut resized = BTreeSet::new();
        if frame.full {
            self.entities.clear();
            self.residents.clear();
        }
        for entry in frame.structural() {
            match entry.change {
                StructuralChange::Spawned { key, region } => {
                    self.remove(key);
                    self.insert(key, region, tick);
                    absorbed.effects.push(Effect::Spawned { key, region });
                    absorbed.claims.insert(key);
                    resized.insert(key);
                }
                StructuralChange::Despawned { key, region } => {
                    let resided = self.remove(key);
                    absorbed.effects.push(Effect::Despawned { key, region, resided });
                }
                StructuralChange::Moved { key, to, .. } => {
                    let resided = self.reside(key, to, tick);
                    absorbed.effects.push(Effect::Moved { key, to, resided });
                }
                StructuralChange::Removed { key, component } => {
                    if let Some(entity) = self.entities.get_mut(&key)
                        && entity.rows.remove(&component).is_some()
                    {
                        entity.removed.insert(component, tick);
                        (entity.changed, entity.told) = (tick, tick);
                        resized.insert(key);
                    }
                }
                // Its row is among the frame's.
                StructuralChange::Added { .. } => {}
            }
        }
        for row in frame.rows() {
            // A frame of another registry than the schema's: no client could read the row.
            if schema.size_of(row.component) != Some(row.bytes.len()) {
                continue;
            }
            if !self.entities.contains_key(&row.key) {
                self.insert(row.key, row.region, tick);
                resized.insert(row.key);
            }
            let entity = self.entities.get_mut(&row.key).expect("inserted above");
            entity.changed = tick;
            if let Some(held) = entity.rows.get_mut(&row.component) {
                held.changed = tick;
                held.bytes.clear();
                held.bytes.extend_from_slice(row.bytes);
                if !config.unclaimed_omits.contains(&row.component) {
                    entity.told = tick;
                }
            } else {
                let held = MirrorRow { changed: tick, gained: tick, bytes: row.bytes.to_vec() };
                entity.rows.insert(row.component, held);
                entity.told = tick;
                entity.removed.remove(&row.component);
                resized.insert(row.key);
            }
        }
        for (&key, set) in &frame.transient {
            if let Some(entity) = self.entities.get_mut(&key) {
                entity.transient.clone_from(set);
                resized.insert(key);
            }
        }
        for (&key, &claim) in &frame.claims {
            if let Some(entity) = self.entities.get_mut(&key) {
                entity.claim = claim;
                absorbed.claims.insert(key);
            }
        }
        for (&origin, &net) in &frame.binds {
            if let Some(entity) = self.entities.get_mut(&StableKey::Predicted(origin)) {
                entity.net = Some(net);
            }
        }
        for key in resized {
            let Some(entity) = self.entities.get_mut(&key) else { continue };
            entity.fits = entity.rows.len() <= MOST_COMPONENTS
                && entity.transient.len() <= MOST_COMPONENTS
                && entries::largest(config, key, entity) <= room;
            if !entity.nameable() {
                absorbed.unnameable.insert(key);
            }
        }
        absorbed
    }

    fn insert(&mut self, key: StableKey, region: RegionId, tick: Tick) {
        self.entities.insert(key, MirrorEntity::new(key, region, tick));
        self.residents.entry(region).or_default().insert(key);
    }

    /// Forgets the entity, and returns where it resided and since when.
    fn remove(&mut self, key: StableKey) -> Option<(RegionId, Tick)> {
        let entity = self.entities.remove(&key)?;
        self.vacate(key, entity.region);
        Some((entity.region, entity.since))
    }

    /// Has the entity reside in `region` from `tick`, and returns where it resided before
    /// and since when.
    fn reside(&mut self, key: StableKey, region: RegionId, tick: Tick) -> Option<(RegionId, Tick)> {
        let entity = self.entities.get_mut(&key)?;
        let resided = (entity.region, entity.since);
        (entity.region, entity.since) = (region, tick);
        self.vacate(key, resided.0);
        self.residents.entry(region).or_default().insert(key);
        Some(resided)
    }

    fn vacate(&mut self, key: StableKey, region: RegionId) {
        if let Some(residents) = self.residents.get_mut(&region) {
            residents.remove(&key);
            if residents.is_empty() {
                self.residents.remove(&region);
            }
        }
    }
}
