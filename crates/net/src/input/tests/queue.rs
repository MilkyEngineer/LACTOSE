use std::collections::BTreeMap;

use lactose_core::{ErrorKind, Tick};
use lactose_input::{PlayerInput, REDUNDANT_SAMPLES, SampleHistory};
use lactose_net_host::packet::{PacketSequence, TickHeader};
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

/// The queue reaches `CAPACITY` ticks ahead of the last taken and no further, over the wrap.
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

/// What a client sends, for all it may forge, against a map of the first delivery of each
/// tick within reach.
fn forged_script(seed: u64) -> Vec<Option<TakenInput>> {
    let mut draws = Draws::new(seed);
    let mut taken = (draws.word() as u32) | 0xFFFF_FF00;
    let mut queue = InputQueue::new(Tick(taken.wrapping_add(1)));
    let mut kept = BTreeMap::new();
    let mut last = PlayerInput::IDLE;
    let mut began = None;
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
            let mut expected = 0;
            for (back, sample) in samples.iter().enumerate() {
                let ahead = tick.wrapping_sub(back as u32).wrapping_sub(taken);
                if (1..=REDUNDANT_SAMPLES as u32).contains(&ahead) {
                    let tick = taken.wrapping_add(ahead);
                    kept.entry(tick).or_insert_with(|| {
                        expected += 1;
                        *sample
                    });
                }
            }
            let sequence = draws.word() as u16;
            let count = queue.receive(&datagram(sequence, tick, samples));
            assert_eq!(count, expected, "seed {seed}, step {step}");
        }
        let skipped = if draws.below(16) == 0 { draws.below(12) as u32 } else { 0 };
        taken = taken.wrapping_add(1 + skipped);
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
    given
}

#[test]
fn a_queue_sent_anything_gives_the_first_delivery_of_each_tick() {
    let mut substitutes = 0;
    for seed in 0..if cfg!(miri) { 1 } else { 32 } {
        let given = forged_script(seed);
        assert_eq!(given, forged_script(seed), "seed {seed}: the same script, the same answers");
        substitutes += given.iter().flatten().filter(|taken| taken.sample.substituted).count();
    }
    assert!(substitutes > 0, "the scripts lose samples");
}
