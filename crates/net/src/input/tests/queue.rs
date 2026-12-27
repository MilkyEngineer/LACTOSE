use std::collections::BTreeMap;

use lactose_core::{ErrorKind, Tick};
use lactose_input::{PlayerInput, REDUNDANT_SAMPLES, SampleHistory};
use lactose_net_host::packet::{PacketSequence, TickHeader};
use lactose_net_host::wire::MAX_QUEUED_DATAGRAMS_PER_CONNECTION;
use lactose_sim::PlayerSample;

use super::super::{InputQueue, TakenInput, difference};
use super::sample;
use crate::random::Draws;
use crate::wire::InputDatagram;

/// A datagram whose samples end at `tick`, newest first.
fn datagram(sequence: u16, tick: u32, samples: Vec<PlayerInput>) -> InputDatagram {
    let sequence = PacketSequence(sequence);
    InputDatagram { header: TickHeader { sequence, tick: Tick(tick), ack: None }, samples }
}

fn received(tick: u32, sample: PlayerInput) -> PlayerSample {
    sample.to_player_sample(Tick(tick))
}

fn substituted(tick: u32, sample: PlayerInput) -> PlayerSample {
    PlayerSample { substituted: true, ..sample.substitute().to_player_sample(Tick(tick)) }
}

fn take(queue: &mut InputQueue, tick: u32) -> Option<TakenInput> {
    queue.take(Tick(tick)).expect("a tick after the last")
}

#[test]
fn a_tick_is_given_its_sample_or_a_substitute() {
    let mut queue = InputQueue::new(Tick(10));
    assert_eq!(take(&mut queue, 10), None, "nothing was received yet");
    assert_eq!(queue.applied(), None);
    let (a, b) = (sample(12, 0b11), sample(14, 0b110));
    assert_eq!(queue.receive(&datagram(0, 12, vec![a])), 1);
    assert_eq!(take(&mut queue, 11), None, "the client began at tick 12");
    assert_eq!(take(&mut queue, 12), Some(TakenInput { sample: received(12, a), margin: 0 }));
    assert_eq!(queue.applied(), Some(Tick(12)));
    assert_eq!(queue.receive(&datagram(1, 14, vec![b])), 1);
    let filled = TakenInput { sample: substituted(13, a), margin: 1 };
    assert_eq!(take(&mut queue, 13), Some(filled));
    assert_eq!(queue.applied(), Some(Tick(12)), "a substitute is no sample received");
    // The first received after a substitute has its edges against what was applied.
    let repaired = b.after_substitute(&a.substitute());
    assert_eq!((repaired.pressed.bits(), repaired.released.bits()), (0b100, 0b1));
    assert_eq!(
        take(&mut queue, 14),
        Some(TakenInput { sample: received(14, repaired), margin: 0 })
    );
    let late = TakenInput { sample: substituted(16, b), margin: -2 };
    assert_eq!(take(&mut queue, 16), Some(late));
}

/// A client whose first samples are all late is told so from the first tick it simulated:
/// with nothing reported it would stand idle at a margin of zero, which asks for nothing.
#[test]
fn a_client_that_begins_late_is_told() {
    let mut queue = InputQueue::new(Tick(10));
    let samples = |newest: u32| (0..3).map(|back| sample((newest - back) as u16, 1)).collect();
    assert_eq!(take(&mut queue, 10), None);
    queue.receive(&datagram(0, 7, samples(7)));
    queue.receive(&datagram(1, 8, samples(8)));
    let late = TakenInput { sample: substituted(11, PlayerInput::IDLE), margin: -3 };
    assert_eq!(take(&mut queue, 11), Some(late));
    assert_eq!(queue.applied(), None);
    // Its clock is moved, and the first sample in time has its edges against `IDLE`.
    queue.receive(&datagram(2, 14, samples(14)));
    let first = sample(12, 1).after_substitute(&PlayerInput::IDLE);
    assert_eq!(first.pressed.bits(), 1);
    assert_eq!(take(&mut queue, 12), Some(TakenInput { sample: received(12, first), margin: 2 }));
}

