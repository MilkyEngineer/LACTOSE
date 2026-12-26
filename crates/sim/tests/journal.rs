//! The bytes of a journal and the reader over them (README, "Journal replay", *The byte
//! form* and *Reading*; D201): vectors written by hand for every record, what an encoder
//! refuses, and the reader's eight checks, over every directory of the few segments that
//! tell them apart, beside a second reader written from the text (`tests/segments`).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU64;

use lactose_asset_api::{AssetFailure, AssetId, AssetVersion, VersionTable};
use lactose_bundle::{ComponentData, MAX_COMPONENT_BYTES};
use lactose_core::{ComponentKey, ErrorKind, NetId, PlayerId, PredictionKey, StableKey, Tick};
use lactose_ecs::{RegionId, RegionMode};
use lactose_sim::journal::{
    self, Checkpoint, Journal, JournalEnd, JournalFrame, JournalHeader, JournalLoad, SessionId,
    SessionState,
};
use lactose_sim::{
    PlayerSample, ReadinessChange, RegionPolicy, SessionEvent, TickInput, TimeScale,
};

use crate::segments::{Draws, read, read_by_the_text, seal, segments};

// ---- Vectors ----

/// The bytes a text names: hexadecimal digits, a `#` and the rest of its line apart.
fn hex(text: &str) -> Vec<u8> {
    let digits: String =
        text.lines().map(|line| line.split('#').next().unwrap()).collect::<String>();
    let digits: Vec<char> = digits.chars().filter(|digit| !digit.is_whitespace()).collect();
    let byte = |pair: &[char]| u8::from_str_radix(&pair.iter().collect::<String>(), 16).unwrap();
    digits.chunks(2).map(byte).collect()
}

fn net(bits: u64) -> NetId {
    NetId::from_bits(bits).unwrap()
}

fn table(entries: &[(u64, u64)]) -> VersionTable {
    let mut table = VersionTable::new();
    for &(id, version) in entries {
        table.set(AssetId::from_bits(id), AssetVersion::from_bits(version).unwrap());
    }
    table
}

/// A journal with every record of the form in it once, an overlay apart, whose bytes are
/// `lactose-bundle`'s.
fn vector() -> Journal {
    let key = PredictionKey { player: PlayerId(0x0a), input_tick: Tick(0x0b), ordinal: 0x0c };
    let load = |seed, mode, assets| JournalLoad {
        seed,
        mode,
        baseline_hash: 0xb1b2_b3b4_b5b6_b7b8,
        overlay: None,
        resources: vec![ComponentData { component: ComponentKey(0x61), bytes: vec![1, 2, 3] }],
        transient_resources: vec![ComponentKey(0x72), ComponentKey(0x71)],
        assets,
    };
    let header = JournalHeader {
        session: SessionId(*b"0123456789abcdef"),
        build: 0x1111_1111_1111_1101,
        game: 0x1111_1111_1111_1102,
        layout: 0x1111_1111_1111_1103,
        policy: RegionPolicy { activation_radius: 1, streaming_radius: 2, release_radius: 3 },
        pinned: BTreeSet::from([RegionId(4), RegionId(5)]),
        gravity: [0, 0xc024_0000_0000_0000, 0],
        region_collision_bytes: u64::MAX,
    };
    let checkpoint = Checkpoint {
        tick: Tick(0x100),
        next_net_id: NonZeroU64::new(0x21).unwrap(),
        binds: BTreeMap::from([(key, net(0x20))]),
        regions: BTreeMap::from([(
            RegionId(4),
            load(0x51, RegionMode::Frozen, Some(table(&[(0x81, 0x91)]))),
        )]),
        session: SessionState {
            claims: BTreeMap::from([
                (StableKey::Net(net(0x1f)), PlayerId(1)),
                (StableKey::Predicted(key), PlayerId(2)),
            ]),
            anchors: BTreeMap::from([(StableKey::Net(net(0x1f)), 7)]),
            targets: BTreeMap::from([(StableKey::Net(net(0x1f)), (RegionId(5), 8))]),
            readiness: BTreeMap::from([
                (PlayerId(1), BTreeSet::from([RegionId(4)])),
                (PlayerId(2), BTreeSet::new()),
            ]),
            held_joins: BTreeMap::from([(PlayerId(3), RegionId(5))]),
            requested: BTreeSet::from([RegionId(5)]),
        },
        services: BTreeMap::from([(0x99, vec![0xee, 0xff])]),
    };
    let frames = vec![
        JournalFrame {
            tick: Tick(0x101),
            time_scale: Some(TimeScale { thousandths: 500 }),
            failures: vec![AssetFailure {
                id: AssetId::from_bits(0x81),
                version: None,
                kind: ErrorKind::NotFound,
            }],
            unloaded: BTreeSet::from([RegionId(4)]),
            loaded: BTreeMap::from([(RegionId(5), load(0x52, RegionMode::Simulated, None))]),
            assets: BTreeMap::from([(RegionId(5), table(&[(0x82, 0x92), (0x83, 0x93)]))]),
            modes: BTreeMap::from([(RegionId(5), RegionMode::Replicated)]),
            sessions: BTreeMap::from([
                (PlayerId(1), SessionEvent::Leave),
                (PlayerId(3), SessionEvent::Join { region: RegionId(5) }),
            ]),
            readiness: BTreeMap::from([
                ((PlayerId(3), RegionId(4)), ReadinessChange::Withdrawn),
                ((PlayerId(3), RegionId(5)), ReadinessChange::Ready),
            ]),
            inputs: BTreeMap::from([(
                PlayerId(2),
                PlayerSample { input_tick: Tick(0xff), substituted: true, sample: vec![9, 8] },
            )]),
            hash: Some(0xa1a2_a3a4_a5a6_a7a8),
        },
        JournalFrame::record(Tick(0x102), &TickInput::default()),
    ];
    Journal { header, checkpoint, frames }
}

