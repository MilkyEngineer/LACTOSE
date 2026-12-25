//! The lists the order of a pair is read on (D203): the traversal of the terrain by a client
//! that joins or resyncs somewhere on the route, ten minutes from there on, drawn from one seed
//! before the first of them was run. The numbers are the list's own; its runs 104 to 111 had the
//! character stand against a box and are not here, 136 to 143 are the same joins past boxes it
//! gets by, and 144 to 151 are those once more with the boxes `Fixed` bodies.
//!
//! The lists on the bare ground at full pace are held to milestone 4's bound, fewer than ten
//! corrections in ten minutes, and so are those of a changing pace and of a drifting clock
//! without a stall. The others, a stall, a slow walk, a join pressed along boxes that stand and
//! crates that are pushed, are held to the counts this build gives, so that a change of one is
//! seen: they are recorded, not met. The counts are of the seeds, not of how fast a machine runs.
//!
//! Only someone who runs the lists sees it. No workflow runs this package's ignored tests, so
//! they are run by hand, after a change of the vendored solver or of what orders a pair, and
//! have been run on macOS alone. What every push runs is the two short tests at the end.
//!
//! A run takes some twenty seconds in release. `crates/app/tests/spike/departure.rs` says how to
//! run them.

use super::*;

/// What each part of [`End::apart`] was read on.
const SCALARS: [&str; 4] = ["translation", "rotation", "linear velocity", "angular velocity"];

/// The most ticks between two corrections of one burst.
const BURST: u32 = CYCLE;

const NO_STALL: u32 = u32::MAX / 2;

/// The first 48 runs' joins, by number.
const JOINS: [u32; 48] = [
    14_824, 18_904, 8_921, 7_946, 2_601, 19_934, 8_996, 12_904, 2_976, 7_509, 6_437, 15_928,
    18_493, 19_190, 12_952, 14_903, 6_338, 11_298, 8_480, 10_060, 5_542, 6_042, 5_590, 7_941,
    6_628, 8_240, 8_353, 3_387, 14_773, 4_873, 8_502, 27, 11_444, 9_305, 19_383, 2_944, 2_254,
    13_808, 16_260, 14_599, 19_321, 409, 13_371, 14_352, 8_762, 16_535, 8_771, 421,
];

/// Runs 48 to 63: the frames from which a client that joined at the first tick resyncs.
const RESYNCS: [&[u32]; 16] = [
    &[6_955],
    &[18_009, 37_250],
    &[1_472],
    &[8_750, 24_200],
    &[12_961],
    &[11_300, 28_703],
    &[11_894],
    &[14_342, 21_893],
    &[13_104],
    &[14_023, 21_385],
    &[19_089],
    &[15_945, 33_642],
    &[11_967],
    &[3_886, 9_998],
    &[12_903],
    &[5_156, 16_829],
];

/// Runs 64 to 79: the seed of a drifting clock and the first frame of its stall.
const CLOCKS: [(u64, u32); 16] = [
    (1_270_297_695, NO_STALL),
    (3_739_504_813, 6_771),
    (369_782_106, NO_STALL),
    (359_595_088, 1_415),
    (1_681_370_656, NO_STALL),
    (1_569_511_691, 14_832),
    (28_565_343, NO_STALL),
    (2_334_830_585, 13_544),
    (3_744_251_023, NO_STALL),
    (8_717_219, 4_461),
    (1_059_331_023, NO_STALL),
    (904_054_294, 17_315),
    (360_120_905, NO_STALL),
    (2_983_324_167, 4_169),
    (4_040_201_768, NO_STALL),
    (2_586_968_093, 17_758),
];

/// Runs 80 to 87: the seeds of a link that loses, with the first eight joins.
const LINKS: [u64; 8] = [
    3_473_499_751,
    2_101_517_114,
    3_578_588_990,
    3_331_274_564,
    3_925_234_575,
    1_879_450_621,
    3_821_362_244,
    4_192_576_939,
];

/// Runs 88 to 95: joins of the walk the other way round.
const BACK: [u32; 8] = [7_531, 19_582, 10_338, 15_831, 8_721, 10_493, 17_433, 16_431];

