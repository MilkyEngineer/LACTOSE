//! How often an entity is sent by how far it stands from the client's own: the waits the
//! decision was made on (D204), that nothing starves under a small budget, and what the
//! packer counts of both.

use std::collections::{BTreeMap, VecDeque};

use lactose_core::{StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_math::{Scalar, Vec3};
use lactose_net_host::interest::SendBudget;
use lactose_net_host::packet::EntityHandle;
use lactose_net_host::transport::ConnectionId;

use super::hand::*;
use super::updates::{Carried, Drift, Gait, LISTED, OWN, Params, config, metres, stand, words};
use crate::pack::distance::Distance;
use crate::pack::{PackerCounters, SendCounters, WAIT_TICKS, Waits};
use crate::wire::StateDatagram;

/// A client whose own entity, claimed, stands at the origin, and others that stay where they
/// were put.
struct Scene {
    hand: Hand,
    connection: ConnectionId,
    /// Where each of the others stands.
    others: BTreeMap<StableKey, Vec3>,
}

impl Scene {
    /// Over the components of `updates`, the listed ones left out, at the default budget.
    fn new(own: &[Row], others: &[(RegionId, Vec3)], rows: &[Row]) -> Self {
        let hand = Hand::with(config(SendBudget::default(), &LISTED));
        Self::over(hand, own, others, rows)
    }

    fn over(mut hand: Hand, own: &[Row], others: &[(RegionId, Vec3)], rows: &[Row]) -> Self {
        hand.spawn(key(OWN), R1, own);
        hand.claim(key(OWN), Some(player(1)));
        let mut standing = BTreeMap::new();
        for (&(region, at), n) in others.iter().zip(OWN + 1..) {
            hand.spawn(key(n), region, rows);
            hand.set(key(n), stand(at));
            standing.insert(key(n), at);
        }
        hand.step();
        let connection = hand.admit(1, key(OWN));
        hand.until(120, |hand| !hand.peers[&connection].states.is_empty());
        Self { hand, connection, others: standing }
    }

    /// Each entity in each state datagram, with the datagram's tick.
    fn sends(&mut self) -> Vec<(u32, StableKey)> {
        let of: BTreeMap<EntityHandle, StableKey> = {
            let entities = &self.hand.interest(self.connection).entities;
            entities.iter().map(|(&key, of)| (of.handle, key)).collect()
        };
        let states = &self.hand.peer(self.connection).states;
        let named = states.iter().flat_map(|state| {
            let handles = named(state).into_iter();
            handles.map(|handle| (state.header.tick.0, handle))
        });
        named.map(|(tick, handle)| (tick, of[&handle])).collect()
    }

    /// The waits between the sends, by distance, those that ended after `from`.
    fn waits(&mut self, from: u32) -> BTreeMap<&'static str, Vec<u32>> {
        let mut last: BTreeMap<StableKey, u32> = BTreeMap::new();
        let mut waits: BTreeMap<&'static str, Vec<u32>> = BTreeMap::new();
        for (tick, key) in self.sends() {
            let Some(before) = last.insert(key, tick) else { continue };
            let within = |metres: i32| {
                let squared = self.others[&key].length_squared();
                squared <= Scalar::from_i32(metres * metres)
            };
            let at = match key {
                own if own == super::hand::key(OWN) => "claimed",
                _ if within(8) => "close",
                _ if within(32) => "around",
                _ => "rest",
            };
            if tick > from {
                waits.entry(at).or_default().push(tick - before);
            }
        }
        waits
    }
}

/// The handles a datagram has rows or a spawn of, each once.
fn named(state: &StateDatagram) -> std::collections::BTreeSet<EntityHandle> {
    let rows = state.rows.iter().map(|row| row.handle);
    rows.chain(state.spawns.iter().map(|spawn| spawn.handle)).collect()
}

/// As the packer counts them.
fn counted(waits: &[u32]) -> Waits {
    let mut counts = Waits::default();
    for wait in waits {
        let at = WAIT_TICKS.iter().position(|most| wait <= most);
        counts[at.unwrap_or(WAIT_TICKS.len())] += 1;
    }
    counts
}

fn over(waits: &[u32], ticks: u32) -> f64 {
    waits.iter().filter(|&&wait| wait > ticks).count() as f64 / waits.len() as f64
}

fn mean(waits: &[u32]) -> f64 {
    waits.iter().map(|&wait| f64::from(wait)).sum::<f64>() / waits.len() as f64
}

