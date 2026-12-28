//! What the client's two halves share of input and the clock, on two threads.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use super::*;
use crate::random::Draws;

/// The network half's loop beside the frame loop's, over a server whose ticks jump and whose
/// margins turn late for five seconds of every ten: each sample is taken once and in its
/// order, a frame's reading is of one state of the estimator, and no snap is told twice.
#[test]
fn the_two_halves_on_two_threads() {
    let base = Instant::now();
    // Three hundred seconds go by in one, so that the short run has every kind of pass.
    let now = move || base + base.elapsed() * if cfg!(miri) { 1 } else { 300 };
    let frames: u32 = if cfg!(miri) { 60 } else { 60_000 };
    let (mut session, shared) = session();
    let over = Arc::new(AtomicBool::new(false));
    let network = {
        let over = Arc::clone(&over);
        thread::spawn(move || {
            let mut steering = Steering::new(ClockConfig::default(), 60);
            let (mut samples, mut moves, mut observed) = (Vec::new(), 0, 0);
            let mut draws = Draws::new(5);
            let (mut sequence, mut tick, mut acks) = (PacketSequence::default(), 0, None);
            loop {
                // Read before the mailbox is taken: what was given before it was set is there.
                let is_last = over.load(Ordering::Acquire);
                let now = now();
                for entry in shared.to_network.take() {
                    match entry {
                        ToNetwork::Sample { tick, sample } => {
                            samples.push(tick.0);
                            steering.sample(tick, sample);
                        }
                        ToNetwork::Moved => {
                            moves += 1;
                            steering.moved();
                        }
                    }
                }
                let mut bytes = Vec::new();
                if steering.datagram(now, None, &mut bytes) {
                    let parsed = parse_from_client(&bytes);
                    let Ok(FromClient::Input(input)) = parsed else { panic!("input") };
                    acks = Some(AckField::received(acks, input.header.sequence));
                }
                let elapsed = (now.duration_since(base).as_secs_f64() * 60.0) as u32;
                let jumped = elapsed + elapsed / 400 % 2 * 60;
                if jumped != tick {
                    (tick, sequence) = (jumped, sequence.next());
                    let header = TickHeader { sequence, tick: Tick(tick), ack: acks };
                    let late = if (elapsed / 300).is_multiple_of(2) { 1 } else { -20 };
                    let margin = draws.below(3) as i8 + late;
                    steering.observe(now, &state(header, margin), &shared.clock);
                    observed += 1;
                }
                if is_last {
                    let snaps = shared.clock.read().map_or(0, |estimator| estimator.snaps());
                    return (samples, moves, observed, snaps);
                }
                thread::yield_now();
            }
        })
    };
    let mut told = 0;
    for frame in 1..=frames {
        session.input(Tick(frame), PlayerInput::IDLE);
        if let Some(ClockReading { estimate, received }) = session.clock(now()) {
            told += u32::from(estimate.snap);
            // The estimate's is the received time and half the round trip, rounded.
            let ahead = estimate.server_tick.0.wrapping_sub(received.tick.0) as i32;
            assert!(ahead >= 0, "{estimate:?} beside {received:?}");
        }
        if frame.is_multiple_of(8) {
            thread::yield_now();
        }
    }
    over.store(true, Ordering::Release);
    let (samples, moves, observed, snaps) = network.join().expect("the network half");
    println!("{observed} observed, {snaps} snaps decided, {told} told");
    assert_eq!(samples, (1..=frames).collect::<Vec<_>>(), "each once and in its order");
    assert_eq!(moves, told, "the network half hears of each it told");
    assert!(told <= snaps);
    assert!(observed > 0);
}
