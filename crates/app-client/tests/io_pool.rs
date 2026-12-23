//! `io-pool` (`docs/verification.md`, "Client IO pool size" and "Utility QoS and IO on Apple";
//! D173): how many threads the client's IO pool should have and of which class, read under a
//! streamed walk. The world is `memory-m3`'s first: `field-500k` cooked here into one raw pack on
//! disk, (0, 0) pinned, a player who joins in (-2, -2) and crosses the sixteen borders of a closed
//! square, streamed by the client's own driver and stepped at the tick's pace on N workers, on
//! `lactose-rhi-null`. What contends is threads, so no GPU is asked for.
//!
//! It reads meshes and blocks, for a field has no texture and no terrain: no region here is a
//! heavy one.
//!
//! # The arms
//!
//! Nine, each the whole walk over a store, a pool and a world of its own, run in order and then
//! in reverse in one process ([`ARMS`]).
//!
//! - *Utility* is the pool as shipped. *No class* gives `Io::start` alone a platform whose
//!   threads enter no class ([`Unclassed`]): macOS puts the IO of a utility thread in a tier it
//!   may throttle, and setting an IO policy on such a thread takes its class away, so a thread
//!   is never of the class for the CPU and of the first tier for the disk.
//! - *Cold* is a fresh copy of the pack that is in no cache, one for each arm and pass, so a
//!   region's first read is the disk's and a region taken back is warm, as in the game. An arm
//!   whose reads of 64 KiB and more do not take three times the warm arm's of as many threads,
//!   at the median, is not shown cold. *Warm* is the pack read whole before the walk, as a
//!   session's second visit finds it.
//! - *Beside a competing read*: a process of no class reads a second copy past the cache again
//!   and again while the arm runs. macOS is to hold a utility thread's read back only while IO
//!   of a higher tier is in flight on the device, or was in the last 25 ms, so here is where a
//!   throttle would show, and no usual machine. That it showed is read from arms 8 and 9, never
//!   taken as given.
//!
//! The cold arms, the pool with no class and the competing read are macOS's (`dd`'s uncached
//! reads and the IO tiers): elsewhere their figures say they are not read.
//!
//! # The figures
//!
//! By arm and pass. A *load frame* is a step begun before every region the world should hold was
//! drawn, from the join or a border on; the rest are *quiet*. A *read frame* is a step some part
//! of which ran while a pool's thread was in a read. Both are given for the join and for the
//! borders apart.
//!
//! *Drawn* is from a border's `move_to_region`, or the call of the step whose input holds the
//! join, to the return of the first step after which every region expected is on the scene with
//! nothing of its arrival still to copy (`RegionStatus::pending`). A read's *wait* is from its
//! submit to a pool's thread entering it, and its time from there to the thread's leaving it,
//! both from `lactose-io`'s spans. The *other caller* submits one small read of a file of its
//! own and one replace of 1 MiB just after the join's last read, each timed to its answer, and
//! the same two once the walk has ended and the pool is quiet; it does so in every arm, so its
//! replace is part of each arm's join.
//!
//! # The rules
//!
//! Fixed before the first full run and not moved after it. Both bounds, half a millisecond and
//! one second, are the coordinator's judgement: the first is the slice background work yields at
//! (architecture section 5.1), and the second is there because a region is asked for two regions
//! from the player and becomes active at one, so a whole region's side, 128 m at the least, is
//! crossed in between.
//!
//! A rule is answered only where two runs an hour apart answer it alike. A run answers nothing
//! from an arm not shown cold that should be; then there is no result and the row stays open.
//!
//! 1. *The pool's size.* The figure is the 90th percentile of the borders' read frames, both
//!    passes together. Contention is four threads' over one's by more than 0.5 ms, cold (arms 3
//!    and 1) or warm (6 and 4). With none, half the cores stays, for client and server. With it
//!    the client takes two threads if theirs is within 0.5 ms of one thread's, cold and warm, and
//!    one if not, provided that many draw every region within a second, cold; else a planner
//!    decides. No result if a pass of arms 1 to 6 has fewer than ten such frames, which it then
//!    counts, or if an arm's two passes differ in the figure by more than 0.25 ms.
//! 2. *The class.* Arm 8's longest time to drawn, the join's among them. Within a second, utility
//!    stays. Over it, with arm 9's at most half of it, a planner decides the class; with arm 9 no
//!    better than that, the throttle is not the cause and utility stays.
//! 3. *The queue.* The longer of the other caller's two waits at the join, in the cold arms with
//!    nothing beside them (1 to 3). Within a second in each, one FIFO queue stays; over it, a
//!    planner decides.
//!
//! Rules 2 and 3 have no result either where an arm's two passes fall on different sides of the
//! bound read: a second, and for arm 9 half of arm 8's. [`rules`] applies all three to one run
//! and prints its answers as `rule.*`.
//!
//! Rule 1 first read the 99th percentile of every load frame. Short runs showed that to be a
//! step of the join's own work, run beside no read, so the rule was changed to the frames its
//! question is about before the first full run, with no pool yet compared with another. The run
//! made next was killed at the runner's limit in its seventeenth walk of eighteen: it answered
//! no rule and is neither of the two, and its partial figures were seen. A quiet step here takes
//! about 1.6 ms at the median on a quiet M1, on the null device, and about 0.4 ms beside the
//! competing read, and a client's whole frame does more: "no contention" is read at that load.

