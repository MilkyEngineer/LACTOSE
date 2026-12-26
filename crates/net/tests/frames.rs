//! The one zstd frame a message to a client travels as: its bytes, pinned so that every
//! target that runs this file (aarch64 here, x86-64 in CI) must produce them on a context
//! that has compressed other messages before; and what a client makes of a frame no
//! server wrote. None of it runs under Miri, which cannot call zstd.

use lactose_core::{ErrorKind, xxh64};
use lactose_net::wire::{Compressor, expand};
use lactose_net_host::wire::{MAX_EXPANDED_MESSAGE_BYTES, MAX_MESSAGE_BYTES};

fn xorshift(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

/// Bytes as a full frame has them: rows of one shape, some of whose fields are the same in
/// every row, some nearly and some not at all. Integers alone make them, so they are the
/// same on every target.
fn rows(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed;
    let mut bytes = Vec::with_capacity(len + 64);
    let mut row = 0_u64;
    while bytes.len() < len {
        row += 1;
        bytes.extend((row as u16).to_le_bytes());
        bytes.extend(1_u16.to_le_bytes());
        bytes.extend(0x5bd1_e995_7b21_c0de_u64.to_le_bytes());
        bytes.extend((row / 40).to_le_bytes());
        bytes.extend((xorshift(&mut state) as u32 & 0xf_ffff).to_le_bytes());
        bytes.extend([0; 20]);
        bytes.extend(xorshift(&mut state).to_le_bytes());
    }
    bytes.truncate(len);
    bytes
}

/// Bytes nothing compresses.
fn noise(len: usize) -> Vec<u8> {
    let mut state = 0x9E37_79B9_7F4A_7C15;
    let words = std::iter::repeat_with(|| xorshift(&mut state).to_le_bytes());
    let mut bytes: Vec<u8> = words.take(len.div_ceil(8)).flatten().collect();
    bytes.truncate(len);
    bytes
}

/// The length and the hash of the frame of [`rows`] of each length: one block, several,
/// and a message as large as a join's.
const GOLDEN: [(usize, usize, u64); 4] = [
    (100, 55, 13_321_002_380_674_369_458),
    (20_000, 4_990, 5_682_014_445_561_486_992),
    (230_000, 66_515, 3_922_419_181_894_454_623),
    (3_000_000, 872_613, 3_827_232_737_356_528_521),
];

/// The whole of the smallest frame.
const GOLDEN_BYTES: [u8; 55] = [
    40, 181, 47, 253, 32, 100, 117, 1, 0, 20, 2, 1, 0, 1, 0, 222, 192, 33, 123, 149, 233, 209, 91,
    0, 65, 32, 2, 0, 65, 20, 1, 12, 6, 65, 0, 16, 2, 41, 38, 6, 37, 128, 93, 85, 4, 0, 224, 27, 87,
    37, 7, 80, 194, 5, 95,
];

#[test]
#[cfg_attr(miri, ignore = "zstd")]
fn a_message_has_one_frame_whatever_the_context_compressed_before_it() {
    let mut used = Compressor::new().expect("a context");
    let before = [rows(3_000_000, 5), noise(200_000), rows(1, 5), Vec::new(), rows(50_000, 6)];
    let mut found = Vec::new();
    for ((len, ..), seed) in GOLDEN.into_iter().zip(1..) {
        let message = rows(len, seed);
        let fresh = Compressor::new().expect("a context").compress(&message).expect("under");
        for other in &before {
            used.compress(other).expect("under its cap");
            let frame = used.compress(&message).expect("under its cap");
            assert_eq!(frame, fresh, "{len} after {}", other.len());
        }
        assert_eq!(expand(&fresh).expect("a server's frame"), message);
        found.push((len, fresh.len(), xxh64(&fresh, 0)));
    }
    assert_eq!(found, GOLDEN);
    let frame = used.compress(&rows(GOLDEN[0].0, 1)).expect("under its cap");
    assert_eq!(frame[..], GOLDEN_BYTES);
}

/// Magic, then a descriptor that says one segment and a stated size, and none of a
/// checksum, a dictionary and the bits that are never set.
#[test]
#[cfg_attr(miri, ignore = "zstd")]
fn a_frame_states_its_size_and_carries_no_checksum_and_no_dictionary() {
    let mut compressor = Compressor::new().expect("a context");
    for len in [0, 1, 255, 256, 70_000, MAX_EXPANDED_MESSAGE_BYTES] {
        let mut message = rows(len.min(70_000), 3);
        message.resize(len, 0);
        let frame = compressor.compress(&message).expect("under its cap");
        assert_eq!(frame[..4], [0x28, 0xb5, 0x2f, 0xfd]);
        assert_eq!(frame[4] & 0x1f, 0, "{:#x}", frame[4]);
        assert_eq!(stated(&frame), len as u64);
        assert_eq!(expand(&frame).expect("a server's frame"), message);
    }
}

#[test]
#[cfg_attr(miri, ignore = "zstd")]
fn a_message_past_either_cap_is_refused_and_the_next_is_compressed_as_ever() {
    let mut compressor = Compressor::new().expect("a context");
    let long = vec![0; MAX_EXPANDED_MESSAGE_BYTES + 1];
    let error = compressor.compress(&long).expect_err("longer than a client expands");
    assert_eq!(error.kind(), ErrorKind::InvalidData);
    let error = compressor.compress(&noise(MAX_MESSAGE_BYTES)).expect_err("longer than a message");
    assert_eq!(error.kind(), ErrorKind::ResourceExhausted);
    let frame = compressor.compress(&noise(MAX_MESSAGE_BYTES - 100)).expect("just under");
    assert!(frame.len() > MAX_MESSAGE_BYTES - 100 && frame.len() <= MAX_MESSAGE_BYTES);
    let (len, frame_len, hash) = GOLDEN[1];
    let frame = compressor.compress(&rows(len, 2)).expect("under its cap");
    assert_eq!((frame.len(), xxh64(&frame, 0)), (frame_len, hash));
}

// ---- What no server writes ----

fn refused(frame: &[u8], what: &str) {
    let error = expand(frame).err().unwrap_or_else(|| panic!("expanded {what}"));
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{what}");
}

/// Where a frame states its size: after the descriptor, and after the window's byte if the
/// frame is not one segment.
fn size_at(frame: &[u8]) -> usize {
    if frame[4] & 0x20 == 0 { 6 } else { 5 }
}

/// The size a frame states, in as many bytes as the descriptor's top two bits say, two of
/// which count from 256.
fn stated(frame: &[u8]) -> u64 {
    let field = &frame[size_at(frame)..];
    match frame[4] >> 6 {
        0 => field[0].into(),
        1 => u64::from(u16::from_le_bytes(field[..2].try_into().expect("two"))) + 256,
        _ => u32::from_le_bytes(field[..4].try_into().expect("four")).into(),
    }
}

/// The same frame stating another size.
fn stating(frame: &[u8], size: u32) -> Vec<u8> {
    assert_eq!(frame[4] >> 6, 2, "a size of four bytes");
    let (mut frame, at) = (frame.to_vec(), size_at(frame));
    frame[at..at + 4].copy_from_slice(&size.to_le_bytes());
    assert_eq!(stated(&frame), size.into());
    frame
}

/// A frame of `message` under another setting than the wire's.
fn frame_with(message: &[u8], set: zstd::zstd_safe::CParameter) -> Vec<u8> {
    let mut context = zstd::bulk::Compressor::new(3).expect("a context");
    context.set_parameter(set).expect("a setting");
    context.compress(message).expect("a frame")
}

#[test]
#[cfg_attr(miri, ignore = "zstd")]
fn a_frame_that_lies_or_is_not_one_frame_is_refused() {
    use zstd::zstd_safe::CParameter::{ChecksumFlag, ContentSizeFlag};
    let message = rows(200_000, 7);
    let frame = Compressor::new().expect("a context").compress(&message).expect("a frame");
    assert_eq!(expand(&stating(&frame, 200_000)).expect("what it holds"), message);
    for size in [0, 1, 199_999, 200_001, MAX_EXPANDED_MESSAGE_BYTES as u32] {
        refused(&stating(&frame, size), "a frame that states another size");
    }
    for size in [MAX_EXPANDED_MESSAGE_BYTES as u32 + 1, u32::MAX] {
        refused(&stating(&frame, size), "a frame that states more than the cap");
    }
    refused(&frame_with(&message, ContentSizeFlag(false)), "a frame that states no size");
    refused(&frame_with(&message, ChecksumFlag(true)), "a checksum");
    refused(&[&frame[..], &[0]].concat(), "a byte after the frame");
    refused(&[&frame[..], &frame[..]].concat(), "two frames");
    refused(&[&[0x50, 0x2a, 0x4d, 0x18, 0, 0, 0, 0], &frame[..]].concat(), "a skippable frame");
    refused(&[0x50, 0x2a, 0x4d, 0x18, 0, 0, 0, 0], "a skippable frame alone");
    refused(&[&frame[..], &[0x50, 0x2a, 0x4d, 0x18, 0, 0, 0, 0]].concat(), "one after the frame");
    refused(&[], "nothing");
    for len in [1, 4, 5, 8, 9, 100, frame.len() - 1] {
        refused(&frame[..len], "a frame cut short");
    }
    for bit in 0..5 {
        let mut frame = frame.to_vec();
        frame[4] |= 1 << bit;
        refused(&frame, "a bit of the descriptor a server never sets");
    }
    // The bits alone shift every field after them. With the ID they announce written as
    // zero, which names no dictionary, zstd expands the frame: the refusal is this crate's.
    for (bits, len) in [(1, 1), (2, 2), (3, 4)] {
        let (mut named, at) = (frame.to_vec(), size_at(&frame));
        named[4] |= bits;
        named.splice(at..at, vec![0; len]);
        let expanded = zstd::bulk::decompress(&named, message.len()).expect("one of zstd's");
        assert!(expanded == message);
        refused(&named, "a dictionary's ID of zero");
    }
}

/// A frame of a few bytes that expands to the cap is a frame like any other, and one that
/// expands past it is refused, stated or not.
#[test]
#[cfg_attr(miri, ignore = "zstd")]
fn a_frame_expands_to_the_cap_and_no_further() {
    let zeroes = vec![0; MAX_EXPANDED_MESSAGE_BYTES];
    let frame = Compressor::new().expect("a context").compress(&zeroes).expect("a frame");
    assert!(frame.len() < 1_000, "{}", frame.len());
    assert!(expand(&frame).expect("at the cap") == zeroes);
    let past = zstd::bulk::compress(&vec![0; MAX_EXPANDED_MESSAGE_BYTES + 1], 3).expect("a frame");
    refused(&past, "a frame past the cap");
    refused(&stating(&past, MAX_EXPANDED_MESSAGE_BYTES as u32), "one that lies about it");
}
