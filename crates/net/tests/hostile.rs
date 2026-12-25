//! What a parser of this crate does with bytes nobody sent it honestly: valid datagrams
//! and messages changed by their structure, from a seed, a fixed number for each parser. No
//! input makes one panic, and none makes it ask for more memory than its cap, which the
//! tagged global allocator this binary installs counts. The crates that parse forbid
//! `unsafe`, so a read past the input is a panic; and what a parser accepts encodes to the
//! input again, so nothing came from anywhere else and a value has one encoding.
//!
//! [`attack`] is the harness: a parser is one call of it, with the inputs it accepts, its
//! cap, and what must hold of an input that parsed. Every input a parser ever failed on is
//! a line of `hostile_corpus.txt`, which each call replays first, and a failure prints the
//! line to add. The two ends of the reliable channel, which keep state from one datagram to
//! the next, are attacked beside a model of what they hold.
//!
//! `LACTOSE_HOSTILE_DATAGRAMS` sets another number than [`DATAGRAMS`]: the nightly
//! workflow's is larger, and its first inputs are the ones every run has.
//!
//! The allocator's counters are the whole process's, so each test here runs alone in one:
//! nextest gives it that, and `cargo test` only with `--test-threads=1`.
//!
//! What the harness cannot see: the memory zstd's own C code takes to expand a frame, which
//! is its fixed context and no more, since a frame is expanded into room of this crate's.

#![forbid(unsafe_code)]
// A binary that installs `TaggedAlloc` runs under Miri only with Tree Borrows
// (`crates/core/SAFETY.md`), and the crate's Miri run uses Stacked Borrows.
#![cfg(not(miri))]

mod common;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use lactose_core::{AllocTag, ErrorKind, Result, TaggedAlloc, xxh64};
use lactose_net::channel::{ChannelReceiver, ChannelSender, Direction};
use lactose_net::transport::{UdpPacket, UdpRefusal};
use lactose_net::wire::{
    ClientMessage, Compressor, Fragment, FromClient, FromServer, InputDatagram, Receipt,
    encode_end, encode_fragment, encode_input, encode_receipt, expand, parse_from_client,
};
use lactose_net_host::Handshake;
use lactose_net_host::message::{EndReason, MessageSequence};
use lactose_net_host::transport::MAX_DATAGRAM_BYTES;
use lactose_net_host::wire::{
    COOKIE_BYTES, FRAGMENT_PAYLOAD_BYTES, MAX_CREDENTIAL_BYTES, MAX_EXPANDED_MESSAGE_BYTES,
    MAX_FRAGMENTS_PER_MESSAGE, MAX_MESSAGE_BYTES, MAX_MESSAGES_IN_FLIGHT, MAX_REASSEMBLY_BYTES,
    SUBSTITUTED_WINDOW_TICKS, TRANSPORT_HEADROOM_BYTES,
};

use common::{Draws, schema};

#[global_allocator]
static ALLOCATOR: TaggedAlloc = TaggedAlloc::system();

/// How many inputs each parser is given, in the test profile and in release alike.
const DATAGRAMS: usize = 400_000;

fn datagrams() -> usize {
    std::env::var("LACTOSE_HOSTILE_DATAGRAMS")
        .map_or(DATAGRAMS, |count| count.parse().expect("a number of datagrams"))
}

/// A parser's name and an input it once failed on, in hexadecimal, a line.
const CORPUS: &str = include_str!("hostile_corpus.txt");

/// The parsers [`attack`] is called for.
const PARSERS: [&str; 6] =
    ["transport", "from_server", "from_client", "server_message", "client_message", "frame"];

/// The bytes [`AllocTag::Tools`] has asked for in all, those given back among them.
fn asked() -> u64 {
    ALLOCATOR.stats(AllocTag::Tools).total_bytes
}

/// The values a length or a count goes wrong at.
fn boundary(draws: &mut Draws) -> u64 {
    const AT: [u64; 12] =
        [0, 1, 0x7f, 0x80, 0xff, 0x100, 1199, 1200, 1201, 0x7fff, 0xffff, u64::MAX];
    AT[draws.below(AT.len())]
}