mod disk;
mod figures;
mod requests;
mod rules;
mod walk;

use std::collections::BTreeMap;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use lactose_app::{Workers, start_executor};
use lactose_core::{Result, ThreadClass};
use lactose_io::{File, Io, IoConfig};
use lactose_scene_gen::Field;
use lactose_task::{CoreTopology, Executor, Platform, StdPlatform, ThreadHandle, ThreadSpec};

use crate::support::field::{cook_field, square, write_pack};
use crate::support::lock;
use crate::timing::{enter, figure, measured_workers, short};

use disk::{Competitor, Directory, copy_uncached};
use figures::Pass;
use requests::Requests;
use walk::{Answered, SMALL, Walk, ask};

/// The frames from the join, and from each border, to the next: a second of ticks, over which
/// the slowest arm's regions are long drawn. A stage that needs more takes them and counts them.
const DWELL: u32 = 60;

/// The reads of the join: the baseline and the block of each of the 24 regions around it, the
/// blocks once the baselines that name them are decoded.
const JOIN_READS: usize = 48;

/// The longest the join's reads are waited for by the other caller.
const PATIENCE: Duration = Duration::from_secs(30);

/// One configuration of the pool, the pack and the machine.
#[derive(Clone, Copy, Debug)]
struct Arm {
    number: u32,
    threads: u32,
    /// Whether the pool's threads enter their class, as shipped.
    classed: bool,
    cold: bool,
    /// Whether the competing read runs beside it.
    contested: bool,
}

impl Arm {
    const fn new(number: u32, threads: u32, cold: bool) -> Self {
        Self { number, threads, classed: true, cold, contested: false }
    }

    /// The arm of a warm pack whose reads this one's are held to.
    fn warm(self) -> u32 {
        match self.threads {
            1 => 4,
            2 => 5,
            _ => 6,
        }
    }
}

const ARMS: [Arm; 9] = [
    Arm::new(1, 1, true),
    Arm::new(2, 2, true),
    Arm::new(3, 4, true),
    Arm::new(4, 1, false),
    Arm::new(5, 2, false),
    Arm::new(6, 4, false),
    Arm { classed: false, ..Arm::new(7, 4, true) },
    Arm { contested: true, ..Arm::new(8, 4, true) },
    Arm { classed: false, contested: true, ..Arm::new(9, 4, true) },
];

/// The arms a short run keeps.
const SHORT: [u32; 3] = [4, 6, 8];

/// A platform whose threads enter no scheduling class, whatever class they are of: a new
/// thread of macOS has none.
#[derive(Default)]
struct Unclassed {
    started: Mutex<Vec<String>>,
}

impl Platform for Unclassed {
    fn topology(&self) -> CoreTopology {
        StdPlatform.topology()
    }

    fn spawn_thread(
        &self,
        spec: ThreadSpec,
        body: Box<dyn FnOnce() + Send + 'static>,
    ) -> Result<ThreadHandle> {
        lock(&self.started).push(spec.name.clone());
        let thread = std::thread::Builder::new().name(spec.name).spawn(body)?;
        Ok(ThreadHandle::new(move || thread.join().expect("a pool thread")))
    }
}

/// The pool of `arm`, each of its threads started by the platform the arm is of.
fn pool(executor: &Executor, arm: Arm) -> Io {
    let config = IoConfig::new(NonZero::new(arm.threads).expect("a thread"));
    if arm.classed {
        return Io::start(&**executor.platform(), config).expect("a pool");
    }
    let platform = Unclassed::default();
    let io = Io::start(&platform, config).expect("a pool");
    let mut started = platform.started.into_inner().expect("no thread panicked");
    started.sort();
    let expected: Vec<_> = (0..arm.threads).map(|index| format!("io-{index}")).collect();
    assert_eq!(started, expected, "the pool's threads are the ones that enter no class");
    io
}

/// The other caller's files in `dir`: one to read beside the join and one after the walk,
/// each in no cache where the arm is cold.
fn small_files(executor: &Executor, io: &Io, dir: &Directory, cold: bool) -> [File; 2] {
    let written = dir.join("small");
    std::fs::write(&written, vec![0x5A; SMALL as usize]).expect("a small file");
    ["small-join", "small-quiet"].map(|name| {
        let path = dir.join(name);
        if cold {
            copy_uncached(&written, &path);
        } else {
            std::fs::copy(&written, &path).expect("a copy");
        }
        executor.block_on(io.open(path)).expect("the small file opens")
    })
}