/// The second datagram overtook the first, whose sample is for a tick before any of its own.
#[test]
fn a_sample_from_before_the_first_datagram_is_given() {
    let mut queue = InputQueue::new(Tick(1));
    queue.receive(&datagram(1, 3, vec![sample(3, 0)]));
    queue.receive(&datagram(0, 1, vec![sample(1, 0)]));
    assert_eq!(take(&mut queue, 1).expect("received").sample, received(1, sample(1, 0)));
    let between = take(&mut queue, 2).expect("given before").sample;
    assert_eq!(between, substituted(2, sample(1, 0)));
}

/// A tick is taken once, ascending; a refused one changes nothing.
#[test]
fn a_tick_not_after_the_last_is_refused() {
    let mut queue = InputQueue::new(Tick(5));
    queue.receive(&datagram(0, 6, vec![sample(6, 0), sample(5, 0)]));
    assert_eq!(queue.take(Tick(4)).unwrap_err().kind(), ErrorKind::InvalidData);
    assert_eq!(take(&mut queue, 5).expect("received").sample, received(5, sample(5, 0)));
    for tick in [5, 4, 5 + (1 << 31)] {
        assert_eq!(queue.take(Tick(tick)).unwrap_err().kind(), ErrorKind::InvalidData);
    }
    assert_eq!(take(&mut queue, 6).expect("received").sample, received(6, sample(6, 0)));
}

/// The first delivery of a tick stands, and a sample is applied for no second tick and no
/// tick a second time.
#[test]
fn a_sample_delivered_again_changes_nothing() {
    let mut queue = InputQueue::new(Tick(1));
    assert_eq!(queue.receive(&datagram(0, 2, vec![sample(2, 0), sample(1, 0)])), 2);
    assert_eq!(queue.receive(&datagram(1, 2, vec![sample(77, 0), sample(78, 0)])), 0);
    assert_eq!(take(&mut queue, 1).expect("received").sample, received(1, sample(1, 0)));
    assert_eq!(queue.receive(&datagram(2, 3, vec![sample(3, 0), sample(79, 0), sample(80, 0)])), 1);
    assert_eq!(take(&mut queue, 2).expect("received").sample, received(2, sample(2, 0)));
    assert_eq!(take(&mut queue, 3).expect("received").sample, received(3, sample(3, 0)));
    let after = take(&mut queue, 4).expect("given before").sample;
    assert_eq!(after, substituted(4, sample(3, 0)));
}

/// What a server that stood still finds is all given: a datagram past the reach waits for it,
/// as many as the mailbox before the queue holds, and the one after that is not kept.
#[test]
fn what_is_past_the_reach_waits_for_it() {
    let first = u32::MAX - 20;
    let mut queue = InputQueue::new(Tick(first));
    let reach = SampleHistory::CAPACITY as u32;
    let places = MAX_QUEUED_DATAGRAMS_PER_CONNECTION as u32;
    let sent = reach + places + 1;
    for ahead in 0..sent {
        let tick = first.wrapping_add(ahead);
        let kept = queue.receive(&datagram(ahead as u16, tick, vec![sample(tick as u16, 0)]));
        assert_eq!(kept, usize::from(ahead < reach), "{ahead} ahead");
    }
    assert_eq!(queue.ahead.len(), places as usize);
    for ahead in 0..sent - 1 {
        let tick = first.wrapping_add(ahead);
        let taken = take(&mut queue, tick).expect("received");
        assert_eq!(taken.sample, received(tick, sample(tick as u16, 0)), "{ahead} ahead");
        assert_eq!(i32::from(taken.margin), (sent - 1 - ahead) as i32);
    }
    assert!(queue.ahead.is_empty());
    let last = take(&mut queue, first.wrapping_add(sent - 1)).expect("given before");
    assert!(last.sample.substituted, "the one that had no place");
}

