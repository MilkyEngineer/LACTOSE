//! The replication model with a client whose frames wait unread now and then, over the
//! replicated world and over the prediction world. The step after a wait pops the frames of
//! several ticks, so the rule for such a step, the hold of a full frame, a store that answers
//! late, claims and predicted spawns all meet, and in the prediction world the corrections
//! that replay those steps. In half the runs the prediction world runs ahead of the server, so
//! what a frame states is of a tick it ran before. In a quarter the server hands the player an
//! entity in each region it opens and takes it back at once, and there are runs in which it hands
//! one through two regions and takes it back. Whatever the order, a client that has read every
//! frame holds what the server has.

use crate::common;

use std::collections::BTreeSet;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};

use common::*;
use lactose_core::{PlayerId, PredictionKey, StableKey, Tick};
use lactose_ecs::{ClaimedBy, Executor, LayoutConfig, RegionId, World, WorldKind};
use lactose_net_api::RemoteSlot;
use lactose_predict::DEFAULT_DEPTH;

fn small(n: u64) -> u32 {
    u32::try_from(n).expect("small")
}

fn any<T: Copy>(rng: &mut Rng, of: &[T]) -> T {
    of[usize::try_from(rng.below(of.len() as u64)).expect("small")]
}

/// Entities the server spawns under a predicted key and binds; some are claimed, and each is
/// moved, written or despawned later.
struct Shots {
    live: Vec<PredictionKey>,
    next: u32,
}

impl Shots {
    fn step(&mut self, replication: &mut Replication, rng: &mut Rng) {
        let now = replication.now();
        if rng.chance(12) {
            let player = PlayerId(1 + small(rng.below(2)));
            let origin = PredictionKey { player, input_tick: Tick(now + 1), ordinal: self.next };
            self.next += 1;
            let net = net(100_000 + u64::from(self.next));
            let region = any(rng, &REGIONS);
            let key = StableKey::Predicted(origin);
            let world = replication.world_mut();
            world.spawn(key, region, (Position { x: 1, y: 1 }, Health(1))).expect("a fresh key");
            world.bind(origin, net).expect("a fresh bind");
            replication.model.binds.insert(origin, net);
            if rng.chance(50) {
                replication.change(Change::Claimed(key, true));
            }
            self.live.push(origin);
        }
        if !self.live.is_empty() && rng.chance(12) {
            let at = usize::try_from(rng.below(self.live.len() as u64)).expect("small");
            let key = StableKey::Predicted(self.live[at]);
            let world = replication.world_mut();
            if rng.chance(50) {
                world.despawn(key).expect("live");
                self.live.swap_remove(at);
            } else {
                let to = any(rng, &REGIONS);
                if world.region_of(key) != Some(to) {
                    world.move_to_region(key, to).expect("moves");
                }
            }
        }
        if !self.live.is_empty() && rng.chance(20) {
            let key = StableKey::Predicted(any(rng, &self.live));
            let value = i32::try_from(rng.below(100)).expect("small");
            replication.world_mut().insert(key, Health(value)).expect("live");
        }
    }
}

/// What the server does with an entity in a region the packer has just opened, a tick apart:
/// puts it there claimed for the player, releases it, and ends, moves or writes it. A client
/// ahead of the server loaded the region at a later tick than the first of them, and one that
/// waited reads the three in one step.
struct Handovers {
    rng: Rng,
    opened: BTreeSet<RegionId>,
    live: Vec<(StableKey, RegionId, u32)>,
}

impl Handovers {
    fn step(&mut self, replication: &mut Replication, next: u64) {
        let rng = &mut self.rng;
        let opened = REGIONS.into_iter().filter(|&region| replication.model.opened(region));
        let opened: BTreeSet<RegionId> = opened.collect();
        for &region in opened.difference(&self.opened) {
            self.live.push((key(1 + rng.below(next - 1)), region, 0));
        }
        self.opened = opened;
        self.live.retain_mut(|(key, region, done)| {
            let (key, to) = (*key, any(rng, &REGIONS));
            let world = replication.world_mut();
            if !world.contains(key) {
                return false;
            }
            *done += 1;
            match (*done, rng.below(4)) {
                (1, _) => {
                    if world.region_of(key) != Some(*region) {
                        world.move_to_region(key, *region).expect("moves");
                    }
                    replication.change(Change::Claimed(key, true));
                }
                (2, _) => replication.change(Change::Claimed(key, false)),
                (_, 0) => world.despawn(key).expect("live"),
                (_, 1) if world.region_of(key) != Some(to) => {
                    world.move_to_region(key, to).expect("moves");
                }
                (_, 2) => drop(world.remove::<Health>(key).expect("live")),
                _ => world.insert(key, Health(-1)).expect("live"),
            }
            *done < 3
        });
    }
}