/// Changes `datagram` once by its structure; `other` is another valid one to splice from.
fn mutate(datagram: &mut Vec<u8>, other: &[u8], draws: &mut Draws) {
    let len = datagram.len();
    match draws.below(9) {
        0 => datagram.truncate(draws.below(len + 1)),
        1 => {
            let extra = draws.below(64);
            datagram.extend(draws.bytes(extra));
        }
        // A field of one, two, four or eight bytes at a value lengths go wrong at.
        2 => {
            let (width, value) = (1 << draws.below(4), boundary(draws).to_le_bytes());
            let at = draws.below(len);
            for (to, from) in datagram.iter_mut().skip(at).zip(&value[..width]) {
                *to = *from;
            }
        }
        3 => {
            let at = draws.below(len);
            if let Some(byte) = datagram.get_mut(at) {
                *byte ^= 1 << draws.below(8);
            }
        }
        // The front of one before the end of another.
        4 => {
            datagram.truncate(draws.below(len + 1));
            datagram.extend_from_slice(&other[draws.below(other.len() + 1)..]);
        }
        5 => {
            let (to, from) = (draws.range(len), draws.range(other.len()));
            datagram.splice(to, other[from].iter().copied());
        }
        6 => {
            let range = draws.range(len);
            datagram.drain(range);
        }
        7 => {
            let copy = datagram[draws.range(len)].to_vec();
            datagram.extend(copy);
        }
        // Another kind over the same body.
        _ => {
            if let (Some(kind), Some(theirs)) = (datagram.first_mut(), other.first()) {
                *kind = *theirs;
            }
        }
    }
}

/// Gives the overlay document in `message`, if there is one, the length and the hash its
/// bytes have now, so that a change inside it is met by what reads it and not by the hash.
fn seal_overlay(message: &mut [u8]) {
    let Some(start) = message.windows(4).position(|window| window == b"LOVL") else { return };
    let Some(field) = start.checked_sub(4) else { return };
    let len = u32::from_le_bytes(message[field..start].try_into().expect("four")) as usize;
    let document = &mut message[start..];
    let len = len.min(document.len());
    let Some(sealed) = len.checked_sub(8) else { return };
    let hash = xxh64(&document[..sealed], 0);
    document[sealed..len].copy_from_slice(&hash.to_le_bytes());
    message[field..start].copy_from_slice(&(len as u32).to_le_bytes());
}

fn corpus(name: &str) -> impl Iterator<Item = Vec<u8>> {
    let lines = CORPUS.lines().filter(|line| !line.starts_with('#'));
    lines.filter_map(move |line| line.strip_prefix(name)?.strip_prefix(": ")).map(|hex| {
        assert!(hex.len().is_multiple_of(2), "{hex}");
        let digits = (0..hex.len()).step_by(2).map(|at| &hex[at..at + 2]);
        digits.map(|pair| u8::from_str_radix(pair, 16).expect("two digits")).collect()
    })
}

/// Gives the parser `name` its lines of the corpus and [`datagrams`] inputs, each one of
/// `valid` changed one to four times, and answers how many of them it accepted. Panics with
/// the input for one that makes `parse` panic or ask for more bytes than `cap` says of an
/// input of its length, or that `holds` fails for: what is true of an input that parsed.
fn attack<R>(
    (name, seed): (&str, u64),
    valid: &[Vec<u8>],
    cap: impl Fn(usize) -> usize,
    parse: impl Fn(&[u8]) -> Result<R>,
    holds: impl Fn(&[u8], R),
) -> usize {
    assert!(PARSERS.contains(&name));
    let attempt = |input: &[u8]| {
        let result = catch_unwind(AssertUnwindSafe(|| {
            let scope = AllocTag::Tools.scope();
            let before = asked();
            let parsed = parse(input);
            let bytes = asked() - before;
            drop(scope);
            assert!(bytes <= cap(input.len()) as u64, "{bytes} bytes for {}", input.len());
            parsed.map(|parsed| holds(input, parsed)).is_ok()
        }));
        result.unwrap_or_else(|_| {
            let mut hex = String::new();
            input.iter().for_each(|byte| write!(hex, "{byte:02x}").expect("a string"));
            panic!("a line for hostile_corpus.txt:\n{name}: {hex}");
        })
    };
    for input in valid {
        assert!(attempt(input), "a valid one is refused: {input:02x?}");
    }
    corpus(name).for_each(|input| {
        attempt(&input);
    });
    let mut draws = Draws::new(seed);
    let mut accepted = 0;
    for _ in 0..datagrams() {
        let mut input = valid[draws.below(valid.len())].clone();
        for _ in 0..=draws.below(4) {
            let other = draws.below(valid.len());
            mutate(&mut input, &valid[other], &mut draws);
        }
        if draws.flip() {
            seal_overlay(&mut input);
        }
        accepted += usize::from(attempt(&input));
    }
    accepted
}

