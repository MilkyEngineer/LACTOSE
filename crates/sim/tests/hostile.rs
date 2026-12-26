//! What the journal's reader does with bytes no encoder wrote: segments changed by their
//! structure, from a seed, a fixed number of each kind. No input makes it panic, and none
//! makes it ask for more memory than its cap ([`READ_FACTOR`]), which the tagged global
//! allocator this binary installs counts. The crate forbids `unsafe`, so a read past the
//! input is a panic; and what the reader accepts encodes to the input again, so a value has
//! one byte form. That is the encoder's own opinion of what a segment means, so every input
//! is also given to a second reader written from the text (`segments`): the two accept the
//! same inputs as the same values, and refuse the same as the same kind.
//!
//! [`attack`] is the harness. Every input the reader ever failed on is a line of
//! `hostile_corpus.txt`, which it replays first, and a failure prints the line to add.
//!
//! `LACTOSE_HOSTILE_SEGMENTS` sets another number than [`SEGMENTS`], and
//! `LACTOSE_HOSTILE_SEED` other inputs than those every run has. A failure prints the seed.
//!
//! The allocator's counters are the whole process's, so each test here runs alone in one:
//! nextest gives it that, and `cargo test` only with `--test-threads=1`.

#![forbid(unsafe_code)]
#![deny(clippy::modulo_arithmetic)]
// A binary that installs `TaggedAlloc` runs under Miri only with Tree Borrows
// (`crates/core/SAFETY.md`).
#![cfg(not(miri))]

mod segments;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::num::NonZeroU64;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use lactose_asset_api::{AssetId, AssetVersion, VersionTable};
use lactose_bundle::{Overlay, Record};
use lactose_core::{AllocTag, NetId, PlayerId, TaggedAlloc, Tick};
use lactose_ecs::{RegionId, RegionMode};
use lactose_sim::journal::{
    self, Checkpoint, Journal, JournalEnd, JournalFrame, JournalLoad, JournalReader, READ_FACTOR,
    SEGMENT_TICKS, SessionId,
};
use lactose_sim::{PlayerSample, SessionEvent, TickInput};

use segments::{Draws, read, read_by_the_text, seal};

#[global_allocator]
static ALLOCATOR: TaggedAlloc = TaggedAlloc::system();

/// How many inputs each kind of segment is given, in the test profile and in release alike.
const SEGMENTS: u64 = 100_000;

/// The session every journal here is of.
const SESSION: SessionId = SessionId(*b"hostile segments");

/// The two kinds of segment, as the corpus names them.
const KINDS: [&str; 2] = ["start", "frames"];

/// A kind and an input the reader once failed on, in hexadecimal, a line.
const CORPUS: &str = include_str!("hostile_corpus.txt");

/// A number the run sets, or `otherwise`.
#[expect(clippy::disallowed_methods, reason = "how much a test tries, and no simulation input")]
fn number(name: &str, otherwise: u64) -> u64 {
    std::env::var(name).map_or(otherwise, |number| number.parse().expect("a number"))
}

fn count() -> usize {
    number("LACTOSE_HOSTILE_SEGMENTS", SEGMENTS) as usize
}

/// Draws from a test's own seed, below 256, and the run's, so that no two runs share one.
fn drawn(own: u64) -> Draws {
    let run = number("LACTOSE_HOSTILE_SEED", 0);
    println!("LACTOSE_HOSTILE_SEED={run}");
    Draws::new(own + (run << 8))
}

/// The bytes [`AllocTag::Tools`] has asked for in all, those given back among them.
fn asked() -> u64 {
    ALLOCATOR.stats(AllocTag::Tools).total_bytes
}

fn corpus(kind: &str) -> impl Iterator<Item = Vec<u8>> {
    let lines = CORPUS.lines().filter(|line| !line.starts_with('#'));
    lines.filter_map(move |line| line.strip_prefix(kind)?.strip_prefix(": ")).map(|hex| {
        assert!(hex.len().is_multiple_of(2), "{hex}");
        let digits = (0..hex.len()).step_by(2).map(|at| &hex[at..at + 2]);
        digits.map(|pair| u8::from_str_radix(pair, 16).expect("two digits")).collect()
    })
}