const START: &str = "
    4c4a524e 01000000                       # magic, version
    30313233343536373839616263646566        # the session
    00000000 00000000 00010000 00000000     # number, flags, the checkpoint's tick, no frame
    0000000000000000 7701000000000000       # no segment before, 375 bytes of body
    CHECKSUM0
    0111111111111111 0211111111111111 0311111111111111      # build, game, layout
    01000000 02000000 03000000                              # the policy
    02000000 0400000000000000 0500000000000000              # pinned
    0000000000000000 00000000000024c0 0000000000000000      # gravity
    ffffffffffffffff                                        # the collision budget
    00010000 2100000000000000                               # tick, next network ID
    01000000 0a000000 0b000000 0c000000 2000000000000000    # binds
    01000000 0400000000000000                               # regions: a load
      5100000000000000 01 b8b7b6b5b4b3b2b1 0000000000000000 # seed, frozen, baseline, no overlay
      01000000 6100000000000000 03000000 010203             # resources
      02000000 7200000000000000 7100000000000000            # transient, in the bundle's order
      01 01000000 8100000000000000 9100000000000000         # a table
    02000000 00 1f00000000000000 01000000                   # claims
             01 0a000000 0b000000 0c000000 02000000
    01000000 00 1f00000000000000 07000000                   # anchors
    01000000 00 1f00000000000000 0500000000000000 08000000  # targets
    02000000 01000000 01000000 0400000000000000             # readiness
             02000000 00000000
    01000000 03000000 0500000000000000                      # held joins
    01000000 0500000000000000                               # requested
    01000000 9900000000000000 0200000000000000 eeff         # services
";