/// Neither all nor none, or the changes prove nothing.
fn some(accepted: usize) {
    let count = datagrams();
    assert!((count / 200..count).contains(&accepted), "{accepted} of {count}");
}

/// A line of another name would be replayed by nobody.
#[test]
fn every_line_of_the_corpus_is_some_parsers() {
    let lines = CORPUS.lines().filter(|line| !line.starts_with('#')).count();
    assert_eq!(PARSERS.map(|name| corpus(name).count()).iter().sum::<usize>(), lines);
}

// ---- The transport ----

fn transport_datagrams(seed: u64) -> Vec<Vec<u8>> {
    let mut draws = Draws::new(seed);
    let (nonce, token) = (draws.word(), draws.word());
    let mut drawn = |len| draws.bytes(len);
    let handshake = drawn(Handshake::ENCODED_LEN).try_into().expect("as many as asked");
    let handshake = Handshake::from_bytes(&handshake);
    let (cookie, payload) = (drawn(COOKIE_BYTES), drawn(MAX_DATAGRAM_BYTES));
    let credential = drawn(MAX_CREDENTIAL_BYTES);
    let mut packets = vec![
        UdpPacket::Hello { nonce },
        UdpPacket::Cookie { nonce, cookie: &cookie },
        UdpPacket::Accept { nonce, token },
        UdpPacket::Refuse { nonce, refusal: UdpRefusal::Mismatch(handshake) },
        UdpPacket::Refuse { nonce, refusal: UdpRefusal::Full },
        UdpPacket::Refuse { nonce, refusal: UdpRefusal::AddressFull },
        UdpPacket::Close { token },
    ];
    for len in [0, 16, MAX_CREDENTIAL_BYTES] {
        let credential = &credential[..len];
        packets.push(UdpPacket::Connect { nonce, cookie: &cookie, handshake, credential });
    }
    for len in [1, 100, MAX_DATAGRAM_BYTES] {
        packets.push(UdpPacket::Data { token, payload: &payload[..len] });
    }
    let encoded = |packet: &UdpPacket<'_>| {
        let mut bytes = Vec::new();
        packet.encode(&mut bytes).expect("a valid packet");
        bytes
    };
    packets.iter().map(encoded).collect()
}

/// The transport's datagrams: none allocates, one that is refused among them; what one
/// borrows lies within it, up to its end, and within the bound its field has; and it has one
/// byte form.
#[test]
fn no_datagram_breaks_the_transports_parser() {
    let parse = |bytes: &[u8]| UdpPacket::parse(bytes).map(|_| ());
    let nothing = |_| 0;
    let accepted =
        attack(("transport", 41), &transport_datagrams(40), nothing, parse, |bytes, ()| {
            let packet = UdpPacket::parse(bytes).expect("it parsed before");
            assert!(bytes.len() <= MAX_DATAGRAM_BYTES + TRANSPORT_HEADROOM_BYTES);
            // What `encode` would refuse it refuses through the parser, so the bounds are stated
            // here again.
            match packet {
                UdpPacket::Data { payload, .. } => {
                    assert!((1..=MAX_DATAGRAM_BYTES).contains(&payload.len()), "{packet:?}");
                }
                UdpPacket::Connect { credential, .. } => {
                    assert!(credential.len() <= MAX_CREDENTIAL_BYTES, "{packet:?}");
                }
                UdpPacket::Cookie { cookie, .. } => assert_eq!(cookie.len(), COOKIE_BYTES),
                _ => {}
            }
            if let UdpPacket::Data { payload: tail, .. }
            | UdpPacket::Connect { credential: tail, .. }
            | UdpPacket::Cookie { cookie: tail, .. } = packet
            {
                assert_eq!(tail.as_ptr_range().end, bytes.as_ptr_range().end);
                assert!(tail.len() < bytes.len());
            }
            let mut again = Vec::new();
            packet.encode(&mut again).expect("what parses encodes");
            assert_eq!(again, bytes, "one packet has one byte form");
        });
    some(accepted);
}