/// A client whose clock went back samples those ticks again: what waits of the clock before
/// is not given, whether it was forged or is of a resync.
#[test]
fn a_clock_that_went_back_drops_what_waits() {
    let mut queue = InputQueue::new(Tick(1));
    for sequence in 0..4 {
        queue.receive(&datagram(sequence, 40 + u32::from(sequence), vec![sample(99, 0)]));
    }
    assert_eq!(queue.ahead.len(), 4);
    // One from before the move, overtaken by it, waits as any does.
    queue.receive(&datagram(5, 12, vec![sample(12, 0)]));
    assert_eq!(queue.ahead.len(), 1);
    queue.receive(&datagram(4, 13, vec![sample(13, 0)]));
    assert_eq!(queue.ahead.len(), 2);
    for tick in 1..=11 {
        take(&mut queue, tick);
    }
    assert_eq!(take(&mut queue, 12).expect("received").sample, received(12, sample(12, 0)));
}

/// The queue keeps samples for `CAPACITY` ticks ahead of the last taken and no further, over
/// the wrap, and what is forged for later is in the way of none.
#[test]
fn a_forged_tick_moves_nothing() {
    let last = u32::MAX - 3;
    let mut queue = InputQueue::new(Tick(last.wrapping_add(1)));
    let reach = SampleHistory::CAPACITY as u32;
    for (sequence, far) in [reach + 1, 1 << 31, (1 << 31) - 1, 0, u32::MAX].into_iter().enumerate()
    {
        let forged = datagram(sequence as u16, last.wrapping_add(far), vec![sample(99, 0)]);
        assert_eq!(queue.receive(&forged), 0, "{far} ahead");
    }
    let ticks: Vec<u32> = (1..=reach).map(|ahead| last.wrapping_add(ahead)).collect();
    let samples = ticks.iter().rev().map(|&tick| sample(tick as u16, 0)).collect();
    assert_eq!(queue.receive(&datagram(9, last.wrapping_add(reach), samples)), REDUNDANT_SAMPLES);
    assert!(queue.ahead.is_empty(), "an honest datagram ends what was forged past it");
    for tick in ticks {
        let taken = take(&mut queue, tick).expect("received");
        assert_eq!(taken.sample, received(tick, sample(tick as u16, 0)));
    }
}

/// The margin is the newest datagram's, clamped: one that arrives late does not set it, and
/// one from a clock that went back does.
#[test]
fn the_margin_is_measured_from_the_newest_datagram() {
    let mut queue = InputQueue::new(Tick(100));
    queue.receive(&datagram(1, 100, vec![sample(0, 0)]));
    queue.receive(&datagram(3, 104, vec![sample(0, 0)]));
    queue.receive(&datagram(2, 107, vec![sample(0, 0)]));
    assert_eq!(take(&mut queue, 100).expect("received").margin, 4);
    queue.receive(&datagram(4, 1_000_000, vec![sample(0, 0)]));
    assert_eq!(take(&mut queue, 101).expect("given before").margin, i8::MAX);
    queue.receive(&datagram(5, 103, vec![sample(0, 0)]));
    assert_eq!(take(&mut queue, 102).expect("given before").margin, 1);
    assert_eq!(take(&mut queue, 400).expect("given before").margin, i8::MIN);
}