/// Runs 96 to 103: the ticks between two hops, and the join.
const HOPS: [(u32, u32); 8] = [
    (85, 16_854),
    (42, 3_851),
    (361, 14_490),
    (45, 15_405),
    (233, 9_070),
    (317, 7_209),
    (68, 3_721),
    (239, 10_948),
];

/// Runs 112 to 119: the seed of the crates' keys, and the join.
const CRATES: [(u64, u32); 8] = [
    (2_940_944_800, 19_817),
    (2_557_645_757, 2_395),
    (1_260_032_168, 12_968),
    (3_538_049_655, 15_874),
    (2_365_001_963, 3_273),
    (1_822_908_864, 18_305),
    (1_243_502_133, 7_551),
    (1_144_088_907, 6_763),
];

/// Runs 120 to 127: joins of the walk at a quarter of the pace, a metre a second.
const SLOW: [u32; 8] = [16_983, 18_683, 9_894, 16_462, 15_137, 3_201, 13_498, 15_738];

/// Runs 128 to 135: the ticks of a stretch, every second one at a quarter of the pace, and the
/// join.
const PACES: [(u32, u32); 8] = [
    (45, 15_243),
    (98, 13_202),
    (71, 19_034),
    (107, 5_765),
    (142, 14_861),
    (124, 660),
    (139, 8_315),
    (135, 14_221),
];

/// Runs 136 to 143, and 144 to 151: the seed of the boxes' keys, and the join.
const STATICS: [(u64, u32); 8] = [
    (3_111_731_270, 14_040),
    (4_136_799_486, 6_527),
    (3_200_185_529, 12_104),
    (4_155_234_987, 13_124),
    (4_207_927_573, 9_747),
    (4_135_555_338, 18_465),
    (3_189_121_945, 13_377),
    (471_406_142, 12_940),
];

/// One run of a list: its name, and the frame its ten minutes are counted from.
struct Run {
    name: String,
    probe: Probed,
    from: u32,
}

/// The traversal by a client that joins at `join`, for ten minutes from there.
fn joined(join: u32, way: Way) -> Probed {
    Probed { join, way, ..Probed::of(Scene::Traversal, join + MEASURED - 1) }
}

fn run_of(name: String, probe: Probed) -> Run {
    Run { name, probe, from: probe.join }
}

/// Run `number` of the list.
fn run_number(number: usize) -> Run {
    let way = Way::PLAIN;
    let (what, probe) = match number {
        0..48 => ("join", joined(JOINS[number], way)),
        48..64 => {
            let snaps = RESYNCS[number - 48];
            let ticks = snaps[0] + MEASURED - 1;
            let probe = Probed { snaps, ..Probed::of(Scene::Traversal, ticks) };
            return Run { from: snaps[0], ..run_of(format!("{number} resync"), probe) };
        }
        64..80 => {
            let (clock_seed, stall) = CLOCKS[number - 64];
            let clock = ClockScript::Drifting;
            ("clock", Probed { clock, clock_seed, stall, ..joined(1, way) })
        }
        80..88 => {
            let (link_seed, join) = (LINKS[number - 80], JOINS[number - 80]);
            ("loss", Probed { lossless: false, link_seed, ..joined(join, way) })
        }
        88..96 => ("back", joined(BACK[number - 88], Way { back: true, ..way })),
        96..104 => {
            let (hop, join) = HOPS[number - 96];
            ("hops", joined(join, Way { hop, ..way }))
        }
        112..120 => {
            let (seed, join) = CRATES[number - 112];
            ("crates", joined(join, Way { beside: Beside::Crates(seed), ..way }))
        }
        120..128 => ("slow", joined(SLOW[number - 120], Way { pace: 250, ..way })),
        128..136 => {
            let (stretch, join) = PACES[number - 128];
            ("pace", joined(join, Way { pace: 250, stretch, ..way }))
        }
        136..144 => {
            let (seed, join) = STATICS[number - 136];
            ("statics", joined(join, Way { beside: Beside::Statics(seed), ..way }))
        }
        144..152 => {
            let (seed, join) = STATICS[number - 144];
            ("fixed", joined(join, Way { beside: Beside::Fixed(seed), ..way }))
        }
        _ => panic!("no run {number}"),
    };
    run_of(format!("{number} {what}"), probe)
}