/// A line of another name would be replayed by nobody.
#[test]
fn every_line_of_the_corpus_is_of_some_kind() {
    let lines = CORPUS.lines().filter(|line| !line.starts_with('#')).count();
    assert_eq!(KINDS.map(|kind| corpus(kind).count()).iter().sum::<usize>(), lines);
}

/// The values a length or a count goes wrong at.
fn boundary(draws: &mut Draws) -> u64 {
    const AT: [u64; 14] =
        [0, 1, 2, 3, 59, 60, 61, 0x7f, 0xff, 0x4000, 0x4001, 0x7fff_ffff, 0xffff_ffff, u64::MAX];
    AT[draws.below(AT.len())]
}

/// Changes `segment` once by its structure; `other` is another valid one to splice from.
fn mutate(segment: &mut Vec<u8>, other: &[u8], draws: &mut Draws) {
    let len = segment.len();
    // The prelude is a small part and has rules of its own, so half of the places are there.
    let place = |draws: &mut Draws| {
        if draws.below(4) == 0 { draws.below(len.min(64)) } else { draws.below(len) }
    };
    match draws.below(8) {
        0 => segment.truncate(draws.below(len + 1)),
        1 => {
            let extra = draws.below(64);
            segment.extend(draws.bytes(extra));
        }
        // A field of one, two, four or eight bytes at a value lengths go wrong at.
        2 | 3 => {
            let (width, value) = (1 << draws.below(4), boundary(draws).to_le_bytes());
            let at = place(draws);
            for (to, from) in segment.iter_mut().skip(at).zip(&value[..width]) {
                *to = *from;
            }
        }
        4 | 5 => {
            let at = place(draws);
            if let Some(byte) = segment.get_mut(at) {
                *byte ^= 1 << draws.below(8);
            }
        }
        6 => {
            let (to, from) = (draws.range(len), draws.range(other.len()));
            segment.splice(to, other[from].iter().copied());
        }
        _ => {
            // The same bytes twice, or not at all.
            let range = draws.range(len);
            if draws.flip() {
                let copy = segment[range.clone()].to_vec();
                segment.splice(range.end..range.end, copy);
            } else {
                segment.drain(range);
            }
        }
    }
}

/// Gives an overlay document in `segment`, if there is one, the length and the hash its
/// bytes have now, so that a change inside it is met by what reads it and not by the hash.
fn seal_overlay(segment: &mut [u8]) {
    let Some(start) = segment.windows(4).position(|window| window == b"LOVL") else { return };
    let Some(field) = start.checked_sub(8) else { return };
    let len = u64::from_le_bytes(segment[field..start].try_into().expect("eight"));
    let document = &mut segment[start..];
    let len = usize::try_from(len).unwrap_or(usize::MAX).min(document.len());
    let Some(sealed) = len.checked_sub(8) else { return };
    let hash = lactose_core::xxh64(&document[..sealed], 0);
    document[sealed..len].copy_from_slice(&hash.to_le_bytes());
    segment[field..start].copy_from_slice(&(len as u64).to_le_bytes());
}

