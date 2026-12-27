use std::time::{Duration, Instant};

use lactose_core::Tick;
use lactose_input::{PlayerInput, REDUNDANT_SAMPLES};
use lactose_net_host::packet::{AckField, PacketSequence};

use super::super::InputSender;
use super::sample;
use crate::wire::{FromClient, InputDatagram, parse_from_client};

fn yaws(datagram: &InputDatagram) -> Vec<u16> {
    datagram.samples.iter().map(|sample| sample.yaw.0).collect()
}

/// The next datagram of `sender`, as a server parses it.
fn next(sender: &mut InputSender, now: Instant, acks: Option<AckField>) -> InputDatagram {
    let mut bytes = Vec::new();
    let sequence = sender.datagram(now, acks, &mut bytes).expect("a sample was pushed");
    let Ok(FromClient::Input(datagram)) = parse_from_client(&bytes) else {
        panic!("not an input datagram")
    };
    assert_eq!(datagram.header.sequence, sequence);
    assert_eq!(datagram.header.ack, acks);
    datagram
}

fn ack(latest: u16) -> AckField {
    AckField { latest: PacketSequence(latest), bits: 0 }
}

#[test]
fn a_datagram_carries_the_newest_samples_down_from_the_newest_tick() {
    let now = Instant::now();
    let mut sender = InputSender::new();
    assert_eq!(sender.datagram(now, None, &mut Vec::new()), None);
    assert!(!sender.has_new());
    for tick in 0..12_u16 {
        sender.push(Tick(u32::from(tick)), sample(tick, 0));
        assert!(sender.has_new());
        // The first sample of a tick is the one that was simulated.
        sender.push(Tick(u32::from(tick)), sample(999, 0));
        let datagram = next(&mut sender, now, Some(ack(tick)));
        assert_eq!(datagram.header.sequence, PacketSequence(tick));
        assert_eq!(datagram.header.tick, Tick(u32::from(tick)));
        let oldest = (tick + 1).saturating_sub(REDUNDANT_SAMPLES as u16);
        assert_eq!(yaws(&datagram), (oldest..=tick).rev().collect::<Vec<_>>());
        assert!(!sender.has_new(), "it was sent");
    }
    let before = vec![7; 3];
    let mut out = before.clone();
    sender.datagram(now, None, &mut out).expect("the same samples again");
    assert_eq!(out[..3], before, "a datagram is appended");
}

#[test]
fn the_ticks_wrap() {
    let now = Instant::now();
    let mut sender = InputSender::new();
    for tick in 0..4_u16 {
        sender.push(Tick(u32::MAX.wrapping_add(u32::from(tick))), sample(tick, 0));
    }
    let datagram = next(&mut sender, now, None);
    assert_eq!(datagram.header.tick, Tick(2));
    assert_eq!(yaws(&datagram), [3, 2, 1, 0]);
}

/// A jump ahead leaves a gap: what lies before it is not consecutive with what follows.
#[test]
fn no_datagram_reaches_over_a_gap() {
    let now = Instant::now();
    let mut sender = InputSender::new();
    for tick in [1, 2, 3, 30, 31] {
        sender.push(Tick(tick), sample(tick as u16, 0));
    }
    assert_eq!(yaws(&next(&mut sender, now, None)), [31, 30]);
}

/// A clock set back sends the samples of the ticks it runs again, as they were first pushed.
#[test]
fn a_clock_that_goes_back_sends_its_ticks_again() {
    let now = Instant::now();
    let mut sender = InputSender::new();
    for tick in 1..=20 {
        sender.push(Tick(tick), sample(tick as u16, 0));
    }
    next(&mut sender, now, None);
    sender.push(Tick(17), sample(999, 0));
    assert!(sender.has_new());
    let datagram = next(&mut sender, now, None);
    assert_eq!(datagram.header.tick, Tick(17));
    assert_eq!(yaws(&datagram), [17, 16, 15, 14, 13], "the held ones, the first for tick 17");
    // Further back than anything held.
    sender.push(Tick(4), sample(4, 0));
    sender.push(Tick(5), sample(5, 0));
    let datagram = next(&mut sender, now, None);
    assert_eq!((datagram.header.tick, yaws(&datagram)), (Tick(5), vec![5, 4]));
}

#[test]
fn a_round_trip_is_measured_once_less_what_the_server_held() {
    let start = Instant::now();
    let at = |millis| start + Duration::from_millis(millis);
    let mut sender = InputSender::new();
    sender.push(Tick(1), PlayerInput::IDLE);
    for sent in 0..3 {
        next(&mut sender, at(sent * 10), None);
    }
    assert_eq!(sender.round_trip(at(100), ack(3), 0), None, "never sent");
    assert_eq!(sender.round_trip(at(100), ack(1), 20), Some(Duration::from_millis(70)));
    assert_eq!(sender.round_trip(at(130), ack(1), 20), None, "measured already");
    assert_eq!(sender.round_trip(at(130), ack(0), 255), None, "the server counts no further");
    assert_eq!(sender.round_trip(at(30), ack(2), 254), Some(Duration::ZERO), "a server that lies");
}

#[test]
fn the_last_256_datagrams_are_remembered_over_the_wrap() {
    let start = Instant::now();
    let mut sender = InputSender::new();
    sender.push(Tick(1), PlayerInput::IDLE);
    sender.next = PacketSequence(u16::MAX - 69);
    let mut newest = sender.next;
    for _ in 0..330 {
        newest = sender.datagram(start, None, &mut Vec::new()).expect("a sample was pushed");
    }
    assert_eq!(newest, PacketSequence(259));
    let later = start + Duration::from_secs(1);
    let measured = |sender: &mut InputSender, latest| sender.round_trip(later, ack(latest), 0);
    assert_eq!(measured(&mut sender, 3), None, "the 257th");
    assert_eq!(measured(&mut sender, 4), Some(Duration::from_secs(1)));
    assert_eq!(measured(&mut sender, 259), Some(Duration::from_secs(1)));
    assert_eq!(measured(&mut sender, 260), None, "never sent");
}

/// The server's margin tells of the client's ticks from the first datagram acknowledged
/// after they began or jumped, and that one datagram is left out too.
#[test]
fn a_margin_from_before_a_jump_is_not_told() {
    let now = Instant::now();
    let mut sender = InputSender::new();
    sender.push(Tick(1), PlayerInput::IDLE);
    next(&mut sender, now, None);
    assert_eq!(sender.margin(None, 1), None, "nothing is acknowledged");
    assert_eq!(sender.margin(Some(ack(0)), 1), None, "the first that is");
    assert_eq!(sender.margin(Some(ack(0)), 1), Some(1));
    sender.push(Tick(2), PlayerInput::IDLE);
    next(&mut sender, now, None);
    assert_eq!(sender.margin(Some(ack(1)), 2), Some(2), "the next tick is no jump");
    for jump in [40, 20] {
        sender.push(Tick(jump), PlayerInput::IDLE);
        let sent = next(&mut sender, now, None).header.sequence.0;
        next(&mut sender, now, None);
        assert_eq!(sender.margin(Some(ack(sent - 1)), -20), None, "from before it");
        assert_eq!(sender.margin(Some(ack(sent + 1)), -20), None, "the first from after it");
        assert_eq!(sender.margin(Some(ack(sent + 1)), 3), Some(3));
        assert_eq!(sender.margin(Some(ack(sent - 1)), 3), Some(3), "an old one says no more");
    }
    let sent = next(&mut sender, now, None).header.sequence.0;
    sender.moved();
    assert_eq!(sender.margin(Some(ack(sent)), -20), None, "no sample of the clock moved yet");
}