/// One entity at a time that the server hands the player through two regions it makes relevant
/// a tick apart: into each as the packer opens it, claimed; then it releases the entity, and
/// then writes it. The client reads what follows the entity's entry into the first region in one
/// step. If it runs ahead of the server it loaded the regions in two steps, at ticks after those
/// of the server's statements, so both steps' slots keep something the release must end.
struct Relay {
    rng: Rng,
    handed: Option<Handed>,
    /// Entities handed through both regions and back.
    through: usize,
}

struct Handed {
    key: StableKey,
    regions: [RegionId; 2],
    /// Ticks since the two regions left.
    age: u32,
    done: u32,
}

impl Relay {
    fn step(&mut self, replication: &mut Replication, next: u64) {
        let rng = &mut self.rng;
        let Some(handed) = &mut self.handed else {
            if rng.chance(8) {
                let (key, first) = (key(1 + rng.below(next - 1)), rng.below(3));
                let region = |n| REGIONS[1 + usize::try_from(n % 3).expect("small")];
                let regions = [region(first), region(first + 1)];
                if replication.world_mut().contains(key) {
                    put(replication, key, REGIONS[0]);
                    for region in regions {
                        replication.change(Change::Relevant(region, false));
                    }
                    self.handed = Some(Handed { key, regions, age: 0, done: 0 });
                }
            }
            return;
        };
        let (key, [first, second]) = (handed.key, handed.regions);
        handed.age += 1;
        if handed.age > 40 || !replication.world_mut().contains(key) {
            self.handed = None;
            return;
        }
        if handed.age == 10 {
            replication.change(Change::Relevant(first, true));
            replication.change(Change::Claimed(key, rng.chance(50)));
        }
        if handed.age == 11 {
            replication.change(Change::Relevant(second, true));
        }
        match handed.done {
            0 if handed.age > 10 && replication.model.opened(first) => {
                put(replication, key, first);
                replication.change(Change::Claimed(key, true));
                handed.done = 1;
            }
            1 if handed.age > 11 && replication.model.opened(second) => {
                put(replication, key, second);
                handed.done = 2;
            }
            2 => {
                replication.change(Change::Claimed(key, false));
                handed.done = 3;
            }
            3 => {
                replication.world_mut().insert(key, Health(-1)).expect("live");
                self.handed = None;
                self.through += 1;
            }
            _ => {}
        }
    }

    /// Whether the client leaves its frames unread: from the entity's entry into the second
    /// region to its release.
    fn waits(&self) -> bool {
        self.handed.as_ref().is_some_and(|handed| handed.done > 1)
    }
}

/// Moves `key` into `region`, unless it is there.
fn put(replication: &mut Replication, key: StableKey, region: RegionId) {
    let world = replication.world_mut();
    if world.region_of(key) != Some(region) {
        world.move_to_region(key, region).expect("moves");
    }
}

/// The script of a run: every kind of change the model has, several a tick.
struct Script {
    rng: Rng,
    next: u64,
    cooked: CookedChurn,
    shots: Shots,
    /// In a quarter of the runs, whose link loses nothing.
    handovers: Option<Handovers>,
    relay: Option<Relay>,
    /// Whether the server also cuts full frames unasked.
    resyncs: bool,
}

impl Script {
    fn step(&mut self, replication: &mut Replication, n: u32) {
        let rng = &mut self.rng;
        churn(replication.world_mut(), rng, &mut self.next);
        churn(replication.world_mut(), rng, &mut self.next);
        self.cooked.step(replication, rng, n);
        for _ in 0..3 {
            change_interest(replication, rng, self.next, &[]);
        }
        self.shots.step(replication, rng);
        if let Some(handovers) = &mut self.handovers {
            handovers.step(replication, self.next);
        }
        if let Some(relay) = &mut self.relay {
            relay.step(replication, self.next);
        }
        if rng.chance(3) {
            let key = any(rng, &self.cooked.keys);
            let claimed = !replication.model.claimed.contains(&key);
            replication.change(Change::Claimed(key, claimed));
        }
        if rng.chance(3) {
            replication.change(Change::Assets(any(rng, &REGIONS)));
        }
        if self.resyncs && rng.chance(1) {
            replication.change(Change::Resync);
        }
        if self.resyncs && rng.below(300) == 0 {
            replication.change(Change::FullGather);
        }
    }
}