const FRAMES: &str = "
    4c4a524e 01000000
    30313233343536373839616263646566
    01000000 01000000 01010000 02000000     # number, last, the first tick, two frames
    CHECKSUM0 2a01000000000000              # the segment before, 298 bytes of body
    CHECKSUM1
    01010000 01 a8a7a6a5a4a3a2a1 01 f4010000                # tick, hash, time scale
    01000000 8100000000000000 0000000000000000 01           # failures
    01000000 0400000000000000                               # unloaded
    01000000 0500000000000000                               # loaded
      5200000000000000 00 b8b7b6b5b4b3b2b1 0000000000000000
      01000000 6100000000000000 03000000 010203
      02000000 7200000000000000 7100000000000000
      00
    01000000 0500000000000000 02000000                      # assets
      8200000000000000 9200000000000000 8300000000000000 9300000000000000
    01000000 0500000000000000 02                            # modes
    02000000 01000000 01 03000000 00 0500000000000000       # sessions
    02000000 03000000 0400000000000000 00                   # readiness
             03000000 0500000000000000 01
    01000000 02000000 ff000000 01 02000000 0908             # inputs
    02010000 00 00 00000000 00000000 00000000 00000000      # a tick nothing entered
    00000000 00000000 00000000 00000000
";

/// The checksums of the two, taken with `xxhash-rust` when the vectors were written.
const CHECKSUMS: [&str; 2] = ["e757a40a2e3eaedf", "9d260c47d15b0af3"];

#[test]
fn a_journal_with_every_record_has_these_bytes() {
    let text = |text: &str| {
        hex(&text.replace("CHECKSUM0", CHECKSUMS[0]).replace("CHECKSUM1", CHECKSUMS[1]))
    };
    let (journal, expected) = (vector(), [text(START), text(FRAMES)]);
    let written = segments(&journal);
    for (written, expected) in written.iter().zip(&expected) {
        let differs = (0..written.len()).find(|&at| written.get(at) != expected.get(at));
        assert_eq!(differs, None, "\n{written:02x?}\n{expected:02x?}");
        assert_eq!(written.len(), expected.len());
        let mut sealed = expected.clone();
        seal(&mut sealed);
        assert_eq!(&sealed, expected, "the vector's own length and checksum");
    }
    let files = expected.map(Some);
    assert_eq!(read(&files), Ok((journal.clone(), JournalEnd::Stopped)));
    assert_eq!(read_by_the_text(&files), Ok((journal, JournalEnd::Stopped)));
}

// ---- Both ways ----

fn files(segments: &[Vec<u8>]) -> Vec<Option<Vec<u8>>> {
    segments.iter().cloned().map(Some).collect()
}

#[test]
fn what_an_encoder_writes_both_readers_read_back() {
    let mut draws = Draws::new(1);
    for round in 0..60 {
        let session = draws.session();
        // Whole segments alone are a journal that lost its end, or that stopped on one.
        let tail = [0, 1, 59][round % 3];
        let journal = draws.journal(session, (round % 4) as u32, tail);
        let segments = segments(&journal);
        assert_eq!(segments.len(), 2 + round % 4);
        for (number, segment) in segments.iter().enumerate() {
            let mut sealed = segment.clone();
            seal(&mut sealed);
            assert_eq!(&sealed, segment, "segment {number}: length and checksum");
        }
        let files = files(&segments);
        let expected = Ok((journal, JournalEnd::Stopped));
        assert_eq!(read(&files), expected, "round {round}");
        assert_eq!(read_by_the_text(&files), expected, "round {round}");
    }
}

/// A clean stop on a segment's last tick leaves a segment with no frame, and one of sixty
/// frames may be marked last as well.
#[test]
fn a_last_segment_holds_none_to_sixty_frames() {
    let mut draws = Draws::new(2);
    let session = draws.session();
    let journal = draws.journal(session, 1, 0);
    let written = segments(&journal);
    assert_eq!(written.len(), 3);
    assert_eq!(read(&files(&written)), Ok((journal.clone(), JournalEnd::Stopped)));

    let chain = journal::segment_checksum(&written[0]).unwrap();
    let first = Tick(journal.checkpoint.tick.0 + 1);
    let full = journal::encode_frames(session, 1, chain, first, &journal.frames, true).unwrap();
    let files = [Some(written[0].clone()), Some(full)];
    assert_eq!(read(&files), Ok((journal, JournalEnd::Stopped)));
}

// ---- What an encoder refuses ----