/// 256 entities six metres apart, the client's own in their middle, and `more` beside it, for
/// 1,200 ticks at the default budget and no loss: every row of all of them changes at every
/// tick, of which an unclaimed one's update holds two, 80 bytes with what frames them, and
/// the client's own all five. Four of the 256 stand within eight metres.
fn plaza(more: &[Vec3]) -> (Scene, u32) {
    let along = |n: i32| n * 6 - 45;
    let grid = (0..256).map(|n| metres(along(n % 16), 0, along(n / 16)));
    let others: Vec<(RegionId, Vec3)> =
        grid.chain(more.iter().copied()).map(|at| (R1, at)).collect();
    let rows = |tick: u32| {
        let word = u64::from(tick);
        [words::<Gait>(word), words::<Drift>(word), words::<Params>(word)]
    };
    let mut own = rows(0).to_vec();
    own.extend([words::<Carried>(0), stand(Vec3::ZERO)]);
    let mut scene = Scene::new(&own, &others, &rows(0));
    let from = scene.hand.tick;
    let others: Vec<(StableKey, Vec3)> = scene.others.iter().map(|(&key, &at)| (key, at)).collect();
    for _ in 0..1200 {
        let tick = scene.hand.tick + 1;
        // Up and down by a metre, which takes none across eight metres or thirty-two.
        let up = metres(0, i32::try_from(tick % 2).expect("small"), 0);
        for &(key, at) in &others {
            rows(tick).into_iter().for_each(|row| scene.hand.set(key, row));
            scene.hand.set(key, stand(at + up));
        }
        rows(tick).into_iter().for_each(|row| scene.hand.set(key(OWN), row));
        scene.hand.set(key(OWN), words::<Carried>(u64::from(tick)));
        scene.hand.set(key(OWN), stand(up));
        scene.hand.step();
    }
    (scene, from)
}

#[test]
fn an_entity_within_eight_metres_is_sent_every_four_ticks_and_none_waits_for_ever() {
    let (mut scene, from) = plaza(&[]);
    let waits = scene.waits(from);
    for (at, waits) in &waits {
        let (longest, count) = (waits.iter().max().expect("some"), waits.len());
        println!("{at}: {count} waits, mean {:.2}, longest {longest}", mean(waits));
    }
    let longest = |at: &str| *waits[at].iter().max().expect("some");
    println!("over four within eight metres: {:.1}%", over(&waits["close"], 4) * 100.0);
    assert!(mean(&waits["close"]) <= 4.5);
    assert!(over(&waits["close"], 4) <= 0.05);
    assert!(longest("close") <= 8);
    assert!(longest("around") <= 50);
    assert!(longest("rest") <= 180);
    assert!(longest("claimed") <= 16);

    // And the packer counted what was sent.
    let (counters, all) = (scene.hand.counters(), scene.waits(0));
    let sends = scene.sends();
    let counters = [
        ("claimed", counters.claimed),
        ("close", counters.close),
        ("around", counters.around),
        ("rest", counters.rest),
    ];
    assert_eq!(counters.iter().map(|(_, of)| of.sends).sum::<u64>(), sends.len() as u64);
    for (at, of) in counters {
        assert_eq!(of.waits, counted(&all[at]), "{at}");
    }
    assert_eq!(scene.hand.counters().close_in_crowd, Waits::default());
}

/// Past sixteen within eight metres the budget no longer keeps four ticks, and the packer
/// counts those waits apart.
#[test]
fn with_twenty_within_eight_metres_few_wait_longer_than_six_ticks() {
    let along = [-4, -1, 1, 4];
    let more: Vec<Vec3> = along.iter().flat_map(|&x| along.map(|z| metres(x, 0, z))).collect();
    let (mut scene, from) = plaza(&more);
    let close = &scene.waits(from)["close"];
    println!(
        "{} waits, mean {:.2}, over six {:.1}%",
        close.len(),
        mean(close),
        over(close, 6) * 100.0
    );
    assert!(over(close, 6) <= 0.05);
    let counters = scene.hand.counters();
    assert_eq!(counters.close_in_crowd, counted(&scene.waits(0)["close"]));
    assert_eq!(counters.close.waits, Waits::default());
}

/// What stands near takes its share from all the others: how long they then wait, by how many
/// stand within eight metres. Sixteen is the most the plan's six ticks are stated for.
#[test]
fn the_more_stand_within_eight_metres_the_longer_every_entity_waits() {
    let along = [-5, -3, -1, 1, 3, 5];
    let beside: Vec<Vec3> = along.iter().flat_map(|&x| along.map(|z| metres(x, 0, z))).collect();
    let mut before = [0.0; 3];
    for near in [4, 16, 20, 40] {
        let (mut scene, from) = plaza(&beside[..near - 4]);
        let waits = scene.waits(from);
        for (at, waits) in &waits {
            println!(
                "{near} near, {at}: mean {:.1}, longest {}, over six {:.1}%",
                mean(waits),
                waits.iter().max().expect("some"),
                over(waits, 6) * 100.0
            );
        }
        assert!(near > 16 || over(&waits["close"], 6) <= 0.05, "{near} near");
        let means = ["close", "around", "rest"].map(|at| mean(&waits[at]));
        assert!(means.iter().zip(before).all(|(mean, before)| *mean > before), "{near} near");
        before = means;
    }
}