/// The entities the client holds as claimed by its player.
fn claims(world: &World, kind: WorldKind) -> BTreeSet<StableKey> {
    let mut keys: BTreeSet<StableKey> =
        replicated_rows(world).keys().map(|&(key, _)| key).collect();
    keys.retain(|&key| match kind {
        WorldKind::Client => world.get::<RemoteSlot>(key).is_none(),
        _ => world.get::<ClaimedBy>(key).is_some(),
    });
    keys
}

/// What the runs met, so that a script that stops meeting it is seen.
#[derive(Default, Debug)]
struct Met {
    /// Entries the replicated world's hook left out.
    left_out: usize,
    /// Loads refused for an entity the client still held elsewhere.
    held: usize,
    /// Loads a correction's replay refused.
    refused_in_replays: usize,
    /// Full frames sent.
    full: u32,
    /// Corrections of the prediction world.
    corrections: u64,
    /// Entities a [`Relay`] handed through both its regions.
    relayed: usize,
}

/// One run of 260 ticks and its catching up, with a [`Relay`] if `relayed`, held to the
/// server's world, its claims and its binds.
fn run(seed: u64, kind: WorldKind, relayed: bool, executor: &Executor, met: &mut Met) {
    let mut replication =
        Replication::new(LayoutConfig::default(), 12, &[REGIONS[0], REGIONS[1]], seed);
    replication.app.kind = kind;
    replication.lag = small(seed % 3);
    if kind == WorldKind::Prediction && !seed.is_multiple_of(2) {
        replication.lead = replication.lag + 1 + small(seed / 2 % 6);
    }
    if !seed.is_multiple_of(4) {
        replication.link = LinkConfig {
            loss: if seed % 4 == 1 { 0 } else { 15 },
            duplicates: 5,
            min_delay: 0,
            max_delay: small(seed % 5),
        };
    }
    replication.doc_delay = (0, small(seed % 4));
    replication.app.store_delay = (0, small(seed / 2 % 4));
    let mut cooked = CookedChurn::new(&mut replication, 20..260);
    cooked.gated = false;
    let mut script = Script {
        rng: Rng::new(seed ^ 0xabc),
        next: 13,
        cooked,
        shots: Shots { live: Vec::new(), next: 1 },
        handovers: (seed % 4 == 1).then(|| Handovers {
            rng: Rng::new(seed ^ 0xdef),
            opened: BTreeSet::new(),
            live: Vec::new(),
        }),
        relay: relayed.then(|| Relay { rng: Rng::new(seed ^ 0x123), handed: None, through: 0 }),
        resyncs: seed.is_multiple_of(3),
    };
    let mut unread = 0_u32;
    for n in 0..260 {
        script.step(&mut replication, n);
        if unread > 0 {
            unread -= 1;
        } else if script.rng.chance(12) {
            unread = 1 + small(script.rng.below(14));
        }
        let waits = script.relay.as_ref().is_some_and(Relay::waits);
        replication.hold = unread > 0 || waits;
        replication.tick(executor);
    }
    replication.hold = false;
    // Twice, for a load refused late in the first and the full frame it asks for.
    calm(&mut replication, executor, script.next);
    calm(&mut replication, executor, script.next);

    let what = format!("seed {seed} {kind:?}");
    replication.assert_converged(&what);
    let world = replication.client().world();
    let present: BTreeSet<StableKey> = replicated_rows(world).keys().map(|&(key, _)| key).collect();
    let claimed = &replication.model.claimed;
    let expected: BTreeSet<StableKey> = claimed.intersection(&present).copied().collect();
    assert_eq!(claims(world, kind), expected, "{what}: claims");
    for &origin in &script.shots.live {
        if present.contains(&StableKey::Predicted(origin)) {
            let bound = replication.model.binds.get(&origin).copied();
            assert_eq!(world.alias(origin), bound, "{what}: the bind of {origin:?}");
        }
    }

    let app = &replication.app;
    met.left_out += app.reports.notes.lock().unwrap().left_out.len();
    met.held += app.held_by_document + app.held_by_handle;
    met.refused_in_replays += app.refused_in_replays;
    assert_eq!(app.asked_by_predictor, 0, "{what}: no wait is as long as the ring is deep");
    met.full += replication.cuts;
    met.corrections += app.corrections();
    met.relayed += script.relay.map_or(0, |relay| relay.through);
}

/// [`run`] for every seed over the worlds given, each failure printed as it comes and all of
/// them named at the end.
fn runs(seeds: impl IntoIterator<Item = u64>, kinds: &[WorldKind], relayed: bool) -> Met {
    let executor = executor(1);
    let mut met = Met::default();
    let mut failed = Vec::new();
    for seed in seeds {
        for &kind in kinds {
            let ran = AssertUnwindSafe(|| run(seed, kind, relayed, &executor, &mut met));
            if catch_unwind(ran).is_err() {
                failed.push((seed, kind));
            }
        }
    }
    println!("{met:#?}");
    assert!(failed.is_empty(), "failed: {failed:?}");
    met
}