/// Gives the reader the corpus's lines of `kind` and [`count`] inputs, each one of `valid`
/// changed one to four times and mostly sealed again, after `before`; answers how many of
/// the last it read. `extra` is what it may ask for beside [`READ_FACTOR`]'s share, and
/// `again` writes the segment back from what was read of it.
fn attack(
    (kind, seed): (&str, u64),
    before: &[Vec<u8>],
    valid: &[Vec<u8>],
    extra: usize,
    again: impl Fn(&Journal, bool) -> Vec<u8>,
) -> usize {
    assert!(KINDS.contains(&kind));
    let attempt = |input: &[u8]| {
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut reader = JournalReader::new();
            for segment in before {
                reader.give(Some(segment)).expect("a valid one");
            }
            let scope = AllocTag::Tools.scope();
            let start = asked();
            let taken = reader.give(Some(input)).is_ok();
            let bytes = asked() - start;
            drop(scope);
            let cap = READ_FACTOR * input.len() + extra;
            assert!(bytes <= cap as u64, "{bytes} bytes for {}", input.len());

            let files: Vec<_> = before.iter().cloned().chain([input.to_vec()]).map(Some).collect();
            let answer = read(&files);
            assert_eq!(answer.is_ok(), taken);
            assert_eq!(answer, read_by_the_text(&files), "what the text says");
            let Ok((journal, end)) = answer else { return false };
            let read_it = match end {
                JournalEnd::Foreign { .. } => false,
                JournalEnd::Stopped => true,
                JournalEnd::Missing { number } => number as usize == files.len(),
            };
            if read_it {
                let last = end == JournalEnd::Stopped;
                assert_eq!(again(&journal, last), input, "one segment has one byte form");
            }
            read_it
        }));
        result.unwrap_or_else(|_| {
            let mut hex = String::new();
            input.iter().for_each(|byte| write!(hex, "{byte:02x}").expect("a string"));
            panic!("a line for hostile_corpus.txt:\n{kind}: {hex}");
        })
    };
    for input in valid {
        assert!(attempt(input), "a valid one is refused");
    }
    corpus(kind).for_each(|input| {
        attempt(&input);
    });
    let mut draws = drawn(seed);
    let mut accepted = 0;
    for _ in 0..count() {
        let mut input = valid[draws.below(valid.len())].clone();
        for _ in 0..=draws.below(3) {
            let other = draws.below(valid.len());
            mutate(&mut input, &valid[other], &mut draws);
        }
        if draws.flip() {
            seal_overlay(&mut input);
        }
        if draws.below(8) != 0 {
            seal(&mut input);
        }
        accepted += usize::from(attempt(&input));
    }
    // Neither all nor none, or the changes prove nothing.
    assert!((count() / 200..count()).contains(&accepted), "{accepted} of {}", count());
    accepted
}

#[test]
fn no_first_segment_breaks_the_reader() {
    let mut draws = drawn(1);
    let valid: Vec<_> = (0..200)
        .map(|_| {
            let (header, tick) = (draws.header(SESSION), Tick(draws.short()));
            journal::encode_start(&header, &draws.checkpoint(tick)).expect("a valid one")
        })
        .collect();
    let again = |journal: &Journal, _| {
        journal::encode_start(&journal.header, &journal.checkpoint).expect("it was read")
    };
    attack(("start", 2), &[], &valid, 1024, again);
}

/// Segment two, after a start and a segment of sixty ticks: its chain, its first tick and
/// its number all have something to disagree with.
#[test]
fn no_later_segment_breaks_the_reader() {
    let mut draws = drawn(3);
    let journal = draws.journal(SESSION, 1, 0);
    let before = segments::segments(&journal)[..2].to_vec();
    let previous = journal::segment_checksum(&before[1]).expect("a segment");
    let first = journal.checkpoint.tick.0 + SEGMENT_TICKS + 1;
    let encode = |frames: &[JournalFrame], last| {
        journal::encode_frames(SESSION, 2, previous, Tick(first), frames, last)
            .expect("a valid one")
    };
    // Mostly short, so that a change is often of a field of every kind.
    let valid: Vec<_> = (0..200)
        .map(|round| {
            let count = if round % 20 == 0 { SEGMENT_TICKS } else { round % 6 };
            let frames: Vec<_> =
                (0..count).map(|offset| draws.frame(Tick(first + offset))).collect();
            encode(&frames, count < SEGMENT_TICKS || draws.flip())
        })
        .collect();
    // The journal's list of frames, doubled from the sixty it held.
    let frames = 2 * SEGMENT_TICKS as usize * size_of::<JournalFrame>();
    let again = |journal: &Journal, last| encode(&journal.frames[SEGMENT_TICKS as usize..], last);
    attack(("frames", 4), &before, &valid, frames + 1024, again);
}