#[test]
fn an_encoder_refuses_what_no_reader_would_take() {
    let good = vector();
    let start = |change: &dyn Fn(&mut Journal)| {
        let mut journal = good.clone();
        change(&mut journal);
        journal::encode_start(&journal.header, &journal.checkpoint).map_err(|error| error.kind())
    };
    assert!(start(&|_| {}).is_ok());
    let placeholder = StableKey::Placeholder(0);
    let long = ComponentData {
        component: ComponentKey(1),
        bytes: vec![0; MAX_COMPONENT_BYTES as usize + 1],
    };
    let changes: [&dyn Fn(&mut Journal); 6] = [
        &|journal| _ = journal.checkpoint.session.claims.insert(placeholder, PlayerId(1)),
        &|journal| _ = journal.checkpoint.session.anchors.insert(placeholder, 0),
        &|journal| _ = journal.checkpoint.session.targets.insert(placeholder, (RegionId(1), 0)),
        // Two of the bits that are no number, neither the one canonical.
        &|journal| journal.header.gravity[0] = u64::MAX,
        &|journal| journal.header.gravity[2] = 0x7ff8_0000_0000_0001,
        &|journal| {
            let load = journal.checkpoint.regions.get_mut(&RegionId(4)).unwrap();
            load.resources.push(long.clone());
        },
    ];
    for (index, change) in changes.iter().enumerate() {
        assert_eq!(start(change), Err(ErrorKind::InvalidData), "change {index}");
    }

    let session = good.header.session;
    let frames: Vec<JournalFrame> =
        (1..=61).map(|tick| JournalFrame::record(Tick(tick), &TickInput::default())).collect();
    let encode = |number, first, frames: &[JournalFrame], last| {
        journal::encode_frames(session, number, 0, Tick(first), frames, last)
            .map(|_| ())
            .map_err(|error| error.kind())
    };
    let refused = Err(ErrorKind::InvalidData);
    assert_eq!(encode(1, 1, &frames[..60], false), Ok(()));
    assert_eq!(encode(1, 1, &frames[..59], true), Ok(()));
    assert_eq!(encode(1, 1, &[], true), Ok(()));
    assert_eq!(encode(0, 1, &frames[..60], false), refused, "segment zero");
    assert_eq!(encode(1, 1, &frames[..59], false), refused, "short and not the last");
    assert_eq!(encode(1, 1, &frames, false), refused, "sixty-one");
    assert_eq!(encode(1, 1, &frames, true), refused, "sixty-one, the last");
    assert_eq!(encode(1, 2, &frames[..60], false), refused, "another first tick");
    let mut gap = frames[..60].to_vec();
    gap[30].tick = Tick(32);
    assert_eq!(encode(1, 1, &gap, false), refused, "a tick twice and one missing");
    let mut last = frames[..2].to_vec();
    (last[0].tick, last[1].tick) = (Tick(u32::MAX), Tick(0));
    assert_eq!(encode(1, u32::MAX, &last, true), refused, "past the last tick there is");
    let mut long_sample = frames[..1].to_vec();
    let sample = PlayerSample { input_tick: Tick(1), substituted: false, sample: long.bytes };
    long_sample[0].inputs.insert(PlayerId(1), sample);
    assert_eq!(encode(1, 1, &long_sample, true), refused, "a sample over the bound");
}