/// Runs one and prints it as a JSON object: every correction's tick with the most the two ends
/// differed by there, in tolerances, and the scalar that is of. Gives its corrections in the ten
/// minutes.
fn count(run: &Run) -> usize {
    let (_, outcome, looked) = probed(&run.probe);
    let ticks: Vec<u32> = outcome.mismatches.iter().map(|tick| tick.0).collect();
    let counted = ticks.iter().filter(|&&tick| tick >= run.from).count();
    let mut bursts = 0;
    let mut last = None;
    let mut most = (0.0, "nothing");
    let mut each = Vec::new();
    for &tick in &ticks {
        bursts += u32::from(last.is_none_or(|last| tick > last + BURST));
        last = Some(tick);
        let over = looked.apart.get(&tick).copied().unwrap_or([f64::NAN; 4]);
        let worst = over.into_iter().zip(SCALARS).max_by(|a, b| a.0.total_cmp(&b.0));
        let (size, scalar) = worst.expect("four of them");
        if size > most.0 {
            most = (size, scalar);
        }
        each.push(format!("[{tick},{size:.2},\"{scalar}\"]"));
    }
    println!(
        concat!(
            "{{\"run\":\"{}\",\"join\":{},\"from\":{},\"corrections\":{},\"in_all\":{},",
            "\"bursts\":{},\"most\":[{:.2},\"{}\"],\"resyncs\":{:?},\"corners\":{},",
            "\"substituted\":{},\"each\":[{}]}}"
        ),
        run.name,
        run.probe.join,
        run.from,
        counted,
        ticks.len(),
        bursts,
        most.0,
        most.1,
        outcome.resyncs,
        terrain::passed(),
        outcome.substitutions,
        each.join(","),
    );
    // The run is the one its name says: it goes round, and resyncs where it is told to.
    let slow = run.probe.way.pace < 1_000;
    let pushes = matches!(run.probe.way.beside, Beside::Crates(_));
    assert!(slow || pushes || terrain::passed() > 4, "{}: less than a lap", run.name);
    let stalls = run.probe.clock == ClockScript::Drifting && run.probe.stall < run.probe.ticks;
    if !stalls {
        assert_eq!(outcome.resyncs.len(), run.probe.snaps.len(), "{}", run.name);
    }
    counted
}

/// Each run of the list by number, fewer than ten corrections in its ten minutes.
fn held(numbers: impl Iterator<Item = usize>) {
    let runs: Vec<Run> = numbers.map(run_number).collect();
    let counts: Vec<usize> = runs.iter().map(count).collect();
    for (run, count) in runs.iter().zip(&counts) {
        assert!(*count < 10, "{}: {count} corrections, of {counts:?}", run.name);
    }
}

/// Each run of the list by number, with the corrections this build gives it.
fn recorded(numbers: impl Iterator<Item = usize>, expected: [usize; 8]) {
    let counts: Vec<usize> = numbers.map(|number| count(&run_number(number))).collect();
    assert_eq!(counts, expected);
}

/// The corrections along the boxes, the same whether a box is a `Fixed` body or a collider alone.
const ALONG_BOXES: [usize; 8] = [24, 3, 50, 36, 2, 1, 33, 38];

