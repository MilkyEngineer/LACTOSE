//! The scripts the replication tests share, over whatever `Replication` the module beside
//! this file has: this crate's, whose packer is the model, or the one of `lactose-net`'s
//! tests, which take this file in by its path and whose packer is the real one.

use super::*;
use std::ops::Range;

/// One script step on the server between runs: a few writes, additions, removals, moves
/// and despawns of random live entities, and now and then a spawn.
pub fn churn(world: &mut World, rng: &mut Rng, next: &mut u64) {
    for _ in 0..3 {
        let target = key(1 + rng.below(*next - 1));
        if !world.contains(target) {
            continue;
        }
        let value = rng.below(1000);
        match rng.below(14) {
            0 | 1 => world.insert(target, Health(i32::try_from(value).expect("small"))).map(drop),
            2 => world.insert(target, Status(u32::try_from(value).expect("small"))).map(drop),
            3 => world.remove::<Status>(target).map(drop),
            4 => world.insert(target, Marked).map(drop),
            5 => world.remove::<Marked>(target).map(drop),
            6 => world.remove::<Health>(target).map(drop),
            7..=9 => {
                let to = REGIONS[usize::try_from(value % 4).expect("small")];
                if world.region_of(target) == Some(to) {
                    Ok(())
                } else {
                    world.move_to_region(target, to)
                }
            }
            10 => world.despawn(target),
            _ => Ok(()),
        }
        .expect("a live entity takes every change");
    }
    if rng.chance(25) {
        spawn_entity(world, *next);
        *next += 1;
    }
}

/// Toggles the relevance of one of the regions after the first but those `fixed`, and the
/// claim of a random entity, now and then.
pub fn change_interest(
    replication: &mut Replication,
    rng: &mut Rng,
    next: u64,
    fixed: &[RegionId],
) {
    if rng.chance(4) {
        let region = REGIONS[1 + usize::try_from(rng.below(3)).expect("small")];
        if !fixed.contains(&region) {
            let relevant = !replication.model.relevant.contains(&region);
            replication.change(Change::Relevant(region, relevant));
        }
    }
    if rng.chance(4) {
        let target = key(1 + rng.below(next - 1));
        let claimed = !replication.model.claimed.contains(&target);
        replication.change(Change::Claimed(target, claimed));
    }
}

/// Cooked entities in [`CookedChurn::REGION`] for the convergence scenarios (review r2: a
/// scenario without them never reaches a `Left` tombstone the hook skips). Their rows
/// change; in `window` the region leaves the client's interest for short spells, and they
/// depart, destroyed or moved to a third or fourth region the packer does not name, where a
/// tombstone of them would reach the client: always while one is owed, at the window's end,
/// and rarely else. One moved away often comes back, within a round trip or later
/// (review r3, N6).
///
/// Two gates date from milestone 3, whose rules let a region's load meet a departure
/// (the gap its README stated): the first departure fixes the region's relevance from
/// then on, and an entity departs only when its departure reaches the client whatever
/// the link does. Under milestone 4's rules neither is needed to converge, which the
/// run with `gated` unset shows; they stay for the run that counts the entities that
/// came back with their cooked rows, which they make common.
pub struct CookedChurn {
    pub keys: Vec<StableKey>,
    window: Range<u32>,
    /// Whether the two gates of milestone 3 apply.
    pub gated: bool,
    pub frozen: bool,
    pub departures: u32,
    pub returns: u32,
    returned: BTreeSet<StableKey>,
    /// Each key's region on the server from each tick on, `None` once destroyed.
    history: BTreeMap<StableKey, Vec<(Tick, Option<RegionId>)>>,
}

impl CookedChurn {
    pub const REGION: RegionId = REGIONS[1];