/// The longest between two updates of one entity at a tenth of the default budget, over a
/// minute: the client's own entity stands among sixty, `near` of the others within eight
/// metres, and each changes what the same test of the regions' weights has it change.
fn longest_at_a_tenth_of_the_budget(near: usize) -> u32 {
    let along = |n: i32| n * 9 - 31;
    let place = |n: i32| metres(along(n % 8), 0, along(n / 8));
    let region = |n: i32| [R1, R2, R3][usize::try_from(n % 3).expect("small")];
    let mut others: Vec<(RegionId, Vec3)> = (0..59).map(|n| (region(n), place(n))).collect();
    let within = |at: Vec3| Distance::between(Some(Vec3::ZERO), Some(at)) == Distance::Close;
    let standing = others.iter().filter(|&&(_, at)| within(at)).count();
    let far = others.iter_mut().filter(|(_, at)| !within(*at));
    far.take(near - standing).for_each(|(_, at)| *at = metres(3, 0, 0));
    assert_eq!(others.iter().filter(|&&(_, at)| within(at)).count(), near);
    let mut hand = Hand::new(&[R1, R2, R3]);
    hand.packer.shared.config.budget.bytes_per_packet = 160;
    let mut scene = Scene::over(hand, &[count(0), stand(Vec3::ZERO)], &others, &[count(0)]);
    let from = scene.hand.tick;
    for n in 0..60 * 60 {
        for other in OWN..=OWN + 59 {
            scene.hand.set(key(other), count(n));
        }
        scene.hand.step();
    }
    let end = scene.hand.tick;
    let mut last: BTreeMap<StableKey, u32> = scene.others.keys().map(|&key| (key, from)).collect();
    last.insert(key(OWN), from);
    let mut longest = BTreeMap::new();
    for (tick, key) in scene.sends().into_iter().filter(|&(tick, _)| tick > from) {
        let wait = tick - last.insert(key, tick).expect("known");
        let held = longest.entry(key).or_insert(0);
        *held = wait.max(*held);
    }
    assert_eq!(longest.len(), 60, "every one was sent");
    let left = last.values().map(|&at| end - at).max().expect("some");
    let longest = left.max(longest.into_values().max().expect("some"));
    println!("{near} near: the longest between two updates of one entity is {longest} ticks");
    longest
}

#[test]
fn a_tenth_of_the_budget_with_four_near_updates_every_entity_within_five_seconds() {
    let longest = longest_at_a_tenth_of_the_budget(4);
    assert!(longest <= 300, "{longest} ticks");
}

#[test]
fn a_tenth_of_the_budget_with_forty_near_updates_every_entity_within_twenty_seconds() {
    let [twenty, forty] = [20, 40].map(longest_at_a_tenth_of_the_budget);
    assert!(twenty <= 660 && forty <= 1200, "{twenty} and {forty} ticks");
}

#[test]
fn a_distance_is_compared_by_its_square_and_includes_its_end() {
    let of = |x, y, z| Distance::between(Some(metres(1, 2, 3)), Some(metres(1 + x, 2 + y, 3 + z)));
    assert_eq!([of(0, 0, 0), of(8, 0, 0), of(0, 0, -8)], [Distance::Close; 3]);
    // 65 and 1,024 are the squares.
    assert_eq!([of(8, 1, 0), of(0, 32, 0)], [Distance::Around; 2]);
    assert_eq!(of(0, 32, 1), Distance::Rest);
    // One that has no place, or none that can be measured, goes by its region.
    let nowhere = Vec3::new(Scalar::NAN, Scalar::ZERO, Scalar::ZERO);
    let own = Some(Vec3::ZERO);
    assert_eq!(Distance::between(None, own), Distance::Rest);
    assert_eq!(Distance::between(own, None), Distance::Rest);
    assert_eq!(Distance::between(own, Some(nowhere)), Distance::Rest);
}

/// Steps, one entity's row of 24 bytes changing each tick, and returns what was counted.
fn stepped(hand: &mut Hand, of: StableKey, ticks: u32) -> PackerCounters {
    for _ in 0..ticks {
        let row = words::<Gait>(u64::from(hand.tick));
        hand.set(of, row);
        hand.step();
    }
    hand.counters()
}