/// Sixty ticks that carry more than a segment holds are a write that failed; what was
/// refused is refused near the bound, not after it is all built.
#[test]
#[cfg_attr(miri, ignore = "a quarter of a gibibyte a byte at a time")]
fn a_segment_over_the_bound_is_refused_on_both_sides() {
    let mut journal = vector();
    let half = vec![0; journal::MAX_SEGMENT_BYTES / 2];
    journal.checkpoint.services = BTreeMap::from([(1, half.clone()), (2, half)]);
    let refused = journal::encode_start(&journal.header, &journal.checkpoint);
    assert_eq!(refused.unwrap_err().kind(), ErrorKind::ResourceExhausted);

    // The longest there is, and one byte more, whatever it holds.
    journal.checkpoint.services = BTreeMap::from([(1, Vec::new())]);
    let rest = journal::encode_start(&journal.header, &journal.checkpoint).unwrap().len();
    let longest = vec![0; journal::MAX_SEGMENT_BYTES - rest];
    journal.checkpoint.services.insert(1, longest);
    let longest = journal::encode_start(&journal.header, &journal.checkpoint).unwrap();
    assert_eq!(longest.len(), journal::MAX_SEGMENT_BYTES);
    let mut files = [Some(longest)];
    let (read_back, end) = read(&files).unwrap();
    assert!(read_back.checkpoint == journal.checkpoint);
    assert_eq!(end, JournalEnd::Missing { number: 1 });
    drop(read_back);
    let longer = files[0].as_mut().unwrap();
    longer.push(0);
    seal(longer);
    assert_eq!(read(&files), Err(ErrorKind::ResourceExhausted));
    // The bound comes first of all: these bytes are no segment.
    files[0].as_mut().unwrap()[0] = 0;
    assert_eq!(read(&files), Err(ErrorKind::ResourceExhausted));
}

// ---- The eight checks ----

/// Every directory of up to four files, each one of these, read by both: what one makes of
/// it, kind and end and every frame before it, the other does.
#[test]
fn every_directory_of_these_segments_ends_or_is_refused_as_the_text_says() {
    let mut draws = Draws::new(3);
    let (session, other) = (SessionId([1; 16]), SessionId([2; 16]));
    let whole = segments(&draws.journal(session, 2, 5));
    // Another run of the same session, and another session's journal.
    let again = segments(&draws.journal(session, 2, 0));
    let foreign = segments(&draws.journal(other, 2, 0));
    let changed = |segment: &[u8], at: usize, bit: u8, sealed: bool| {
        let mut segment = segment.to_vec();
        segment[at] ^= bit;
        if sealed {
            seal(&mut segment);
        }
        Some(segment)
    };
    let mut pool: Vec<Option<Vec<u8>>> = vec![None];
    pool.extend(files(&whole));
    pool.extend([Some(again[1].clone()), Some(foreign[1].clone())]);
    for segment in [&whole[0], &whole[1], &foreign[1]] {
        pool.push(changed(segment, 70, 1, false));
        pool.push(changed(segment, 4, 1, true));
        pool.push(changed(segment, 28, 2, true));
    }
    // Marked last and whole of sixty frames, and cut short.
    pool.push(changed(&whole[1], 28, 1, true));
    pool.push(Some(whole[2][..whole[2].len() / 2].to_vec()));

    let mut met = BTreeMap::<String, usize>::new();
    let mut check = |files: &[Option<Vec<u8>>]| {
        let answer = read(files);
        assert_eq!(answer, read_by_the_text(files));
        let met = met.entry(match answer {
            Ok((_, end)) => format!("{end:?}"),
            Err(kind) => format!("{kind:?}"),
        });
        *met.or_default() += 1;
    };
    // The first file decides nearly every directory it is not a good one in, so all four
    // places vary only after a good one.
    for first in &pool {
        for second in &pool {
            check(&[first.clone(), second.clone()]);
        }
    }
    for second in &pool {
        for third in &pool {
            for fourth in &pool {
                let good = Some(whole[0].clone());
                check(&[good, second.clone(), third.clone(), fourth.clone()]);
            }
        }
    }
    // Segment three of `whole` is its last and is in the pool: some directory is whole.
    let expected = [
        "Foreign { number: 1 }",
        "Foreign { number: 2 }",
        "Foreign { number: 3 }",
        "InvalidData",
        "Missing { number: 1 }",
        "Missing { number: 2 }",
        "Missing { number: 3 }",
        "NotFound",
        "Stopped",
        "VersionMismatch",
    ];
    assert_eq!(met.keys().map(String::as_str).collect::<Vec<_>>(), expected, "{met:?}");
}