// ---- The wire ----

/// What the parse of a datagram or a message may ask for: so many bytes for each byte it was
/// given. A parser allocates for a count only once it has seen that the bytes that follow
/// could hold as many entries, so what it asks for is its entries' sizes over their least
/// lengths on the wire, and a datagram of `MAX_DATAGRAM_BYTES` is the most it is given.
const ASKED_PER_BYTE: usize = 8;
/// And the substituted ticks, which are a bit each.
const ASKED_FOR_TICKS: usize = 4 * SUBSTITUTED_WINDOW_TICKS;

fn encoded(encode: impl FnOnce(&mut Vec<u8>) -> Result<()>) -> Vec<u8> {
    let mut bytes = Vec::new();
    encode(&mut bytes).expect("a valid one");
    bytes
}

/// Fragments, receipts and ends, which go both ways. A client's message has one fragment.
fn datagrams_of_the_channel(draws: &mut Draws, fragments: usize) -> Vec<Vec<u8>> {
    let mut valid = Vec::new();
    for (index, count) in [(0, 1), (0, fragments), (fragments - 1, fragments)] {
        for len in [1, 200, FRAGMENT_PAYLOAD_BYTES] {
            let len = if index + 1 == count { len } else { FRAGMENT_PAYLOAD_BYTES };
            let (message, piece) = (MessageSequence(draws.word() as u16), draws.bytes(len));
            let (index, count) = (index as u16, count as u16);
            let fragment = Fragment { message, index, count, piece: &piece };
            valid.push(encoded(|out| encode_fragment(&fragment, out)));
        }
    }
    for reason in [EndReason::Left, EndReason::SeatTaken, EndReason::JoinEnded, EndReason::Protocol]
    {
        valid.push(encoded(|out| {
            encode_end(reason, out);
            Ok(())
        }));
    }
    valid
}

#[test]
fn no_datagram_breaks_a_clients_parser() {
    let (schema, mut draws) = (schema(), Draws::new(42));
    let mut valid = datagrams_of_the_channel(&mut draws, MAX_FRAGMENTS_PER_MESSAGE);
    for round in 0..200 {
        let state = draws.state(1 + round % 3);
        valid.push(encoded(|out| schema.encode_state(&state, out)));
        let receipt = draws.receipt(1);
        valid.push(encoded(|out| encode_receipt(&receipt, out)));
    }
    let cap = |len: usize| ASKED_FOR_TICKS + ASKED_PER_BYTE * len.min(MAX_DATAGRAM_BYTES);
    let parse = |bytes: &[u8]| schema.parse_from_server(bytes).map(|_| ());
    let accepted = attack(("from_server", 43), &valid, cap, parse, |bytes, ()| {
        assert!(bytes.len() <= MAX_DATAGRAM_BYTES);
        let again = encoded(|out| match schema.parse_from_server(bytes)? {
            FromServer::State(state) => {
                assert_eq!(schema.state_len(&state).expect("it parsed"), bytes.len());
                schema.encode_state(&state, out)
            }
            FromServer::Fragment(fragment) => {
                assert_eq!(fragment.piece.as_ptr_range().end, bytes.as_ptr_range().end);
                encode_fragment(&fragment, out)
            }
            FromServer::Receipt(receipt) => encode_receipt(&receipt, out),
            FromServer::End(reason) => {
                encode_end(reason, out);
                Ok(())
            }
        });
        assert_eq!(again, bytes, "one datagram has one byte form");
    });
    some(accepted);
}