#[test]
fn a_wait_is_counted_where_both_its_sends_fell_at_one_distance() {
    let own = [stand(Vec3::ZERO)];
    let others = [(R1, metres(3, 0, 0))];
    let mut scene = Scene::new(&own, &others, &[words::<Gait>(0)]);
    let (hand, other) = (&mut scene.hand, key(OWN + 1));
    let waits = |of: SendCounters| of.waits.iter().sum::<u64>();
    let before = stepped(hand, other, 20);
    assert!(before.close.sends > 5);
    assert_eq!(waits(before.close), before.close.sends - 1, "the first ends no wait");

    // To twenty metres and back, each time for longer than a send takes.
    for n in 0..10 {
        hand.set(other, stand(metres(if n % 2 == 0 { 20 } else { 3 }, 0, 0)));
        hand.set(other, words::<Gait>(n));
        hand.steps(3);
    }
    let after = hand.counters();
    assert_eq!((after.close.sends, after.around.sends), (before.close.sends + 5, 5));
    assert_eq!((after.close.waits, waits(after.around)), (before.close.waits, 0));

    // A full frame ends a wait uncounted, and so does the entity's end.
    let connection = scene.connection;
    hand.ask(connection);
    hand.until(120, |hand| hand.peers[&connection].frames().len() == 2);
    hand.steps(20);
    let asked = stepped(hand, other, 2);
    assert_eq!(waits(asked.close), waits(before.close));
    hand.despawn(other);
    hand.steps(20);
    hand.spawn(other, R1, &[stand(metres(3, 0, 0))]);
    hand.steps(4);
    let again = hand.counters();
    assert_eq!(again.close.sends, asked.close.sends + 1);
    assert_eq!(again.close.waits, asked.close.waits);
}

/// Whom the budget is shared with a moment later is not known now: all that stand there count.
#[test]
fn a_crowd_is_those_that_stand_there_whether_or_not_they_change() {
    for (standing, crowded) in [(15, false), (16, true)] {
        let others = vec![(R1, metres(3, 0, 0)); standing + 1];
        let own = [stand(Vec3::ZERO)];
        let mut scene = Scene::new(&own, &others, &[words::<Gait>(0)]);
        scene.hand.steps(20);
        let before = scene.hand.counters();
        let after = stepped(&mut scene.hand, key(OWN + 1), 20);
        assert_eq!(after.close.sends, before.close.sends + 10);
        assert_eq!(after.close.waits != before.close.waits, !crowded, "{standing}");
        assert_eq!(after.close_in_crowd != before.close_in_crowd, crowded, "{standing}");
    }
}

/// Where the player's entity was last is where its client is told from.
#[test]
fn a_player_whose_entity_is_gone_is_told_from_where_it_last_stood() {
    let own = [stand(metres(100, 0, 0)), words::<Gait>(0)];
    let others = [(R3, metres(104, 0, 0)), (R1, metres(0, 0, 0))];
    let mut scene = Scene::new(&own, &others, &[words::<Gait>(0)]);
    let (hand, near, far) = (&mut scene.hand, key(OWN + 1), key(OWN + 2));
    // Its last transform is the one that counts, not its first, though the atlas has no place
    // for the region it had it in.
    hand.move_to(key(OWN), RegionId(9));
    hand.set(key(OWN), stand(metres(120, 0, 0)));
    hand.step();
    hand.unset(key(OWN), stand(Vec3::ZERO).0);
    let before = stepped(hand, near, 20);
    let without = stepped(hand, near, 20);
    assert!(without.around.sends > before.around.sends + 5, "it has no transform");
    hand.despawn(key(OWN));
    let gone = stepped(hand, near, 20);
    assert!(gone.around.sends > without.around.sends + 5, "it is gone");
    assert_eq!(gone.close, before.close);
    let rest = stepped(hand, far, 20);
    assert!(rest.rest.sends > gone.rest.sends + 5);
    assert!(rest.around.sends <= gone.around.sends + 1, "the last change of the one near");
}