/// What a client sends, for all it may forge, against a map of the first sample of each tick
/// to come within reach.
fn forged_script(seed: u64) -> (Vec<Option<TakenInput>>, usize) {
    let keep = |kept: &mut BTreeMap<u32, PlayerInput>,
                taken: u32,
                newest: u32,
                samples: &[PlayerInput]| {
        let before = kept.len();
        for (sample, back) in samples.iter().zip(0..) {
            let tick = newest.wrapping_sub(back);
            if (1..=8).contains(&difference(Tick(tick), Tick(taken))) {
                kept.entry(tick).or_insert(*sample);
            }
        }
        kept.len() - before
    };
    let mut most = 0;
    let mut draws = Draws::new(seed);
    let mut taken = (draws.word() as u32) | 0xFFFF_FF00;
    let mut queue = InputQueue::new(Tick(taken.wrapping_add(1)));
    let mut kept = BTreeMap::new();
    let mut last = PlayerInput::IDLE;
    let mut began = None;
    let mut heard = None;
    let mut waiting: Vec<(u32, Vec<PlayerInput>)> = Vec::new();
    let mut after_substitute = false;
    let mut given = Vec::new();
    for step in 0..if cfg!(miri) { 200 } else { 2_000 } {
        for _ in 0..draws.below(5) {
            let tick = match draws.below(4) {
                0 => draws.word() as u32,
                _ => taken.wrapping_add(draws.below(24) as u32).wrapping_sub(8),
            };
            let count = 1 + draws.below(REDUNDANT_SAMPLES as u64);
            let samples: Vec<_> =
                (0..count).map(|_| sample(draws.word() as u16, draws.word() as u32)).collect();
            began.get_or_insert(tick.wrapping_sub(count as u32 - 1));
            let sequence = draws.word() as u16;
            if heard.is_none_or(|heard: u16| (1..1 << 15).contains(&sequence.wrapping_sub(heard))) {
                heard = Some(sequence);
                waiting.retain(|(end, _)| difference(Tick(*end), Tick(tick)) <= 0);
            }
            let expected = keep(&mut kept, taken, tick, &samples);
            if difference(Tick(tick), Tick(taken)) > 8 && waiting.len() < 64 {
                waiting.push((tick, samples.clone()));
            }
            let count = queue.receive(&datagram(sequence, tick, samples));
            assert_eq!(count, expected, "seed {seed}, step {step}");
        }
        let skipped = if draws.below(16) == 0 { draws.below(12) as u32 } else { 0 };
        taken = taken.wrapping_add(1 + skipped);
        let before = taken.wrapping_sub(1);
        for (tick, samples) in &waiting {
            keep(&mut kept, before, *tick, samples);
        }
        waiting.retain(|(tick, _)| difference(Tick(*tick), Tick(before)) > 8);
        most = most.max(waiting.len());
        let sample = kept.get(&taken).copied();
        kept.retain(|&tick, _| difference(Tick(tick), Tick(taken)) > 0);
        let simulated = began.is_some_and(|began| difference(Tick(taken), Tick(began)) >= 0);
        let expected = if simulated || sample.is_some() || given.iter().any(Option::is_some) {
            let entry = match sample {
                Some(sample) if after_substitute => received(taken, sample.after_substitute(&last)),
                Some(sample) => received(taken, sample),
                None => substituted(taken, last),
            };
            after_substitute = sample.is_none();
            last = PlayerInput::from_sample_bytes(&entry.sample).expect("a sample's image");
            Some(entry)
        } else {
            None
        };
        let answer = take(&mut queue, taken);
        let entry = answer.as_ref().map(|taken| taken.sample.clone());
        assert_eq!(entry, expected, "seed {seed}, step {step}");
        given.push(answer);
    }
    (given, most)
}

#[test]
fn a_queue_sent_anything_gives_the_first_delivery_of_each_tick() {
    let (mut substitutes, mut waited) = (0, 0);
    for seed in 0..if cfg!(miri) { 1 } else { 32 } {
        let (given, most) = forged_script(seed);
        assert_eq!(given, forged_script(seed).0, "seed {seed}: the same script, the same answers");
        waited = waited.max(most);
        substitutes += given.iter().flatten().filter(|taken| taken.sample.substituted).count();
    }
    assert!(substitutes > 0, "the scripts lose samples");
    println!("{waited} datagrams waited at the most");
    assert!(waited > 0, "and have some wait");
}