#[test]
fn no_datagram_breaks_a_servers_parser() {
    let mut draws = Draws::new(44);
    let mut valid = datagrams_of_the_channel(&mut draws, 1);
    for _ in 0..200 {
        let input: InputDatagram = draws.input();
        valid.push(encoded(|out| encode_input(&input, out)));
        let receipt = draws.receipt(300);
        valid.push(encoded(|out| encode_receipt(&receipt, out)));
    }
    let cap = |len: usize| ASKED_PER_BYTE * len.min(MAX_DATAGRAM_BYTES);
    let parse = |bytes: &[u8]| parse_from_client(bytes).map(|_| ());
    let accepted = attack(("from_client", 45), &valid, cap, parse, |bytes, ()| {
        assert!(bytes.len() <= MAX_DATAGRAM_BYTES);
        let again = encoded(|out| match parse_from_client(bytes)? {
            FromClient::Input(input) => encode_input(&input, out),
            FromClient::Fragment(fragment) => {
                assert_eq!(fragment.piece.as_ptr_range().end, bytes.as_ptr_range().end);
                encode_fragment(&fragment, out)
            }
            FromClient::Receipt(receipt) => encode_receipt(&receipt, out),
            FromClient::End(reason) => {
                encode_end(reason, out);
                Ok(())
            }
        });
        assert_eq!(again, bytes, "one datagram has one byte form");
    });
    some(accepted);
}

fn server_messages(draws: &mut Draws, rounds: usize) -> Vec<Vec<u8>> {
    let schema = schema();
    let kinds = (0..rounds).flat_map(|_| 0..Draws::SERVER_MESSAGES);
    kinds
        .map(|which| {
            let message = draws.server_message(which);
            encoded(|out| schema.encode_message(&message, out))
        })
        .collect()
}

#[test]
fn no_message_breaks_a_clients_parser() {
    let schema = schema();
    let valid = server_messages(&mut Draws::new(46), 30);
    let cap = |len| ASKED_PER_BYTE * len;
    let parse = |bytes: &[u8]| schema.parse_message(bytes);
    let accepted = attack(("server_message", 47), &valid, cap, parse, |bytes, message| {
        let again = encoded(|out| schema.encode_message(&message, out));
        assert_eq!(again, bytes, "one message has one byte form");
    });
    some(accepted);
}

#[test]
fn no_message_breaks_a_servers_parser() {
    let mut draws = Draws::new(48);
    let kinds = (0..20).flat_map(|_| 0..Draws::CLIENT_MESSAGES);
    let valid: Vec<_> = kinds
        .map(|which| {
            let mut bytes = Vec::new();
            draws.client_message(which).encode(&mut bytes);
            bytes
        })
        .collect();
    let accepted = attack(
        ("client_message", 49),
        &valid,
        |_| 0,
        ClientMessage::parse,
        |bytes, message| {
            let mut again = Vec::new();
            message.encode(&mut again);
            assert_eq!(again, bytes, "one message has one byte form");
        },
    );
    some(accepted);
}

/// What a client was sent under the name of a frame: it asks for no more than a message
/// expands to, and what comes out goes to the parser of messages as it does in a client.
#[test]
fn no_frame_breaks_what_expands_it() {
    let (schema, mut compressor) = (schema(), Compressor::new().expect("a context"));
    let messages = server_messages(&mut Draws::new(50), 6);
    let valid: Vec<_> = messages
        .iter()
        .chain([&vec![0; 300_000], &vec![0; MAX_EXPANDED_MESSAGE_BYTES]])
        .map(|message| compressor.compress(message).expect("a frame").to_vec())
        .collect();
    let cap = |_| MAX_EXPANDED_MESSAGE_BYTES;
    let accepted = attack(("frame", 51), &valid, cap, expand, |_, message| {
        assert!(message.len() <= MAX_EXPANDED_MESSAGE_BYTES);
        // Refused or not.
        drop(schema.parse_message(&message));
    });
    some(accepted);
}