#[test]
fn a_player_whose_entity_never_had_a_transform_is_told_by_region_alone() {
    let others = [(R1, metres(1, 0, 0)), (R3, metres(1, 0, 0))];
    let own = [words::<Gait>(0)];
    let mut scene = Scene::new(&own, &others, &[words::<Gait>(0)]);
    // Every datagram too small for two, so that the one passed over shows by what weight.
    scene.hand.packer.shared.config.budget.bytes_per_packet = 90;
    let from = scene.hand.tick;
    let [near, far] = [key(OWN + 1), key(OWN + 2)];
    for n in 0..600 {
        scene.hand.set(near, words::<Gait>(n));
        scene.hand.set(far, words::<Gait>(n));
        scene.hand.step();
    }
    let counters = scene.hand.counters();
    assert_eq!([counters.close, counters.around], [SendCounters::default(); 2]);
    let sends = scene.sends();
    let of = |key| sends.iter().filter(|&&(tick, of)| tick > from && of == key).count();
    println!("{} of the player's region, {} of one two away", of(near), of(far));
    assert!(of(near) > of(far) * 3 && of(far) > 0);
}

/// The gain itself, once where the client acknowledges it before the next update, and then no
/// change of its value.
#[test]
fn a_listed_component_is_told_when_it_is_gained_and_its_changes_make_nothing_due() {
    let others = [(R1, metres(3, 0, 0)), (R1, metres(4, 0, 0))];
    let own = [stand(Vec3::ZERO)];
    let mut scene = Scene::new(&own, &others, &[words::<Gait>(0)]);
    let (hand, connection, one) = (&mut scene.hand, scene.connection, key(OWN + 1));
    hand.steps(20);
    let from = hand.peer(connection).states.len();
    let sends = hand.counters().close.sends;
    let handle = hand.interest(connection).entities[&one].handle;
    for n in 0..60 {
        hand.set(one, words::<Drift>(n));
        hand.step();
    }
    let rows = |hand: &mut Hand, from: usize| {
        let states = &hand.peer(connection).states[from..];
        let rows = states.iter().flat_map(|state| &state.rows);
        rows.filter(|row| row.handle == handle)
            .map(|row| (row.component.component, row.tick))
            .collect::<Vec<_>>()
    };
    let told = rows(hand, from);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].0, LISTED[0]);
    assert_eq!(hand.interest(connection).entities[&one].priority.0, 0, "it gathers no weight");
    assert_eq!(hand.counters().close.sends, sends + 1, "and takes no place");

    // Beside a change it is told of, the listed one is still left out; and a loss and a gain
    // are each told.
    for n in 0..60 {
        hand.set(one, words::<Drift>(n));
        hand.set(one, words::<Gait>(n));
        hand.step();
    }
    let told = rows(hand, from);
    assert_eq!(told.iter().filter(|(component, _)| *component == LISTED[0]).count(), 1);
    assert!(told.len() > 20);
    let from = hand.peer(connection).states.len();
    hand.unset(one, LISTED[0]);
    hand.steps(4);
    let removed = |state: &StateDatagram| state.removals.contains(&(handle, LISTED[0]));
    assert_eq!(
        hand.peer(connection).states[from..].iter().filter(|state| removed(state)).count(),
        1
    );
    hand.set(one, words::<Drift>(7));
    let gained = Tick(hand.tick + 1);
    hand.steps(4);
    assert_eq!(rows(hand, from), [(LISTED[0], gained)]);
}

/// Whatever is lost or late, the client learns of the gain: the row is in every update that is
/// packed before the packer hears of one that held it, and in none after.
#[test]
fn a_gained_row_goes_in_each_update_until_the_client_acknowledges_one_sent_since() {
    for (late, updates) in [(0, 1), (6, 4), (12, 7)] {
        let others = [(R1, metres(3, 0, 0))];
        let mut scene = Scene::new(&[stand(Vec3::ZERO)], &others, &[words::<Gait>(0)]);
        let (hand, connection, one) = (&mut scene.hand, scene.connection, key(OWN + 1));
        hand.steps(20);
        hand.peer(connection).acknowledges = false;
        let from = hand.peer(connection).states.len();
        let mut said = VecDeque::from(vec![hand.peer(connection).acks; late]);
        for n in 0..60 {
            if n == 10 {
                hand.set(one, words::<Drift>(7));
            }
            hand.set(one, words::<Gait>(n));
            hand.step();
            said.push_back(hand.peer(connection).acks);
            let acks = said.pop_front().expect("one was put");
            hand.acknowledge(connection, acks);
        }
        let states = &hand.peer(connection).states[from..];
        let holds = states
            .iter()
            .map(|state| state.rows.iter().any(|row| row.component.component == LISTED[0]));
        let told: Vec<bool> = holds.skip_while(|held| !held).collect();
        assert!(told.len() > 20);
        let held = told.iter().take_while(|held| **held).count();
        assert_eq!(held, updates, "acknowledged {late} ticks late");
        assert!(!told[held..].contains(&true), "acknowledged {late} ticks late");
    }
}