/// The number the pool's spans give `file`.
fn number(file: &File) -> u64 {
    file.id().to_string().parse().expect("a file's number")
}

/// Runs `arm` once over the pack at `pack`, its own files in `dir`.
fn run(
    executor: &Executor,
    requests: &'static Requests,
    arm: Arm,
    pack: &Path,
    dir: PathBuf,
) -> Pass {
    let dir = Directory::new(dir);
    let mounted = if arm.cold {
        let copy = dir.join("cold.pack");
        copy_uncached(pack, &copy);
        copy
    } else {
        drop(std::fs::read(pack).expect("the pack"));
        pack.to_owned()
    };
    let competitor = arm.contested.then(|| {
        let copy = dir.join("beside.pack");
        copy_uncached(pack, &copy);
        Competitor::start(copy)
    });

    let io = pool(executor, arm);
    let [beside, quiet] = small_files(executor, &io, &dir, arm.cold);
    let others = [number(&beside), number(&quiet)];
    let replaced = dir.join("replaced");
    let mut walk = Walk::new(executor, io.clone(), mounted, DWELL);

    let mut frames = Vec::new();
    let mut caller = None;
    let join = walk.join(&mut frames, || {
        let read = requests.after_reads(JOIN_READS);
        let (executor, io, replaced) = (executor.clone(), io.clone(), replaced.clone());
        caller = Some(std::thread::spawn(move || {
            read.recv_timeout(PATIENCE).expect("the join's reads");
            ask(&executor, &io, &beside, replaced)
        }));
    });
    let mut stages = vec![join];
    let borders = if short() { 1 } else { 16 };
    stages.extend(square().take(borders).map(|to| walk.cross(to, &mut frames)));
    // Waited for here and not at the join, which it may outlast.
    let joined: Answered = caller.expect("the caller").join().expect("the other caller");
    let rested = ask(executor, &io, &quiet, replaced);
    drop(quiet);
    walk.stop();
    // The pool has stopped: no request is still open.
    let mut requests = requests.take();
    requests.retain(|request| request.is_read() && request.made >= join.asked);

    let competed = competitor.map(|competitor| {
        let (read, whole) = (competitor.stop(), std::fs::metadata(pack).expect("the pack").len());
        assert!(read >= whole, "the competing read read the pack through: {read} bytes");
        read
    });
    let pass = Pass { frames, stages, requests, others, joined, rested, competed };
    assert_eq!(pass.reads_of(0).count(), JOIN_READS, "the join's reads");
    if !arm.cold {
        // With every read a copy from memory the join's blocks are in their frame at once, and
        // the renderer copies them over several.
        assert!(join.drawn > join.entered, "drawn is not the driver's word");
    }
    pass
}

#[test]
#[ignore = "a measurement: run in release by `cargo xtask measure io-pool`"]
fn the_walks_reads_by_pool_and_class() {
    let workers = Workers { frame_workers: Some(measured_workers()), ..Workers::default() };
    let executor = start_executor(workers).expect("an executor");
    enter(ThreadClass::FrameCritical);
    let requests = Requests::listen();
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("io-pool");
    let dir = Directory::new(dir.join(std::process::id().to_string()));
    let pack = dir.join("field.pack");
    let bytes = write_pack(&pack, cook_field(&Field::field_500k()).iter());
    figure("pack_bytes", bytes);
    figure("dwell_frames", DWELL);

    let mut arms: Vec<_> =
        ARMS.into_iter().filter(|arm| !short() || SHORT.contains(&arm.number)).collect();
    if !cfg!(target_os = "macos") {
        for arm in arms.extract_if(.., |arm| arm.cold) {
            let why = "not read: its uncached files, and the class it reads, are macOS's";
            figure(&format!("arm-{}", arm.number), why);
        }
    }
    let mut passes: BTreeMap<u32, Vec<Pass>> = BTreeMap::new();
    for arm in arms.iter().chain(arms.iter().rev()) {
        let beside = dir.join(&format!("arm-{}", arm.number));
        let pass = run(&executor, requests, *arm, &pack, beside);
        let of = passes.entry(arm.number).or_default();
        of.push(pass);
        of[of.len() - 1].report(&format!("arm-{}.pass-{}", arm.number, of.len()));
    }
    executor.shutdown();

    let judged = arms.iter().map(|arm| {
        let warm = arm.cold.then(|| &passes[&arm.warm()][..]);
        (arm.number, figures::judged(&format!("arm-{}", arm.number), &passes[&arm.number], warm))
    });
    let judged = judged.collect();
    let said = |answer: rules::Answer| answer.unwrap_or_else(|why| format!("no result: {why}"));
    figure("rule.pool_size", said(rules::pool_size(&judged)));
    figure("rule.class", said(rules::class(&judged)));
    figure("rule.queue", said(rules::queue(&judged)));
}