/// The size a frame states is what it is given room for, and one past the cap is given
/// none.
#[test]
fn a_frame_is_given_room_for_what_it_states_and_never_past_the_cap() {
    let asks = |frame: &[u8]| {
        let _scope = AllocTag::Tools.scope();
        let before = asked();
        let expanded = expand(frame).map(|message| message.len());
        (expanded.map_err(|error| error.kind()), asked() - before)
    };
    let zeroes = vec![0; MAX_EXPANDED_MESSAGE_BYTES];
    let frame = Compressor::new().expect("a context").compress(&zeroes).expect("a frame");
    let most = MAX_EXPANDED_MESSAGE_BYTES as u32;
    assert_eq!(asks(&frame), (Ok(MAX_EXPANDED_MESSAGE_BYTES), most.into()));
    for (stated, room) in [(0, 0), (1, 1), (most - 1, most - 1), (most + 1, 0), (u32::MAX, 0)] {
        let mut frame = frame.to_vec();
        // After the magic, the descriptor and the window's byte.
        assert_eq!(frame[6..10], most.to_le_bytes());
        frame[6..10].copy_from_slice(&stated.to_le_bytes());
        assert_eq!(asks(&frame), (Err(ErrorKind::InvalidData), room.into()), "{stated}");
    }
}

// ---- The ends of the channel ----

/// Fragments for a receiver, half of them wrong in one field, beside a model that says
/// which it must refuse and what it then holds. The receiver holds no more memory than its
/// cap and what a window of messages takes to describe.
#[test]
fn no_fragment_breaks_the_reassembly() {
    /// Each message's bitmap and its place in the window.
    const DESCRIBED: usize = MAX_MESSAGES_IN_FLIGHT * 256;
    let now = Instant::now();
    let mut draws = Draws::new(52);
    let piece = [9; FRAGMENT_PAYLOAD_BYTES + 1];
    let _scope = AllocTag::Tools.scope();
    let mut receiver = ChannelReceiver::new(Direction::ToClient);
    let empty = ALLOCATOR.stats(AllocTag::Tools).live_bytes;
    let mut most = 0;
    // For each message from `next` on, its count and the fragments held.
    let mut held: Vec<Option<(usize, BTreeSet<usize>)>> = vec![None; MAX_MESSAGES_IN_FLIGHT];
    let (mut next, mut refused, mut taken) = (65_000_u16, 0, 0);
    for sequence in 0..next {
        let message = MessageSequence(sequence);
        let whole = Fragment { message, index: 0, count: 1, piece: &[1] };
        receiver.fragment(now, whole).expect("in the window");
        receiver.take().expect("whole");
    }
    for step in 0..datagrams() {
        // A window full of what comes later leaves the first no room, which no sender that
        // keeps the rules lets happen: another connection.
        if step % 5_000 == 4_999 {
            receiver = ChannelReceiver::new(Direction::ToClient);
            (next, held) = (0, vec![None; MAX_MESSAGES_IN_FLIGHT]);
        }
        // The honest fragment, half of them one the first message lacks: of a count its
        // sequence decides, one in twenty large.
        let ahead = [0, draws.below(MAX_MESSAGES_IN_FLIGHT)][draws.below(2)];
        let message = next.wrapping_add(ahead as u16);
        let count = match (usize::from(message) + step / 5_000) % 20 {
            0 => 1 + (usize::from(message) * 37) % MAX_FRAGMENTS_PER_MESSAGE,
            other => other.div_ceil(3),
        };
        let lacked = |held: &BTreeSet<usize>| (0..count).find(|index| !held.contains(index));
        let index = match &held[ahead] {
            Some((_, held)) if ahead == 0 => lacked(held).unwrap_or(0),
            _ => draws.below(count),
        };
        let len = if index + 1 == count { 1 + draws.below(1193) } else { FRAGMENT_PAYLOAD_BYTES };
        let (mut message, mut index, mut count, mut len) = (message, index, count, len);
        match draws.below(16) {
            0 => message = boundary(&mut draws) as u16,
            1 => index = usize::from(boundary(&mut draws) as u16),
            2 => count = usize::from(boundary(&mut draws) as u16),
            3 => len = draws.below(piece.len() + 1),
            4 => message = next.wrapping_sub(1 + draws.below(40) as u16),
            5 => message = next.wrapping_add(32 + draws.below(40) as u16),
            _ => {}
        }
        let fragment = Fragment {
            message: MessageSequence(message),
            index: index as u16,
            count: count as u16,
            piece: &piece[..len],
        };
        let at = usize::from(message.wrapping_sub(next));
        let total: usize = held.iter().flatten().map(|(count, _)| count).sum();
        let last = index + 1 == count;
        let fits = (1..=MAX_FRAGMENTS_PER_MESSAGE).contains(&count)
            && index < count
            && (1..=FRAGMENT_PAYLOAD_BYTES).contains(&len)
            && (last || len == FRAGMENT_PAYLOAD_BYTES);
        let expected = match held.get(at) {
            None => true,
            Some(Some((held, _))) => fits && *held == count,
            Some(None) => fits && (total + count) * FRAGMENT_PAYLOAD_BYTES <= MAX_REASSEMBLY_BYTES,
        };
        let before = asked();
        let answer = receiver.fragment(now, fragment);
        assert!(asked() - before <= (MAX_MESSAGE_BYTES + 256) as u64, "{fragment:?}");
        assert_eq!(answer.is_ok(), expected, "step {step}: {fragment:?}, {total} held");
        refused += usize::from(!expected);
        if let Some(held) = held.get_mut(at).filter(|_| expected) {
            held.get_or_insert((count, BTreeSet::new())).1.insert(index);
        }
        let whole = |held: &Option<(usize, BTreeSet<usize>)>| {
            held.as_ref().is_some_and(|(count, held)| held.len() == *count)
        };
        if draws.below(8) == 0 {
            assert_eq!(receiver.take().is_some(), whole(&held[0]), "step {step}");
            if whole(&held[0]) {
                held.remove(0);
                held.push(None);
                next = next.wrapping_add(1);
                taken += 1;
            }
        }
        if draws.below(64) == 0 {
            let receipt = receiver.receipt();
            assert_eq!(receipt.next, MessageSequence(next));
            assert_eq!(receipt.partial.len(), held.iter().flatten().count());
            for (entry, (count, held)) in receipt.partial.iter().zip(held.iter().flatten()) {
                let bits: u32 = entry.held.iter().map(|byte| byte.count_ones()).sum();
                assert_eq!((usize::from(entry.count), bits as usize), (*count, held.len()));
            }
            // It survives its own parser.
            assert!(parse_from_client(&encoded(|out| encode_receipt(&receipt, out))).is_ok());
        }
        // The model's own memory is counted too, so the receiver's is read where it is
        // asked for: above, and here as the bytes of the messages it holds.
        let fragments: usize = held.iter().flatten().map(|(count, _)| count).sum();
        most = most.max(fragments * FRAGMENT_PAYLOAD_BYTES);
        assert!(most <= MAX_REASSEMBLY_BYTES);
    }
    assert!(refused > datagrams() / 50 && taken > datagrams() / 400, "{refused}, {taken}");
    assert!(most > MAX_REASSEMBLY_BYTES / 2, "{most}");
    drop(held);
    let live = ALLOCATOR.stats(AllocTag::Tools).live_bytes.saturating_sub(empty);
    assert!(live <= MAX_REASSEMBLY_BYTES + DESCRIBED, "{live}");
}