/// The dearest segments there are for their length: maps of the smallest entries, which no
/// change at random builds.
#[test]
fn the_dearest_segments_stay_under_the_cap() {
    let cost = |before: &[Vec<u8>], segment: &[u8]| {
        let mut reader = JournalReader::new();
        for segment in before {
            reader.give(Some(segment)).expect("a valid one");
        }
        let scope = AllocTag::Tools.scope();
        let start = asked();
        reader.give(Some(segment)).expect("a valid one");
        let bytes = asked() - start;
        drop(scope);
        let factor = bytes as f64 / segment.len() as f64;
        assert!(factor <= READ_FACTOR as f64, "{factor}");
        factor
    };
    let mut draws = drawn(5);
    let header = draws.header(SESSION);
    let empty = Checkpoint::start(Tick(0), NonZeroU64::MIN);
    let many = 20_000;
    let start = |name: &str, change: &dyn Fn(&mut Checkpoint)| {
        let mut checkpoint = empty.clone();
        change(&mut checkpoint);
        let segment = journal::encode_start(&header, &checkpoint).expect("a valid one");
        println!("{name}: {:.2}", cost(&[], &segment));
    };
    start("a set of regions a player", &|checkpoint| {
        let one = |player| (PlayerId(player), BTreeSet::from([RegionId(1)]));
        checkpoint.session.readiness = (0..many).map(one).collect();
    });
    start("no region a player", &|checkpoint| {
        let none = |player| (PlayerId(player), BTreeSet::new());
        checkpoint.session.readiness = (0..many).map(none).collect();
    });
    start("requested regions", &|checkpoint| {
        checkpoint.session.requested = (0..many.into()).map(RegionId).collect();
    });
    start("empty services", &|checkpoint| {
        checkpoint.services = (0..many.into()).map(|key| (key, Vec::new())).collect();
    });
    let overlay = |record: &dyn Fn(u64) -> Record| {
        let overlay = Overlay::new(1, [], (1..many.into()).map(record)).expect("valid records");
        JournalLoad {
            seed: 0,
            mode: RegionMode::Simulated,
            baseline_hash: 1,
            overlay: Some(Arc::new(overlay)),
            resources: Vec::new(),
            transient_resources: Vec::new(),
            assets: None,
        }
    };
    let destroys = overlay(&|id| Record::Destroy { id: NetId::cooked(id) });
    let spawns = overlay(&|id| Record::Spawn {
        id: NetId::from_bits(id).expect("not zero"),
        components: Vec::new(),
    });
    for (name, load) in [("destroyed rows", destroys), ("bare rows", spawns)] {
        start(name, &|checkpoint| _ = checkpoint.regions.insert(RegionId(1), load.clone()));
    }
    let before = [journal::encode_start(&header, &empty).expect("a valid one")];
    let previous = journal::segment_checksum(&before[0]).expect("a segment");
    let frame = |name: &str, change: &dyn Fn(&mut JournalFrame)| {
        let mut entry = JournalFrame::record(Tick(1), &TickInput::default());
        change(&mut entry);
        let segment = journal::encode_frames(SESSION, 1, previous, Tick(1), &[entry], true)
            .expect("a valid one");
        println!("{name}: {:.2}", cost(&before, &segment));
    };
    frame("leaves", &|frame| {
        let leave = |player| (PlayerId(player), SessionEvent::Leave);
        frame.sessions = (0..many).map(leave).collect();
    });
    frame("empty samples", &|frame| {
        let sample = PlayerSample { input_tick: Tick(0), substituted: false, sample: vec![] };
        frame.inputs = (0..many).map(|player| (PlayerId(player), sample.clone())).collect();
    });
    frame("tables of one asset", &|frame| {
        let mut table = VersionTable::new();
        table.set(AssetId::from_bits(1), AssetVersion::from_bits(1).expect("not zero"));
        let entries = (0..many.into()).map(|region| (RegionId(region), table.clone()));
        frame.assets = entries.collect();
    });
}