    /// Cooks the region with three entities and spawns them on the server; before the join.
    pub fn new(replication: &mut Replication, window: Range<u32>) -> Self {
        let keys: Vec<StableKey> = (0..3_u8)
            .map(|n| cooked_net_id(AuthoredGuid([7; 16]), AuthoredGuid([10 + n; 16]), &[]))
            .map(StableKey::Net)
            .collect();
        let at = |n: usize| Position { x: i32::try_from(n).expect("small"), y: 5 };
        let rows = keys.iter().enumerate().map(|(n, &key)| {
            let StableKey::Net(id) = key else { unreachable!("cooked keys are net keys") };
            BaselineRow { id, components: vec![data(at(n)), data(Health(5)), data(Mover(0))] }
        });
        let baseline = Baseline::from_rows(
            AssetSet::new(),
            schemas(types().registry()),
            rows.collect::<Vec<_>>(),
        );
        replication.cook(Self::REGION, baseline.expect("a cooked baseline"));
        for (n, &key) in keys.iter().enumerate() {
            let world = replication.world_mut();
            world.spawn(key, Self::REGION, (at(n), Health(5), Mover(0))).expect("spawn");
        }
        let history = keys.iter().map(|&key| (key, vec![(Tick(0), Some(Self::REGION))])).collect();
        Self {
            keys,
            window,
            gated: true,
            frozen: false,
            departures: 0,
            returns: 0,
            returned: BTreeSet::new(),
            history,
        }
    }

    /// The regions whose relevance stays as it is.
    pub fn fixed(&self) -> &'static [RegionId] {
        if self.frozen { &[Self::REGION] } else { &[] }
    }

    /// One tick's churn, before the tick and before `change_interest`.
    pub fn step(&mut self, replication: &mut Replication, rng: &mut Rng, n: u32) {
        let key = self.keys[usize::try_from(rng.below(3)).expect("small")];
        let value = rng.below(1000);
        let world = replication.world_mut();
        if rng.chance(20) && world.contains(key) {
            match value % 3 {
                0 => world.insert(key, Health(i32::try_from(value).expect("small"))).map(drop),
                1 => world.insert(key, Status(u32::try_from(value).expect("small"))).map(drop),
                _ => world.remove::<Status>(key).map(drop),
            }
            .expect("a live entity takes every change");
        }
        if !self.window.contains(&n) {
            return;
        }
        // A departure while the entity owes a tombstone is the case of review r2, N1: the
        // client may have kept the entity for a Left tombstone the departure must replace.
        // Short gaps in the region's relevance make that state common; the window's last
        // ticks make sure every entity departs. One that came back stays, mostly.
        let owes =
            replication.model.interest.entities.get(&key).is_some_and(|e| e.tombstone.is_some());
        let late = n + 30 >= self.window.end;
        let forced = (owes || late) && !self.returned.contains(&key);
        if (forced || rng.chance(1))
            && replication.server().world().region_of(key) == Some(Self::REGION)
            && (!self.gated || Self::reaches(replication, key))
        {
            // Into a region the packer does not name, so the client holds the entity only
            // in this one, which keeps `assert_cooked_rows` exact.
            let to = REGIONS[2 + usize::from(value % 3 == 2)];
            let named = replication.model.opened(to);
            let world = replication.world_mut();
            let destroyed = value.is_multiple_of(3) || named;
            if destroyed { world.despawn(key) } else { world.move_to_region(key, to) }
                .expect("a live entity departs");
            self.record(replication, key, (!destroyed).then_some(to));
            self.departures += 1;
            self.frozen = self.gated;
        }
        // Back into the region, where the tombstone owed must follow it (review r3, N5).
        let away = replication.server().world().region_of(key).is_some_and(|r| r != Self::REGION);
        if away && replication.model.opened(Self::REGION) && rng.chance(50) {
            let world = replication.world_mut();
            world.move_to_region(key, Self::REGION).expect("a live entity moves back");
            self.record(replication, key, Some(Self::REGION));
            self.returns += 1;
            self.returned.insert(key);
        }
        let relevant = replication.model.relevant.contains(&Self::REGION);
        if !self.frozen && rng.chance(if relevant { 5 } else { 50 }) {
            replication.change(Change::Relevant(Self::REGION, !relevant));
        }
    }

    /// Records a structural change of `key`, which the next tick gathers.
    fn record(&mut self, replication: &Replication, key: StableKey, region: Option<RegionId>) {
        let tick = Tick(replication.server().tick().0 + 1);
        self.history.get_mut(&key).expect("a cooked key").push((tick, region));
    }

    /// Where the server had `key` at `tick`.
    fn region_at(&self, key: StableKey, tick: Tick) -> Option<RegionId> {
        let history = &self.history[&key];
        history.iter().rev().find(|&&(from, _)| from <= tick).and_then(|&(_, region)| region)
    }

    /// The rows `Replication::assert_converged` does not compare (review r3, N6): a cooked
    /// entity the server has in the region carries the unreplicated `Mover` on the client,
    /// which only the region's load gives it, unless its departure reached the client and the
    /// entity came back by its re-entry spawn, with its replicated components alone. The
    /// departure reaches the client by a `Left` tombstone that names another region, where
    /// the server had the entity at the tick of the packet that carried it, or by a document
    /// of the region stamped while the entity was away, in a full frame or by itself, over
    /// which the client loads the region without it. A tombstone naming a region the entity
    /// had already left when it was sent counts against the packer. Returns how many
    /// entities that moved away and back it checked.
    pub fn assert_cooked_rows(&self, replication: &Replication, what: &str) -> u32 {
        let server = replication.server().world();
        let client = replication.client().world();
        let mut returned = 0;
        for &key in &self.keys {
            let departed = replication.frames.iter().any(|frame| {
                let without = matches!(
                    frame.regions.get(&Self::REGION),
                    Some(RegionChange::Relevant(document))
                        if self.region_at(key, document.stamp) != Some(Self::REGION)
                );
                without
                    || frame.despawns.get(&key).is_some_and(|tombstone| {
                        tombstone.region != Self::REGION
                            && self.region_at(key, frame.tick) == Some(tombstone.region)
                    })
            });
            if departed || server.region_of(key) != Some(Self::REGION) || !client.contains(key) {
                continue;
            }
            assert!(client.get::<Mover>(key).is_some(), "{what}: {key:?} lost its cooked row");
            returned += u32::from(self.returned.contains(&key));
        }
        returned
    }

    /// Whether a departure of `key` now reaches the client whatever the link does: the
    /// packer names the region, so the region's last load is staged before anything sent
    /// from now on; the client resolves the handle the packer holds the entity under; and
    /// no full frame is awaited.
    fn reaches(replication: &Replication, key: StableKey) -> bool {
        let model = &replication.model;
        let resolves = model
            .interest
            .entities
            .get(&key)
            .is_some_and(|entity| replication.receiver.resolves(entity.handle) == Some(key));
        model.opened(Self::REGION) && resolves && !replication.receiver.awaiting_full
    }
}