/// The criterion's four by name: a journal ends before a segment that is missing or not of
/// this run, with every frame before it, and a damaged segment refuses the journal.
#[test]
fn a_journal_ends_before_a_gap_or_a_foreign_segment_and_is_refused_at_a_damaged_one() {
    let mut draws = Draws::new(4);
    let session = draws.session();
    let journal = draws.journal(session, 3, 0);
    let written = files(&segments(&journal));
    let with = |file: Option<Vec<u8>>| {
        let mut files = written.clone();
        files[2] = file;
        read(&files)
    };
    let mut before = journal.clone();
    before.frames.truncate(60);
    assert_eq!(with(None), Ok((before.clone(), JournalEnd::Missing { number: 2 })));
    let ended = Ok((before, JournalEnd::Foreign { number: 2 }));
    let another = draws.session();
    let theirs = segments(&draws.journal(another, 3, 0)).swap_remove(2);
    assert_eq!(with(Some(theirs)), ended, "another session's");
    // This session's own second segment, and one that names another before it.
    let mut unchained = written[2].clone().unwrap();
    unchained[40] ^= 1;
    seal(&mut unchained);
    assert_eq!(with(Some(unchained)), ended, "a chain that names another");
    let good = written[2].clone().unwrap();
    for len in [0, 63, 64, good.len() - 1] {
        assert_eq!(with(Some(good[..len].to_vec())), Err(ErrorKind::InvalidData), "cut to {len}");
    }
    for at in 0..good.len() {
        let mut damaged = good.clone();
        damaged[at] ^= 0x10;
        // In another version nothing past the identity can be believed.
        let kind = match at {
            4..8 => ErrorKind::VersionMismatch,
            _ => ErrorKind::InvalidData,
        };
        assert_eq!(with(Some(damaged)), Err(kind), "byte {at}");
    }
}

/// Each clause of the seventh check, on a segment whose checksum holds.
#[test]
fn a_whole_segment_that_breaks_a_rule_is_refused() {
    let journal = vector();
    let written = segments(&journal);
    let refused = |number: usize, at: usize, from: &[u8], to: &[u8]| {
        let mut files = files(&written);
        let segment = files[number].as_mut().unwrap();
        assert_eq!(&segment[at..at + from.len()], from, "segment {number}, byte {at}");
        segment.splice(at..at + from.len(), to.iter().copied());
        seal(segment);
        if number == 0 {
            // The chain follows, so that segment zero alone is at fault.
            let chain: [u8; 8] = segment[56..64].try_into().unwrap();
            let after = files[1].as_mut().unwrap();
            after[40..48].copy_from_slice(&chain);
            seal(after);
        }
        assert_eq!(read(&files), Err(ErrorKind::InvalidData), "segment {number}, byte {at}");
        assert_eq!(read_by_the_text(&files), Err(ErrorKind::InvalidData));
    };
    let body = 64;
    // Segment zero's prelude: number, last, no such flag, another tick, a frame, `previous`.
    refused(0, 24, &[0], &[1]);
    refused(0, 28, &[0], &[1]);
    refused(0, 28, &[0], &[2]);
    refused(0, 32, &[0], &[1]);
    refused(0, 36, &[0], &[1]);
    refused(0, 40, &[0], &[1]);
    // Pinned regions equal and out of order; gravity's bits, made a number that is none; no
    // next network ID.
    refused(0, body + 48, &[5], &[4]);
    refused(0, body + 48, &[5], &[3]);
    refused(0, body + 56, &[0; 8], &[0xff; 8]);
    refused(0, body + 92, &[0x21], &[0]);
    // The bind's network ID, the mode, the resource's length, the table's option, its asset
    // and its version.
    refused(0, body + 116, &[0x20], &[0]);
    refused(0, body + 144, &[1], &[3]);
    refused(0, body + 173, &[3], &[0xff]);
    refused(0, body + 200, &[1], &[2]);
    refused(0, body + 205, &[0x81], &[0]);
    refused(0, body + 213, &[0x91], &[0]);
    // The keys' tags: a placeholder's and one of nothing, and a network ID of zero.
    refused(0, body + 225, &[0], &[2]);
    refused(0, body + 238, &[1], &[3]);
    refused(0, body + 226, &[0x1f], &[0]);
    // A service longer than what follows, and bytes left over.
    let end = written[0].len();
    refused(0, end - 10, &[2], &[3]);
    refused(0, end - 10, &[2], &[1]);
    refused(0, end - 3, &[0], &[1]);

    // A later segment: the name's number, its first tick, its count under and over.
    refused(1, 24, &[1], &[2]);
    refused(1, 28, &[1], &[3]);
    refused(1, 28, &[1], &[0]);
    refused(1, 32, &[1], &[2]);
    refused(1, 36, &[2], &[1]);
    refused(1, 36, &[2], &[3]);
    refused(1, 36, &[2], &[61]);
    // The frames' tick, the options of hash and time scale, the failure's kind.
    refused(1, body, &[1], &[2]);
    refused(1, body + 4, &[1], &[2]);
    refused(1, body + 13, &[1], &[2]);
    refused(1, body + 38, &[1], &[0]);
    // The second frame begins thirty-eight bytes before the end.
    let end = written[1].len();
    refused(1, end - 38, &[2], &[3]);
    // The first frame's input: its flag, and its length over what follows.
    refused(1, end - 38 - 7, &[1], &[2]);
    refused(1, end - 38 - 6, &[2], &[0xff]);
    // Readiness: its byte, and its keys in the other order.
    refused(1, end - 38 - 20, &[1], &[2]);
    refused(1, end - 38 - 28, &[5], &[4]);
}