macro_rules! lists {
    ($($(#[$doc:meta])* $name:ident: $check:expr;)*) => {
        $(
            $(#[$doc])*
            #[test]
            #[ignore = "eight runs of ten minutes of ticks, in release"]
            fn $name() {
                $check;
            }
        )*
    };
}
lists! {
    joined_0_to_7: held(0..8);
    joined_8_to_15: held(8..16);
    joined_16_to_23: held(16..24);
    joined_24_to_31: held(24..32);
    joined_32_to_39: held(32..40);
    joined_40_to_47: held(40..48);
    resynced_48_to_55: held(48..56);
    resynced_56_to_63: held(56..64);
    clocks_without_a_stall: held((64..80).step_by(2));
    /// The corrections come after the stall, of which each has a resync.
    clocks_with_a_stall: recorded((65..80).step_by(2), [25, 6, 4, 5, 3, 32, 4, 20]);
    on_a_link_that_loses: held(80..88);
    the_other_way_round: held(88..96);
    with_hops: held(96..104);
    pushing_crates: recorded(112..120, [1, 1, 50, 19, 6, 6, 132, 64]);
    at_a_metre_a_second: recorded(120..128, [25, 20, 26, 4, 16, 8, 9, 1]);
    at_a_changing_pace: held(128..136);
    along_boxes_that_stand: recorded(136..144, ALONG_BOXES);
    along_boxes_with_a_fixed_body: recorded(144..152, ALONG_BOXES);
}

/// The slow walk's joins at half of the pace, two metres a second: between the quarter, which is
/// recorded, and the whole, which is held. Counted, and held to nothing: 4, 13, 17, 7, 1, 10, 16
/// and 3 when a pair was first ordered by key.
#[test]
#[ignore = "eight runs of ten minutes of ticks, in release"]
fn at_two_metres_a_second() {
    for (index, join) in (0..).zip(SLOW) {
        let probe = joined(join, Way { pace: 500, ..Way::PLAIN });
        count(&run_of(format!("half pace {index}"), probe));
    }
}

/// A tick at which the walk has crossed two borders and the server's solver holds cells it met
/// after the capsule.
const BORDER_PASSED: u32 = 3_101;

/// The traversal of milestone 4 with a client that joins once the walk has crossed borders: the
/// dynamic capsule round the terrain's outer cells, those three away let go and taken again as
/// it goes. The server's solver took the capsule before the cells it met since, and the client's
/// takes every cell first, which is no difference while the order of a pair is of its keys.
#[test]
#[ignore = "a run of ten minutes of ticks, in release"]
fn traversal_joined_past_a_border() {
    let run = run_of("joined past a border".to_string(), joined(BORDER_PASSED, Way::PLAIN));
    assert!(count(&run) < 10);
}

/// The same with a client that has walked along from the first tick and resyncs there.
#[test]
#[ignore = "a run of ten minutes of ticks, in release"]
fn traversal_resynced_past_a_border() {
    let probe = Probed {
        snaps: &[BORDER_PASSED],
        ..Probed::of(Scene::Traversal, BORDER_PASSED + MEASURED - 1)
    };
    let run = Run { from: BORDER_PASSED, ..run_of("resynced past a border".to_string(), probe) };
    assert!(count(&run) < 10);
}

/// The short form's join, and its last tick: the walk enters the first cell the server met after
/// the capsule at some 4,830, three borders after it met it.
const SHORT: (u32, u32) = (4_601, 5_300);

/// The short form of the first, on every push. The join's own correction is the only one, where
/// two solvers that order a pair by their arenas' places are corrected ten times and more from
/// that cell on.
#[test]
fn traversal_joined_past_a_border_in_short() {
    let probe = Probed { join: SHORT.0, ..Probed::of(Scene::Traversal, SHORT.1) };
    let (_, outcome, _) = probed(&probe);
    let ticks: Vec<u32> = outcome.mismatches.iter().map(|tick| tick.0).collect();
    assert!(outcome.resyncs.is_empty());
    assert!(ticks.len() < 3, "corrected at {ticks:?}");
}

/// The short join along the boxes, and its last tick.
const SHORT_ALONG_BOXES: (u32, u32) = (301, 1_000);

/// The short form of the pressed joins, on every push, with the boxes `Fixed` bodies and with
/// them colliders alone: what stands is first in a pair on both ends, claimed or not, so the
/// two are corrected at the same ticks. A client that takes a `Fixed` body no claim holds for a
/// kinematic one orders its pairs by key, which the server does not, and is corrected ten times
/// and more.
#[test]
fn traversal_joined_along_fixed_boxes_in_short() {
    let (seed, _) = STATICS[0];
    let corrected = |beside| {
        let way = Way { beside, ..Way::PLAIN };
        let (join, last) = SHORT_ALONG_BOXES;
        let probe = Probed { join, way, ..Probed::of(Scene::Traversal, last) };
        let (_, outcome, _) = probed(&probe);
        assert!(outcome.resyncs.is_empty());
        outcome.mismatches.iter().map(|tick| tick.0).collect::<Vec<u32>>()
    };
    let fixed = corrected(Beside::Fixed(seed));
    assert!(fixed.len() < 3, "corrected at {fixed:?}");
    assert_eq!(fixed, corrected(Beside::Statics(seed)));
}