/// A replication of `entities`, each keyed by its number and spawned in its region,
/// joined and settled with `relevant` relevant over a perfect link, the client one tick
/// behind and its store answering at once.
pub fn settled(entities: &[(u64, RegionId)], relevant: &[RegionId]) -> (Replication, Executor) {
    settled_in(WorldKind::Client, entities, relevant)
}

/// [`settled`], the client's world being its `kind`.
pub fn settled_in(
    kind: WorldKind,
    entities: &[(u64, RegionId)],
    relevant: &[RegionId],
) -> (Replication, Executor) {
    let executor = executor(1);
    let mut replication = Replication::new(LayoutConfig::default(), 0, relevant, 9);
    replication.app.kind = kind;
    replication.lag = 1;
    for &(n, region) in entities {
        let at = i32::try_from(n).expect("small");
        replication
            .world_mut()
            .spawn(key(n), region, (Position { x: at, y: 0 }, Health(at)))
            .expect("a fresh key");
    }
    for _ in 0..12 {
        replication.tick(&executor);
    }
    replication.assert_converged("settled");
    (replication, executor)
}

/// Stops every mover and lets the link settle, so the client catches up.
pub fn calm(replication: &mut Replication, executor: &Executor, next: u64) {
    let world = replication.world_mut();
    for n in 1..next {
        if world.contains(key(n)) {
            let _ = world.remove::<Mover>(key(n)).unwrap();
        }
    }
    replication.link = LinkConfig::PERFECT;
    for _ in 0..40 {
        replication.tick(executor);
    }
}