/// Receipts for a sender, a third of them wrong in one field: one it refuses changes
/// nothing, and one it takes reports messages in order, once each, and never one that was
/// not written whole.
#[test]
fn no_receipt_breaks_the_sender() {
    let began = Instant::now();
    let mut draws = Draws::new(53);
    let mut sender = ChannelSender::new(Direction::ToClient);
    let mut receiver = ChannelReceiver::new(Direction::ToClient);
    let (schema, mut now) = (schema(), Duration::ZERO);
    // Of each message written, from the oldest unreported, how many fragments it has and
    // which were written.
    let mut written: Vec<(usize, BTreeSet<u16>)> = Vec::new();
    let (mut oldest, mut refused, mut delivered) = (0_u16, 0, Vec::new());
    let mut out = Vec::new();
    for step in 0..datagrams() {
        now += Duration::from_micros(draws.below(40_000) as u64);
        if sender.unreported() < 40 {
            let fragments = [1, 1, 2, 3, 9, 60][draws.below(6)];
            let len = (fragments - 1) * FRAGMENT_PAYLOAD_BYTES + 1;
            sender.queue(vec![3; len].into()).expect("room");
            written.push((fragments, BTreeSet::new()));
        }
        for _ in 0..draws.below(5) {
            out.clear();
            let Some(sequence) = sender.next(began + now, &mut out) else { break };
            let FromServer::Fragment(fragment) = schema.parse_from_server(&out).expect("honest")
            else {
                panic!("not a fragment")
            };
            assert_eq!(fragment.message, sequence);
            let at = usize::from(sequence.0.wrapping_sub(oldest));
            written[at].1.insert(fragment.index);
            if draws.below(4) != 0 {
                receiver.fragment(began + now, fragment).expect("honest");
            }
        }
        while draws.flip() && receiver.take().is_some() {}
        let mut receipt = receiver.receipt();
        let wrong = draws.below(3) == 0;
        if wrong {
            break_receipt(&mut receipt, &mut draws);
        }
        // What the text says of it, from what was written: nothing past what was sent.
        let at = receipt.next.0.wrapping_sub(oldest);
        let stale = MessageSequence(oldest).after(receipt.next);
        let whole = |at: usize| written.get(at).is_some_and(|(count, sent)| sent.len() == *count);
        let honest =
            stale || ((0..at.into()).all(whole) && states_only(&receipt, oldest, &written));
        let before = (sender.unreported(), sender.due(began + now), sender.round_trip());
        delivered.clear();
        let answer = sender.receipt(began + now, &receipt, &mut delivered);
        assert_eq!(answer.is_ok(), honest, "step {step}: {receipt:?} {oldest}: {answer:?}");
        if !honest || stale {
            let after = (sender.unreported(), sender.due(began + now), sender.round_trip());
            assert_eq!((before, delivered.len()), (after, 0), "step {step}: {receipt:?}");
            refused += usize::from(!honest);
            continue;
        }
        for &sequence in &delivered {
            assert_eq!(sequence, MessageSequence(oldest), "step {step}");
            written.remove(0);
            oldest = oldest.wrapping_add(1);
        }
        assert_eq!(delivered.len(), usize::from(at), "step {step}");
        assert_eq!(sender.unreported(), written.len());
        // A receipt that lied within what was sent has parted the two ends: a connection
        // that never ends, and here both start over.
        if wrong {
            sender = ChannelSender::new(Direction::ToClient);
            receiver = ChannelReceiver::new(Direction::ToClient);
            written.clear();
            oldest = 0;
        }
    }
    assert!(refused > datagrams() / 50, "{refused}");
}