/// A segment's number calls for its first tick, and past the last tick there is none does.
#[test]
fn a_segment_past_the_last_tick_is_refused() {
    let mut journal = vector();
    journal.checkpoint.tick = Tick(u32::MAX - 1);
    journal.frames = vec![JournalFrame::record(Tick(u32::MAX), &TickInput::default())];
    let start = journal::encode_start(&journal.header, &journal.checkpoint).unwrap();
    let chain = journal::segment_checksum(&start).unwrap();
    let session = journal.header.session;
    let segment =
        journal::encode_frames(session, 1, chain, Tick(u32::MAX), &journal.frames, true).unwrap();
    let mut files = [Some(start), Some(segment)];
    assert_eq!(read(&files), Ok((journal, JournalEnd::Stopped)));
    // One tick later, which the encoder has no way to write.
    let start = files[0].as_mut().unwrap();
    for at in [32, 64 + 88] {
        start[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    }
    seal(start);
    let chain: [u8; 8] = start[56..64].try_into().unwrap();
    let after = files[1].as_mut().unwrap();
    after[40..48].copy_from_slice(&chain);
    after[32..36].copy_from_slice(&0_u32.to_le_bytes());
    after[64..68].copy_from_slice(&0_u32.to_le_bytes());
    seal(after);
    assert_eq!(read(&files), Err(ErrorKind::InvalidData));
    assert_eq!(read_by_the_text(&files), Err(ErrorKind::InvalidData));
}

/// The reader's own calls out of turn.
#[test]
fn a_reader_refuses_to_be_asked_out_of_turn() {
    let written = segments(&vector());
    let kind = |result: lactose_core::Result<()>| result.map_err(|error| error.kind());
    let mut reader = journal::JournalReader::new();
    assert_eq!(reader.wants(), Some(0));
    assert_eq!(kind(reader.give(Some(&written[0]))), Ok(()));
    assert_eq!(reader.wants(), Some(1));
    let early = journal::JournalReader::new();
    assert_eq!(early.finish().unwrap_err().kind(), ErrorKind::InvalidData);
    assert_eq!(kind(reader.give(Some(&written[1]))), Ok(()));
    assert_eq!(reader.wants(), None);
    assert_eq!(kind(reader.give(None)), Err(ErrorKind::InvalidData), "it wants nothing");
    assert_eq!(reader.finish().unwrap(), (vector(), JournalEnd::Stopped));
}