/// Seeds of [`LONG`] whose prediction world once did not converge. The first five lost a
/// proxy: a tombstone from before a full frame of the step ended one that a later frame of the
/// step had raised again. The next four, whose client runs ahead of the server, lost a claim or
/// rows of a tick older than the step that loaded their region again. The next four kept
/// what a release alone said of an entity where the same step went on about it, and the one
/// after them held a removal beside a release against the claim a full frame of the step had
/// stated and the step left out ([`Handovers`]). In the last, whose client has no lead, the
/// replay of a step lost the release its last frame held.
const FOUND: [u64; 15] = [336, 366, 462, 482, 558, 43, 95, 103, 131, 41, 273, 641, 661, 453, 738];

const SHORT: Range<u64> = 0..12;

/// Twelve seeds in order, then the ones that failed.
#[test]
fn a_client_that_reads_several_frames_a_step_converges_in_both_worlds() {
    let met = runs(SHORT.chain(FOUND), &[WorldKind::Client, WorldKind::Prediction], false);
    assert!(met.left_out > 0 && met.held > 0 && met.corrections > 0, "{met:?}");
}

/// The first four with a [`Relay`], then the seeds that once did not converge with one. In the
/// prediction world of the first two, the release ended what the step that popped it had kept of
/// the entity and left what an earlier step had. In the replicated world of the last, a change
/// of a region's table waited behind a document that a full frame of the same tick had replaced.
#[test]
fn an_entity_handed_through_two_regions_and_released_converges_in_both_worlds() {
    let met = runs((0..4).chain(FOUND_RELAYED), &[WorldKind::Client, WorldKind::Prediction], true);
    assert!(met.relayed > 0 && met.corrections > 0, "{met:?}");
}

const FOUND_RELAYED: [u64; 3] = [491, 551, 3697];

/// The same runs over [`LONG`], without a [`Relay`] and with one, by hand: one test of each for
/// the replicated world and one for each half of the prediction world's, the slower, which run
/// side by side and each end before nextest's limit on a loaded machine.
const LONG: Range<u64> = 0..1000;

#[test]
#[ignore = "1,000 seeds"]
fn a_replicated_world_that_reads_several_frames_a_step_converges_over_many_seeds() {
    runs(LONG, &[WorldKind::Client], false);
}

#[test]
#[ignore = "1,000 seeds"]
fn a_replicated_world_whose_server_relays_an_entity_converges_over_many_seeds() {
    runs(LONG, &[WorldKind::Client], true);
}

#[test]
#[ignore = "500 seeds"]
fn a_prediction_world_that_reads_several_frames_a_step_converges_over_many_seeds() {
    runs(LONG.take(500), &[WorldKind::Prediction], false);
}

#[test]
#[ignore = "500 seeds"]
fn a_prediction_world_whose_server_relays_an_entity_converges_over_many_seeds() {
    runs(LONG.take(500), &[WorldKind::Prediction], true);
}

#[test]
#[ignore = "500 seeds"]
fn a_prediction_world_that_reads_several_frames_a_step_converges_over_many_more_seeds() {
    runs(LONG.skip(500), &[WorldKind::Prediction], false);
}

#[test]
#[ignore = "500 seeds"]
fn a_prediction_world_whose_server_relays_an_entity_converges_over_many_more_seeds() {
    runs(LONG.skip(500), &[WorldKind::Prediction], true);
}

/// Frames that wait unread for longer than the predictor's ring is deep: the oldest of them
/// is for a tick it can no longer correct, so it asks for a full frame, and the world the
/// full frame rebuilds is the server's.
#[test]
fn a_wait_longer_than_the_predictors_ring_ends_with_a_full_frame() {
    let executor = executor(1);
    let mut replication = Replication::new(LayoutConfig::default(), 12, &REGIONS[..2], 7);
    replication.app.kind = WorldKind::Prediction;
    let (mut rng, mut next) = (Rng::new(7), 13);
    for n in 0..30 + DEFAULT_DEPTH + 8 {
        churn(replication.world_mut(), &mut rng, &mut next);
        replication.hold = n >= 30;
        replication.tick(&executor);
    }
    assert_eq!((replication.cuts, replication.app.asked_by_predictor), (1, 0), "the join's");
    replication.hold = false;
    calm(&mut replication, &executor, next);
    assert_eq!(replication.app.asked_by_predictor, 1, "at the step that popped them");
    assert_eq!(replication.cuts, 2);
    replication.assert_converged("behind the ring");
}