/// Changes one field of a receipt.
fn break_receipt(receipt: &mut Receipt, draws: &mut Draws) {
    let at = draws.below(receipt.partial.len());
    match (draws.below(6), receipt.partial.get_mut(at)) {
        (0, _) => receipt.next.0 = receipt.next.0.wrapping_add(draws.below(9) as u16),
        (1, _) => receipt.next.0 = draws.word() as u16,
        (2, Some(entry)) => entry.message.0 = entry.message.0.wrapping_add(draws.below(40) as u16),
        (3, Some(entry)) => entry.count = boundary(draws) as u16,
        (4, Some(entry)) => {
            let len = entry.held.len();
            entry.held[draws.below(len)] |= 1 << draws.below(8);
        }
        (5, Some(entry)) => entry.held.resize(draws.below(entry.held.len() + 2), 0xff),
        (_, None) => receipt.next.0 = receipt.next.0.wrapping_add(1),
        _ => unreachable!("six ways"),
    }
}

/// Whether every entry is of a message at or past the receipt's own next, in order, with
/// its count, and states only fragments that were written.
fn states_only(receipt: &Receipt, oldest: u16, written: &[(usize, BTreeSet<u16>)]) -> bool {
    receipt.partial.iter().all(|entry| {
        let past = usize::from(entry.message.0.wrapping_sub(receipt.next.0));
        let at = usize::from(entry.message.0.wrapping_sub(oldest));
        past < MAX_MESSAGES_IN_FLIGHT
            && written.get(at).is_some_and(|(count, sent)| {
                let bits =
                    entry.held.iter().flat_map(|byte| (0..8).map(move |bit| byte >> bit & 1));
                usize::from(entry.count) == *count
                    && entry.held.len() == count.div_ceil(8)
                    && bits.enumerate().all(|(at, bit)| bit == 0 || sent.contains(&(at as u16)))
            })
    })
}
