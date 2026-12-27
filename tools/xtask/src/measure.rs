//! `cargo xtask measure`: the measurements the milestone criteria rest on, each written to a
//! result file in `docs/results` (architecture section 20; milestone 1 plan, section 4 and
//! decision 5.11).
//!
//! A measurement is an ignored release test that prints its figures, the netcode spike's
//! ten-minute replays, the WHISK benchmark, the headless binary's 120-tick run, or the
//! edit-to-playing loop. A test on a Vulkan device runs under the driver `--driver` names with
//! no layer (`vulkan::Run::measured`), and its file's header adds the device's identity as
//! `vulkaninfo` reports it under the same environment. A test prints each figure
//! as a line `measure: <name> <value>` on its standard output, which nextest passes through
//! under `--no-capture`: the test needs no path from this command and stays runnable by
//! hand, and the line is the one contract between them; for the spike's replays the contract
//! is instead the one JSON object each prints. A test that prints no figure, a figure line
//! that does not read, or a figure named twice fails the measurement. Every result file opens
//! with the
//! header the plan names: the CPU and operating system, the topology the executor detected,
//! the workers used, the commit, the build profile, the command, and the load average before
//! and after the run (on Windows, the processor's idle share over it, sampled through WMI).
//!
//! Not a check of any criterion (`spike-net`'s two counts aside): nothing is printed to
//! standard output, progress and the measurements' own output go to standard error, and times
//! are printed and written, never compared with a threshold.

use std::fmt::Write as _;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::client::CLIENT;
use crate::test_targets::TARGET;
use crate::{pace, vulkan};

mod dispatch;
mod frame;
mod memory;
mod surfaces;

/// The variable a test reads to cut its repetitions in a short run.
pub const SHORT_VAR: &str = "LACTOSE_MEASURE_SHORT";

/// The variable and value by which a process asks the device tests of a crate that runs on more
/// than one backend for native Metal; a Vulkan run clears the variable (`vulkan::CLEARED`).
pub const METAL_BACKEND: (&str, &str) = ("LACTOSE_GPU_BACKEND", "metal");
/// The variable that names the machine in the file names, in place of the CPU's slug.
pub const MACHINE_VAR: &str = "LACTOSE_MEASURE_MACHINE";
/// The variable the cost tests read for N, the frame workers of plan decision 5.1, in place
/// of the topology's: a count above zero, refused before anything builds otherwise, passed
/// to the tests and recorded in the header; empty, it is unset, as the tests read it.
pub const WORKERS_VAR: &str = "LACTOSE_MEASURE_WORKERS";
/// The prefix of a figure line in a measurement's standard output.
pub const FIGURE_PREFIX: &str = "measure: ";
/// The edit-to-playing figure is the median of this many edits at each site (decision 5.9).
const EDITS_PER_SITE: u32 = 5;
/// The default output directory, relative to the repository root.
pub const RESULTS: &str = "docs/results";
/// The edit-to-playing copy's directory, relative to the target directory: the worktree in
/// `tree`, its target directory in `target`.
const COPY_DIR: &str = "measure/edit-to-playing";

/// How a measurement runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    /// An ignored test, run in release.
    Test {
        /// The package.
        package: &'static str,
        /// The test target: the package's one, [`TARGET`], or one that `[test_targets]` of
        /// `ci-policy.toml` keeps a binary of its own (D150).
        target: &'static str,
        /// Its integration test file, relative to the repository root: a module of the
        /// target named after the file, or the target's own root.
        file: &'static str,
        /// The test's path inside the file's module.
        test: &'static str,
    },
    /// An ignored test on a Vulkan device, run in release as [`Test`](Self::Test) is, under
    /// the environment of [`vulkan::Run::measured`]; `--no-device` leaves it out.
    Device {
        /// The package.
        package: &'static str,
        /// Its integration test file, as [`Test`](Self::Test)'s.
        file: &'static str,
        /// The test's path inside the file's module.
        test: &'static str,
    },
    /// An ignored test on a Vulkan device, run as [`Device`](Self::Device) is, once under each
    /// of [`Options::drivers`], each run with the engine's shaders cooked and a source salted
    /// for it ([`salted_source`]) cooked before its window opens: `gpu-cost`.
    GpuCost {
        /// The package.
        package: &'static str,
        /// Its integration test file, as [`Test`](Self::Test)'s.
        file: &'static str,
        /// The test's path inside the file's module.
        test: &'static str,
    },
    /// `scene-500k`: an ignored test on a device, run in release with no validator on each of
    /// [`Options::backends`], with the engine's shaders cooked; before it the driver's verdict
    /// on where its timestamps may be written (decision 5.17 of the milestone 3 plan), and its
    /// pipelines made cold and warm. A file is written where
    /// [`trusted`](crate::condition::trusted) finds the run may be relied on.
    SceneField {
        /// The package.
        package: &'static str,
        /// Its integration test file, as [`Test`](Self::Test)'s.
        file: &'static str,
        /// The test's path inside the file's module.
        test: &'static str,
    },
    /// `surface-dispatch`: `scene-500k`'s two tests as they are, on each of
    /// [`Options::backends`] but KosmicKrisp, with the shaders of `shaders/` cooked for a
    /// `switch` of so many surfaces: the cooks, the warm-up of Metal's own cache, the frames and
    /// the pipelines' creation, each alone under `--part`. A file is written whatever it reads,
    /// and says where it is no reading.
    SurfaceDispatch {
        /// The package.
        package: &'static str,
        /// Its integration test file, as [`Test`](Self::Test)'s.
        file: &'static str,
        /// The frames' test's path inside the file's module.
        test: &'static str,
    },
    /// Criterion 1 (`triangle`): the client binary's fixed-frame run, in release, under every
    /// validator the host's pinned layer has, and each validator's canary in a process of its
    /// own beside it, once under each of [`Options::drivers`], judged by decision 5.10's rule
    /// ([`vulkan::judge`]).
    Triangle,
    /// `scene-frame`: the client binary's two fixed-frame runs over cooked packs
    /// ([`FixedRun`](crate::client::FixedRun)), in release, under every validator of each of
    /// [`Options::backends`] with their canaries first, criteria 1(c) and 5(b) of the
    /// milestone 3 plan. A backend whose comparisons do not both hold has no file.
    SceneFrame,
    /// `frame-pace`: the client binary's paced run with its stamps, in release, no validator
    /// on, once under each of [`Options::drivers`]: at real time, then, where the swapchain
    /// reports display times, the floor run, made again from the fitted refresh where it
    /// swept fewer than twice, and on Windows the run again minimised ([`pace`]).
    FramePace,
    /// The netcode spike's ten-minute replays (`REPLAYS`), ignored tests run in release one
    /// at a time, each of which prints its figures as one JSON object.
    SpikeReplays,
    /// `memory-m3`: the ignored tests of `lactose-app-client`'s `memory` target
    /// (`memory::WORLDS`), one at a time, in release with no validator on each of
    /// [`Options::backends`], into one pair of files a backend.
    Memory,
    /// `cargo bench -p lactose-task --bench whisk`, which writes its own pair of files.
    TaskBench,
    /// `cargo run -p lactose-app-headless -- 120`, dev profile.
    Headless,
    /// The edit-to-playing loop of decision 5.9.
    EditToPlaying,
    /// `rhi-conformance`: the gate's Vulkan step (`cargo xtask gpu --only vulkan`), once under
    /// each of [`Options::drivers`] and again under GPU-assisted validation where the driver
    /// takes it, each run's report under the target directory written out under a header of
    /// its own ([`conformance_markdown`]).
    Conformance,
}

impl Run {
    /// Whether `--short` cuts its repetitions, or the spike's replays, and so marks its files
    /// as short. The headless run has none to cut, and edit-to-playing keeps its five and
    /// `triangle` and `scene-frame` their frames so that a short run still yields the
    /// criterion's proof.
    #[must_use]
    pub const fn cut_by_short(self) -> bool {
        matches!(
            self,
            Self::Test { .. }
                | Self::Device { .. }
                | Self::GpuCost { .. }
                | Self::SceneField { .. }
                | Self::SurfaceDispatch { .. }
                | Self::FramePace
                | Self::SpikeReplays
                | Self::Memory
                | Self::TaskBench
        )
    }

    /// Whether it needs a device, a Vulkan one but where [`on_metal`](Self::on_metal) says
    /// more.
    #[must_use]
    pub const fn on_device(self) -> bool {
        matches!(
            self,
            Self::Device { .. }
                | Self::GpuCost { .. }
                | Self::SceneField { .. }
                | Self::SurfaceDispatch { .. }
                | Self::Triangle
                | Self::SceneFrame
                | Self::FramePace
                | Self::Memory
                | Self::Conformance
        )
    }

    /// Whether it runs on `lactose-rhi-metal` too: with `--backend metal` there alone, and with
    /// no flag on macOS there first ([`Options::backends`]).
    #[must_use]
    pub const fn on_metal(self) -> bool {
        matches!(
            self,
            Self::SceneFrame
                | Self::SceneField { .. }
                | Self::SurfaceDispatch { .. }
                | Self::Memory
        )
    }

    /// The package, file and test of an ignored test, on a device or not.
    const fn ignored_test(self) -> Option<(&'static str, &'static str, &'static str)> {
        match self {
            Self::Test { package, file, test, .. }
            | Self::Device { package, file, test }
            | Self::GpuCost { package, file, test }
            | Self::SceneField { package, file, test }
            | Self::SurfaceDispatch { package, file, test } => Some((package, file, test)),
            _ => None,
        }
    }

    /// The test target of an ignored test.
    const fn target(self) -> &'static str {
        if let Self::Test { target, .. } = self { target } else { TARGET }
    }
}

/// One measurement: its name, the file stem of its result files.
#[derive(Clone, Copy, Debug)]
pub struct Measurement {
    /// The name `cargo xtask measure` takes and the stem its result files start with.
    pub name: &'static str,
    /// What it measures, one sentence for the file's opening line.
    pub what: &'static str,
    /// Where its threshold is stated, or that it has none.
    pub threshold: &'static str,
    /// How it runs.
    pub run: Run,
}

const fn test(package: &'static str, file: &'static str, test: &'static str) -> Run {
    Run::Test { package, target: TARGET, file, test }
}

const fn device(package: &'static str, file: &'static str, test: &'static str) -> Run {
    Run::Device { package, file, test }
}

/// Every measurement, in the order `--all` runs them.
pub const MEASUREMENTS: [Measurement; 26] = [
    Measurement {
        name: "tick-100k",
        what: "Criterion 1: the median step of the 100k scene on one frame worker and on N, S and the projected eight-core tick",
        threshold: "architecture section 22; milestone 1 plan, section 4 and decision 5.1",
        run: test("lactose-sim", "crates/sim/tests/cost.rs", "cost_of_a_tick_at_100k_rows"),
    },
    Measurement {
        name: "physics-phase",
        what: "Criterion 4: the sync, step and write-back of 100k rows with 2,000 awake bodies on Rapier",
        threshold: "architecture section 22; milestone 1 plan, section 4",
        run: test(
            "lactose-app",
            "crates/app/tests/cost.rs",
            "cost_of_the_physics_phase_at_100k_rows",
        ),
    },
    Measurement {
        name: "composed-tick",
        what: "The 100k scene with 2,000 bodies on Rapier beside it, on one frame worker and on N",
        threshold: "none: recorded beside criteria 1 and 4 (milestone 1 plan, section 4)",
        run: test("lactose-app", "crates/app/tests/cost.rs", "composed::cost_of_the_composed_tick"),
    },
    Measurement {
        name: "reload-100k",
        what: "The full diff of a 100k-row region reloaded in place on Rapier (D124)",
        threshold: "none: recorded (docs/verification.md)",
        run: test("lactose-app", "crates/app/tests/cost.rs", "cost_of_a_100k_reload"),
    },
    Measurement {
        name: "region-cycle",
        what: "A region of 100,000 cooked rows, with every record an unload writes, let go and taken back sixty times by an anchor on a headless world over the asset store: the unload's diff, the reload's decode and apply, the baseline resident, the overlay whole-component and field-level, the store's steps and lookups, the hash over the loaded regions and each loader's longest call",
        threshold: "none: recorded (milestone 3 plan, section 4; docs/verification.md)",
        run: test("lactose-app", "crates/app/tests/cycle.rs", "cost_of_a_region_cycle"),
    },
    Measurement {
        name: "server-regions",
        what: "The headless binary's world over `field-500k` with thirty-two scripted players apart, together and apart again for ten minutes, no network and no device: what a resident region costs a server in bytes, rows and a step, the step that takes one in and the step that lets some go for each number that occurs, the step that lets six go, how long a region is waited for, the loads cancelled, and what stands at the end that no region holds",
        threshold: "milestone 4 plan, decision 5.10: 4 ms at the median for the most regions a step lets go",
        run: Run::Test {
            package: "lactose-app",
            target: "server_regions",
            file: "crates/app/tests/server_regions.rs",
            test: "cost_of_a_servers_regions",
        },
    },
    Measurement {
        name: "bone-bodies",
        what: "200 characters with a Rapier body on each of their sixteen bones, against none",
        threshold: "none: recorded (docs/verification.md)",
        run: test("lactose-app", "crates/app/tests/cost.rs", "cost_of_bone_bodies_on_rapier"),
    },
    Measurement {
        name: "prediction-slot",
        what: "Criterion 5: the take and the restore of a prediction slot on the spike's thrown scene with Rapier",
        threshold: "architecture section 22; milestone 1 plan, section 4",
        run: test("lactose-app", "crates/app/tests/spike.rs", "cost_of_a_prediction_slot"),
    },
    Measurement {
        name: "rollback-seven-ticks",
        what: "Criterion 7: a seven-tick rollback on the spike's thrown scene with Rapier",
        threshold: "none: recorded (architecture section 22; milestone 1 plan, section 4)",
        run: test("lactose-app", "crates/app/tests/spike.rs", "cost_of_a_seven_tick_rollback"),
    },
    Measurement {
        name: "spike-net",
        what: "Criterion 7: the netcode spike's four scenes under the clock script and on the server's clock: the correction rate, the largest absorbed difference per kind, rollback cost per tick, and divergence",
        threshold: "none: recorded (architecture section 22; milestone 1 plan, section 4)",
        run: Run::SpikeReplays,
    },
    Measurement {
        name: "sim-skeleton",
        what: "Criterion 6: the sim skeleton of 200 characters; figure (b) is the criterion's",
        threshold: "architecture section 22; milestone 1 plan, section 4",
        run: test("lactose-anim", "crates/anim/tests/cost.rs", "the_sim_skeleton_budget"),
    },
    Measurement {
        name: "whisk",
        what: "Milestone 0's WHISK benchmark, which writes its own pair of files",
        threshold: "crates/task/README.md",
        run: Run::TaskBench,
    },
    Measurement {
        name: "headless-120",
        what: "The headless binary's 120-tick run and the world hash it prints",
        threshold: "none: its hash on x86-64 equals the M1's at the same commit (milestone 1 plan, section 4)",
        run: Run::Headless,
    },
    Measurement {
        name: "edit-to-playing",
        what: "Criterion 9: from saving a one-line change to the headless binary's report line, both edits of decision 5.9",
        threshold: "architecture section 22; milestone 1 plan, section 4 and decision 5.9",
        run: Run::EditToPlaying,
    },
    Measurement {
        name: "extract-50k",
        what: "Milestone 2's criterion 4: extract's pass over 100k rows with 50,000 moved, writing the device's ring and a snapshot of 5,000 presented rows, each alone, on one worker, and again on null, with two null arms beside (10,000 presented rows, and a pass that sorts)",
        threshold: "1 ms for the median on the device (milestone 2 plan, section 4, criterion 4; verification row 16)",
        run: device(
            "lactose-app-client",
            "crates/app-client/tests/extract.rs",
            "cost_of_extract_at_50k_dirty_rows",
        ),
    },
    Measurement {
        name: "remote-upload-5k",
        what: "Milestone 2's criterion 5: the remote upload of 5,000 interpolated entities into the device's ring, paced at 144 Hz, one writer pushing every slot at 30 Hz",
        threshold: "1 ms for the median of the paced frames that began and ended on a performance core, every frame on a machine with one class of core, with their share, and no verdict with under a tenth of them or with the numbering flagged; their P99 over 2 ms a finding (milestone 2 plan, section 4, criterion 5; D164; verification rows 19 and 102)",
        run: device(
            "lactose-app-client",
            "crates/app-client/tests/upload.rs",
            "cost_of_the_remote_upload_of_5k",
        ),
    },
    Measurement {
        name: "record-stall",
        what: "A frame's record of the minimal renderer on null beside the composed tick's physics phase, at a physics reservation of one frame worker and of two, and alone",
        threshold: "none: recorded, and `RECORD_RESERVATION` is read from it (milestone 2 plan, section 4 and decision 5.16; verification row 21; D162)",
        run: test(
            "lactose-app-client",
            "crates/app-client/tests/stall.rs",
            "the_record_beside_the_physics_phase",
        ),
    },
    Measurement {
        name: "io-pool",
        what: "The client's IO pool of one, two and four threads under `field-500k` streamed on null around a player who joins and crosses sixteen region borders, over a pack in no cache and one in memory, with its threads of their class and of none, and beside a competing read: the frames while regions load and the rest, the time to drawn, each read's wait and its time, and another caller's two requests",
        threshold: "the three rules of its test's own text, read of two runs an hour apart (docs/verification.md, `Client IO pool size` and `Utility QoS and IO on Apple`; D173)",
        run: test(
            "lactose-app-client",
            "crates/app-client/tests/io_pool.rs",
            "the_walks_reads_by_pool_and_class",
        ),
    },
    Measurement {
        name: "triangle",
        what: "Milestone 2's criterion 1: the client binary's fixed-frame run of 600 frames and seven instances under every validator the host's pinned layer has, the last frame's offscreen target read back and held to the CPU reference, and each validator's canary in a process of its own beside it",
        threshold: "no pixel outside decision 5.1's margin wrong, each canary heard, no other message and nothing at warn or above (milestone 2 plan, section 4, criterion 1; decision 5.10)",
        run: Run::Triangle,
    },
    Measurement {
        name: "gpu-cost",
        what: "Ten thousand indexed draws as draws, as one multi-draw and as one indirect draw over a compacted index buffer, record and submit apart with each one's thread and the render pass's GPU time by timestamps; 96 pipelines source-cold, specialisation-cold and from a reloaded cache, with the hit bits",
        threshold: "none: recorded (milestone 2 plan, section 4; verification rows 15 and 34, and the plan's decision 5.7)",
        run: Run::GpuCost {
            package: "lactose-app-client",
            file: "crates/app-client/tests/gpu.rs",
            test: "cost_of_draws_and_pipelines",
        },
    },
    Measurement {
        name: "frame-pace",
        what: "The client binary shown and paced by its timer root, each frame and each present call stamped: the lateness of each frame's first tick, the record, its width and longest job, the submit and the hold, the present call's parts, `waiting`, and the latch's age at the display against the floor swept across the refresh",
        threshold: "none: recorded; the lateness read against D144's 1 ms on Windows and D156's 50 us on macOS, and D162's four readings (milestone 2 plan, section 4, row `frame-pace`)",
        run: Run::FramePace,
    },
    Measurement {
        name: "scene-500k",
        what: "Milestone 3's criteria 2 and 3: the GPU's time for the frame of `field-500k`, cooked, packed, streamed through the asset store and drawn at 2560 by 1440 with no validator, sixty frames after ten seconds of them at each of three stations with no light and lit by 256; the cull's verdict and the counts at each station, the pipelines made cold and warm, and the memory of the frame's transients",
        threshold: "the median of the sixty frames with no light at each station: 4 ms on the M1 on native Metal (criterion 3), 2 ms on an RTX 3060-class GPU on Vulkan (criterion 2), and nothing under MoltenVK or KosmicKrisp (milestone 3 plan, section 4 and decisions 5.2 to 5.4 and 5.17)",
        run: Run::SceneField {
            package: "lactose-app-client",
            file: "crates/app-client/tests/gpu/scene.rs",
            test: "the_fields_frame_at_each_station",
        },
    },
    Measurement {
        name: "scene-frame",
        what: "Milestone 3's criteria 1(c) and 5(b): the client binary's fixed-frame runs over cooked packs, of 600 frames over the reduced scene once its region has loaded and of 150 of the walk's from the join over the characters on the terrain, under every validator of the backend with their canaries first, each run's last frame read back and held to the host's",
        threshold: "both comparisons hold, each canary is heard and nothing else is said, or no file is written (milestone 3 plan, section 4, criteria 1(c) and 5(b))",
        run: Run::SceneFrame,
    },
    Measurement {
        name: "memory-m3",
        what: "What the client holds of host and device memory over milestone 3's streaming worlds, each in a process of its own, at 2560 by 1440 with no validator: `field-500k` around one player who crosses sixteen region borders, the walkers on their terrain, and `streaming` with a region that widens and is admitted again; by allocation tag, by asset kind, by renderer pool and by region, each time the driver is settled",
        threshold: "none: recorded, for milestone 3's budgets (its plan, section 4)",
        run: Run::Memory,
    },
    Measurement {
        name: "surface-dispatch",
        what: "What a cooked `switch` of 16 and of 128 surfaces costs the frame of `field-500k`, which draws the standard surface alone, and what 1, 16, 64 and 128 surfaces add to the creation of its 58 pipelines, cold and warm, on native Metal and under MoltenVK, over generated surfaces cooked into the engine's shaders with the pinned Slang; and each cook's time and bytes",
        threshold: "none: the frame is set beside the bound of 0.10 ms by rules fixed before it was read (`tools/xtask/src/measure/dispatch.rs`), and a planner's decision follows the file (milestone 3 plan, section 3; `docs/proposals/artist-surfaces.md`)",
        run: Run::SurfaceDispatch {
            package: "lactose-app-client",
            file: "crates/app-client/tests/gpu/scene.rs",
            test: "the_fields_frame_at_each_station",
        },
    },
    Measurement {
        name: "rhi-conformance",
        what: "Milestone 2's criterion 2: the gate's Vulkan step, every device test of `lactose-rhi-vulkan`, `lactose-render-graph`, `lactose-renderer` and `lactose-app-client` in a process of its own under the pinned layer, the validators' canaries first: the cases run, the capabilities the device reports, each canary's message and the count of other messages by source",
        threshold: "decision 5.10's rule: every case passes or skips for a reason it names, each canary is heard, and no other message is sent (milestone 2 plan, section 4 and criterion 2)",
        run: Run::Conformance,
    },
];

/// The measurement named `name`.
#[must_use]
pub fn find(name: &str) -> Option<&'static Measurement> {
    MEASUREMENTS.iter().find(|m| m.name == name)
}

/// The netcode spike's test file, whose replays [`Run::SpikeReplays`] runs.
const SPIKE_FILE: &str = "crates/app/tests/spike.rs";

/// One of the netcode spike's ten-minute replays: an ignored test that replays one scene on
/// one clock and prints its report.
#[derive(Clone, Copy, Debug)]
struct Replay {
    /// The test's name in [`SPIKE_FILE`].
    test: &'static str,
    /// Whether a short run keeps it: the dynamic capsule on each clock, the cheapest pair
    /// (about 28 s of the eight's 223 s on the M1), since a replay is ten minutes of ticks
    /// however it is run and a runner's short run must fit its job beside the rest.
    short: bool,
}

impl Replay {
    const fn run(self) -> Run {
        test("lactose-app", SPIKE_FILE, self.test)
    }
}

/// The replays `spike-net` runs, in the file's order: every `ten_minutes_of_` test but the
/// claim on approach, which the file does not record.
const REPLAYS: [Replay; 8] = [
    Replay { test: "ten_minutes_of_the_dynamic_capsule_with_the_clock_script", short: true },
    Replay { test: "ten_minutes_of_the_dynamic_capsule_on_the_server_clock", short: true },
    Replay { test: "ten_minutes_of_the_kinematic_character_with_the_clock_script", short: false },
    Replay { test: "ten_minutes_of_the_kinematic_character_on_the_server_clock", short: false },
    Replay { test: "ten_minutes_of_fifty_thrown_bodies_with_the_clock_script", short: false },
    Replay { test: "ten_minutes_of_fifty_thrown_bodies_on_the_server_clock", short: false },
    Replay { test: "ten_minutes_of_the_claim_in_contact_with_the_clock_script", short: false },
    Replay { test: "ten_minutes_of_the_claim_in_contact_on_the_server_clock", short: false },
];

/// The frame workers each replay's executor runs, `executor(4)` in the spike's `measure`.
const SPIKE_WORKERS: u32 = 4;

/// The most fixed colliders and proxies together a prediction world may hold at milestone 1
/// (plan decision 5.5), against each replay's `prediction_fixed_and_proxies`.
const PREDICTION_BOUND: u64 = 64;

/// The topology probe: an ignored test of `lactose-app` that prints what the executor
/// detects, run once before the measurements.
const PROBE: Run =
    test("lactose-app", "crates/app/tests/cost.rs", "the_topology_the_executor_detects");

// ---- The pure parts ----

/// The figures in `output`: every line `measure: <name> <value>`, in order. A line that
/// starts with the prefix and lacks a name without spaces or a value is an error, not a
/// figure dropped, and so is a name printed twice, which is two runs' output or a test's
/// slip, not one figure.
fn figures(output: &str) -> Result<Vec<(String, String)>, String> {
    let mut seen = std::collections::BTreeSet::new();
    output
        .lines()
        .filter_map(|line| line.strip_prefix(FIGURE_PREFIX).map(str::trim_end))
        .map(|rest| match rest.split_once(' ') {
            Some((name, value)) if !name.is_empty() && !value.trim().is_empty() => {
                if !seen.insert(name) {
                    return Err(format!("the figure `{name}` is printed twice"));
                }
                Ok((name.to_owned(), value.trim().to_owned()))
            }
            _ => Err(format!(
                "a figure line does not read as `{FIGURE_PREFIX}<name> <value>`: `{rest}`"
            )),
        })
        .collect()
}

/// A figure's value in the JSON file: a number where it reads as one; a JSON array, `true`,
/// `false` or `null` where it reads as one, as a replay's report holds them; else its text.
#[must_use]
fn json_value(value: &str) -> serde_json::Value {
    use serde_json::Value;
    if let Ok(whole) = value.parse::<i64>() {
        return whole.into();
    }
    match value.parse::<f64>() {
        Ok(number) if number.is_finite() => number.into(),
        _ => match serde_json::from_str(value) {
            Ok(parsed @ (Value::Array(_) | Value::Bool(_) | Value::Null)) => parsed,
            _ => value.into(),
        },
    }
}

/// The figures of one replay of the netcode spike: the one line of `output` that is a JSON
/// object, its report, with each value under `<scene>.<clock>.` and nested keys joined by
/// dots, an array as its JSON text. The scene is the report's `scene` with underscores for
/// its spaces; the clock is `clock_script` or `server_clock`, as its `clock_script` says.
/// Returns that prefix and the figures. A line that opens with `{` and is not a report is an
/// error, as are no report and two.
fn replay_figures(output: &str) -> Result<(String, Vec<(String, String)>), String> {
    use serde_json::Value;
    let mut reports = Vec::new();
    for line in output.lines().map(str::trim).filter(|line| line.starts_with('{')) {
        let report = match serde_json::from_str(line) {
            Ok(Value::Object(report)) => report,
            _ => return Err(format!("a line that opens with `{{` is not a JSON object: `{line}`")),
        };
        let scene = report.get("scene").and_then(Value::as_str).filter(|s| !s.is_empty());
        let clock = report.get("clock_script").and_then(Value::as_bool);
        let (Some(scene), Some(clock)) = (scene, clock) else {
            return Err(format!("a report names no `scene` and `clock_script`: `{line}`"));
        };
        let clock = if clock { "clock_script" } else { "server_clock" };
        let prefix = format!("{}.{clock}", scene.replace(' ', "_"));
        let mut found = Vec::new();
        for (key, value) in &report {
            if key != "scene" && key != "clock_script" {
                flatten(&format!("{prefix}.{key}"), value, &mut found);
            }
        }
        reports.push((prefix, found));
    }
    match <[_; 1]>::try_from(reports) {
        Ok([report]) => Ok(report),
        Err(reports) => Err(format!("{} lines are a replay's report; one must be", reports.len())),
    }
}

/// What a replay's figures must show for its file to stand: no server frame outside a
/// `Simulated` region, and the prediction world within [`PREDICTION_BOUND`]. Returns the
/// replay's count of fixed colliders and proxies.
fn check_replay(prefix: &str, figures: &[(String, String)]) -> Result<u64, String> {
    let count = |key: &str| {
        let name = format!("{prefix}.{key}");
        figures
            .iter()
            .find(|(n, _)| *n == name)
            .and_then(|(_, value)| value.parse::<u64>().ok())
            .ok_or_else(|| format!("the report has no count `{key}`"))
    };
    let frozen = count("server_frozen_ticks")?;
    if frozen != 0 {
        return Err(format!(
            "`{prefix}` ran {frozen} server frames with its region not `Simulated` \
             (`server_frozen_ticks`), so its corrections are not a simulated region's \
             (architecture section 9.4)"
        ));
    }
    let held = count("prediction_fixed_and_proxies")?;
    if held > PREDICTION_BOUND {
        return Err(format!(
            "`{prefix}`'s prediction world held {held} fixed colliders and proxies, over the \
             {PREDICTION_BOUND} of plan decision 5.5 (`prediction_fixed_and_proxies`)"
        ));
    }
    Ok(held)
}

/// `value`'s figures under `name`: an object's members under `name.<key>`, anything else as
/// its text, a string unquoted.
fn flatten(name: &str, value: &serde_json::Value, figures: &mut Vec<(String, String)>) {
    match value {
        serde_json::Value::Object(members) => {
            for (key, member) in members {
                flatten(&format!("{name}.{key}"), member, figures);
            }
        }
        serde_json::Value::String(text) => figures.push((name.to_owned(), text.clone())),
        other => figures.push((name.to_owned(), other.to_string())),
    }
}

/// The machine's name in a file name: the lower-case alphanumeric runs of `text` joined by
/// single hyphens, as the WHISK benchmark derives it.
#[must_use]
fn slug(text: &str) -> String {
    let mut slug = String::new();
    for character in text.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_owned()
}

/// The UTC date of `seconds` after the epoch as `YYYY-MM-DD` (days-to-civil, Howard
/// Hinnant's algorithm), as the WHISK benchmark computes it.
#[must_use]
fn date(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The stem of a result file: `<measurement>-<machine>-<date>`, then `-short` for a short run.
#[must_use]
fn file_stem(measurement: &str, machine: &str, date: &str, short: bool) -> String {
    let suffix = if short { "-short" } else { "" };
    format!("{measurement}-{machine}-{date}{suffix}")
}

/// The load averages in `uptime`'s output: what follows "load average" or "load averages".
#[must_use]
fn load_average(uptime: &str) -> Option<String> {
    let averages = uptime.rsplit_once("load average")?.1;
    let averages = averages.trim_start_matches(['s', ':', ' ']).trim();
    (!averages.is_empty()).then(|| averages.to_owned())
}

/// [`WORKERS_VAR`]'s value: none when unset or empty, else a count above zero.
fn workers_override(value: Option<&std::ffi::OsStr>) -> Result<Option<u32>, String> {
    let Some(value) = value.filter(|value| !value.is_empty()) else { return Ok(None) };
    value
        .to_str()
        .and_then(|text| text.parse::<u32>().ok())
        .filter(|&n| n > 0)
        .map(Some)
        .ok_or_else(|| {
            format!("{WORKERS_VAR} is `{}`, not a count above zero", value.to_string_lossy())
        })
}

/// The mean of the samples the WMI sampler printed over a run of `seconds`, a percentage:
/// every line that reads as a number but the first, which a fresh session's first query may
/// answer with no interval behind it. Anything else it printed is not a sample.
///
/// # Errors
/// Why there is no share, for the header: the sampler printed no sample, or only the first.
/// A run shorter than Windows PowerShell's start and two samples a second apart has none.
fn idle_share(samples: &str, seconds: f64) -> Result<f64, String> {
    let samples: Vec<f64> = samples
        .lines()
        .filter_map(|line| line.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .collect();
    let printed = match samples.as_slice() {
        [] => "no sample",
        [_] => "only its first sample, which is dropped,",
        [_, rest @ ..] => return Ok(rest.iter().sum::<f64>() / rest.len() as f64),
    };
    Err(format!("the run took {seconds:.1} s, and the sampler printed {printed} in it"))
}

/// The data of the value `name` in `reg query`'s output: what follows its type on the line
/// that names it.
#[must_use]
fn registry_value(output: &str, name: &str) -> Option<String> {
    let line = output.lines().map(str::trim).find(|line| line.starts_with(name))?;
    let (_, data) = line.split_once("REG_SZ")?;
    let data = data.trim();
    (!data.is_empty()).then(|| data.to_owned())
}

/// What the headless binary's report line says.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HeadlessReport {
    ticks: u64,
    frames: u64,
    behind: u64,
    /// As printed, `0x` and sixteen hexadecimal digits.
    hash: String,
}

/// The report line `<ticks> ticks in <frames> frames (<behind> behind), hash <hash>`.
#[must_use]
fn headless_report(line: &str) -> Option<HeadlessReport> {
    let (ticks, rest) = line.trim().split_once(" ticks in ")?;
    let (frames, rest) = rest.split_once(" frames (")?;
    let (behind, hash) = rest.split_once(" behind), hash ")?;
    let hash = hash.trim();
    let hex = hash.strip_prefix("0x")?;
    if hex.is_empty() || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(HeadlessReport {
        ticks: ticks.parse().ok()?,
        frames: frames.parse().ok()?,
        behind: behind.parse().ok()?,
        hash: hash.to_owned(),
    })
}

/// One site of the edit-to-playing loop: a line in a function body, which each edit follows
/// with one statement of its own.
#[derive(Clone, Copy, Debug)]
struct Site {
    /// The figure's prefix.
    name: &'static str,
    /// The file, relative to the repository root.
    file: &'static str,
    /// The line the statement follows, whole and without its line ending: exactly one line
    /// of the file.
    anchor: &'static str,
}

/// The two edits of decision 5.9: the sketch game's system, in `game-sim` since it left the
/// headless binary (D152), and the executor's start in `lactose-app`; both are libraries
/// the binary depends on.
const SITES: [Site; 2] = [
    Site {
        name: "sketch_system",
        file: "game/game-sim/src/sketch.rs",
        anchor: "    counter.0 = counter.0.wrapping_add(1);",
    },
    Site {
        name: "app_function",
        file: "crates/app/src/runtime.rs",
        anchor: "    let mut builder = Executor::builder();",
    },
];

/// `source` with the `n`th edit at `site`: one statement on a line of its own after the
/// anchor's, which differs from every other edit's, so each is a one-line change from the
/// build before it. The new line ends as the anchor's does, so that a file checked out with
/// CRLF line endings (git's `core.autocrlf` on Windows) keeps one line ending throughout.
/// Fails unless exactly one line is the anchor, and that line has an ending.
fn edited(source: &str, site: &Site, n: u32) -> Result<String, String> {
    let mut found = Vec::new();
    let mut end = 0;
    for line in source.split_inclusive('\n') {
        end += line.len();
        let text = line.strip_suffix('\n').map_or(line, |l| l.strip_suffix('\r').unwrap_or(l));
        if text == site.anchor {
            found.push((end, &line[text.len()..]));
        }
    }
    let [(end, ending)] = found[..] else {
        return Err(format!(
            "{}: {} lines are the edit's anchor `{}`; one must be",
            site.file,
            found.len(),
            site.anchor.trim()
        ));
    };
    if ending.is_empty() {
        return Err(format!("{}: the edit's anchor is the last line, with no ending", site.file));
    }
    let statement = format!("    let _ = std::hint::black_box({n}_u32);{ending}");
    Ok(format!("{}{statement}{}", &source[..end], &source[end..]))
}

/// The median of `values`.
#[must_use]
fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted.get(sorted.len() / 2).copied().unwrap_or(f64::NAN)
}

/// One physical device as `vulkaninfo`'s text output prints it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Gpu {
    /// Each `key = value` line of its sections, the first of each key.
    properties: Vec<(String, String)>,
    /// Each memory type's property flags, in the device's order.
    memory_types: Vec<u32>,
}

impl Gpu {
    /// The value of `key`, a version's parenthesised raw form dropped (`1.4.357 (4211045)`).
    /// Any other value is whole: a name may hold a part in parentheses of its own
    /// (`llvmpipe (LLVM 17.0.6, 256 bits)`).
    fn get(&self, key: &str) -> Option<&str> {
        let (_, value) = self.properties.iter().find(|(name, _)| name == key)?;
        if key.ends_with("Version") {
            return Some(value.split(" (").next().unwrap_or(value));
        }
        Some(value)
    }
}

/// The whole name of each device `info` lists, in its order.
fn device_names(info: &VulkanInfo) -> Vec<&str> {
    info.gpus.iter().filter_map(|gpu| gpu.get("deviceName")).collect()
}

/// The device an `--adapter` name chose ([`adapter_choice`]), and so how a run's `DeviceInfo`
/// line is held to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    /// The name `--adapter` gave.
    pub asked: String,
    /// Whether it is the chosen device's whole name, which a device listed after it may
    /// contain, as a D3D12-layered driver's `Microsoft Direct3D12 (<name>)` does: a run's
    /// device must then have that name whole, not one containing it.
    pub whole: bool,
}

impl Chosen {
    /// Whether a device named `name` is the one chosen.
    #[must_use]
    pub fn is(&self, name: &str) -> bool {
        if self.whole { name == self.asked } else { name.contains(&self.asked) }
    }

    /// The test [`is`](Self::is) holds a device's name to, as a refusal words it.
    fn test(&self) -> &'static str {
        if self.whole { "is not" } else { "does not contain" }
    }
}

/// The choice a run given `--adapter <asked>` holds itself to, where `chosen` is the one that
/// reached it, so that no run is given an adapter it is not held to, or held to one it was
/// not given.
///
/// # Errors
///
/// `--adapter` names an adapter and no choice of it reached the run, or a choice reached a
/// run that `--adapter` names none for, or another name's.
pub fn held<'c>(
    asked: Option<&str>,
    chosen: Option<&'c Chosen>,
) -> Result<Option<&'c Chosen>, String> {
    match (asked, chosen) {
        (None, None) => Ok(None),
        (Some(asked), Some(chosen)) if chosen.asked == asked => Ok(Some(chosen)),
        (Some(asked), None) => Err(format!(
            "`--adapter {asked}` reached a run with no device chosen of those `vulkaninfo` \
             lists, so nothing would hold the run to it"
        )),
        (asked, Some(chosen)) => Err(format!(
            "the device chosen for `--adapter {}` reached a run given {}",
            chosen.asked,
            asked.map_or_else(
                || "no `--adapter`".to_owned(),
                |asked| format!("`--adapter {asked}`")
            )
        )),
    }
}

/// Whether `asked` chooses one of the devices `matched`, those of a listing whose names
/// contain it, in its order: the one whose name alone contains it, or the one whose whole
/// name it is where that device is listed first of them and no other has the same name.
fn chooses_one(matched: &[&str], asked: &str) -> bool {
    match matched {
        [_] => true,
        [first, rest @ ..] => *first == asked && !rest.contains(&asked),
        [] => false,
    }
}

/// The device `--adapter <asked>` chooses of those `info` lists ([`chooses_one`]), refused
/// where it chooses none. `lactose-rhi-vulkan` takes the loader's first adapter whose name
/// contains the one asked, `vulkaninfo` lists them in the loader's order under the same
/// environment, and a run's `DeviceInfo` line names its device by that name alone: where two
/// devices' names contain it and it is neither's whole name, listed first, the line cannot
/// show which was meant. Two GPUs of one name, as both drivers' `Apple M1` under `--driver
/// system` on the M1, are refused whatever is given. Where its driver reports
/// `VK_MSFT_layered_driver`, the loader lists a D3D12-layered device after its native one, so
/// the native one's whole name chooses it; where the layered one is listed first, the native
/// name is refused.
fn adapter_choice(info: &VulkanInfo, asked: &str) -> Result<Chosen, String> {
    let names = device_names(info);
    let containing = |part: &str| -> Vec<&str> {
        names.iter().copied().filter(|name| name.contains(part)).collect()
    };
    let matched = containing(asked);
    if chooses_one(&matched, asked) {
        return Ok(Chosen { asked: asked.to_owned(), whole: matched.first() == Some(&asked) });
    }
    if matched.is_empty() {
        return Err(format!(
            "`--adapter {asked}` is a part of no device's name `vulkaninfo` lists, {names:?}"
        ));
    }
    let wholes: Vec<&str> =
        matched.iter().copied().filter(|name| chooses_one(&containing(name), name)).collect();
    let instead = if wholes.is_empty() {
        "; no whole name of them chooses one either".to_owned()
    } else {
        format!(
            ", or the whole name of one listed before every other whose name contains it, \
             {wholes:?}"
        )
    };
    Err(format!(
        "`--adapter {asked}` is a part of {} devices' names, {matched:?}, of which the backend \
         would take the loader's first: give a part of one device's name that no other's \
         contains{instead}",
        matched.len()
    ))
}

/// What `vulkaninfo` reports: the instance's version and every device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct VulkanInfo {
    instance: Option<String>,
    gpus: Vec<Gpu>,
}

/// Reads `vulkaninfo`'s full text output: the instance version's line, and after each
/// `GPU<n>:` line that device's properties and its memory types' `propertyFlags`.
fn vulkaninfo(text: &str) -> VulkanInfo {
    let mut info = VulkanInfo::default();
    let is_gpu = |line: &str| {
        line.strip_prefix("GPU")
            .and_then(|rest| rest.strip_suffix(':'))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    for line in text.lines() {
        let line = line.trim_end();
        if let Some(version) = line.strip_prefix("Vulkan Instance Version:") {
            info.instance = Some(version.trim().to_owned());
        } else if is_gpu(line) {
            info.gpus.push(Gpu::default());
        } else if let Some(gpu) = info.gpus.last_mut()
            && let Some((key, value)) = line.split_once(" = ")
        {
            let (key, value) = (key.trim(), value.trim());
            if key == "propertyFlags" {
                let hex = value.split(':').next().unwrap_or(value).trim_start_matches("0x");
                gpu.memory_types.push(u32::from_str_radix(hex, 16).unwrap_or(0));
            } else if !gpu.properties.iter().any(|(name, _)| name == key) {
                gpu.properties.push((key.to_owned(), value.to_owned()));
            }
        }
    }
    info
}

/// The instance layers `vulkaninfo`'s text output lists, by name, or `None` where it has no
/// list this reads: the section `Layers: count = <n>` of the full output or `Instance Layers:
/// count = <n>` of `--summary`, either with no count where it lists none, each layer an
/// unindented line that starts with its name (its extensions and devices indented below it),
/// and the section ended by the next unindented line that is no layer's and no rule.
fn instance_layers(text: &str) -> Option<Vec<String>> {
    let mut lines = text.lines().map(str::trim_end);
    let count = lines.find_map(|line| {
        let rest =
            line.strip_prefix("Layers:").or_else(|| line.strip_prefix("Instance Layers:"))?;
        match rest.trim().strip_prefix("count = ") {
            Some(count) => count.trim().parse::<usize>().ok().map(Some),
            None if rest.trim().is_empty() => Some(None),
            None => None,
        }
    })?;
    let rule = |line: &str| !line.is_empty() && line.chars().all(|c| c == '=' || c == '-');
    let mut layers = Vec::new();
    for line in lines {
        if line.is_empty() || line.starts_with(char::is_whitespace) || rule(line) {
            continue;
        }
        if !line.starts_with("VK_LAYER_") {
            break;
        }
        layers.push(line.split([' ', '(', ':']).next().unwrap_or(line).to_owned());
    }
    (layers.len() == count.unwrap_or(0)).then_some(layers)
}

/// `VkMemoryPropertyFlagBits` by bit, as the header names them.
const MEMORY_FLAGS: [(u32, &str); 9] = [
    (0x1, "DEVICE_LOCAL"),
    (0x2, "HOST_VISIBLE"),
    (0x4, "HOST_COHERENT"),
    (0x8, "HOST_CACHED"),
    (0x10, "LAZILY_ALLOCATED"),
    (0x20, "PROTECTED"),
    (0x40, "DEVICE_COHERENT_AMD"),
    (0x80, "DEVICE_UNCACHED_AMD"),
    (0x100, "RDMA_CAPABLE_NV"),
];

/// `flags` by name, then in hexadecimal.
fn memory_flags(flags: u32) -> String {
    let names: Vec<&str> =
        MEMORY_FLAGS.iter().filter(|(bit, _)| flags & bit != 0).map(|(_, name)| *name).collect();
    let names = if names.is_empty() { "none".to_owned() } else { names.join(" + ") };
    format!("{names} (0x{flags:04x})")
}

/// The memory type `lactose-rhi-vulkan` gives `MemoryClass::Upload` among `types`, by its
/// rule (`raw.rs`, `choose`): the first host-visible and coherent type, then the first
/// host-visible one, never a lazily allocated one. A buffer's own memory-type bits may rule
/// some out, which `vulkaninfo` does not show.
fn upload_type(types: &[u32]) -> Option<usize> {
    const VISIBLE: u32 = 0x2;
    const COHERENT: u32 = 0x4;
    const LAZY: u32 = 0x10;
    [VISIBLE | COHERENT, VISIBLE]
        .iter()
        .find_map(|&has| types.iter().position(|&t| t & has == has && t & LAZY == 0))
}

/// `value` with a path inside `sdk` written from `<sdk>`, and any other absolute path cut to
/// its file name, so that a result file names no directory of the machine.
fn redacted(value: &str, sdk: Option<&Path>) -> String {
    let path = Path::new(value);
    if let Some(inside) = sdk.and_then(|sdk| path.strip_prefix(sdk).ok()) {
        return format!("<sdk>/{}", inside.to_string_lossy().replace('\\', "/"));
    }
    match path.file_name() {
        Some(name) if path.is_absolute() => format!(".../{}", name.to_string_lossy()),
        _ => value.to_owned(),
    }
}

/// `value` as a result file writes it: a path inside `sdk` from `<sdk>`, one inside the
/// repository `root` relative to it, and any other absolute one cut to its file name
/// ([`redacted`]).
fn cut_path(value: &str, root: &Path, sdk: Option<&Path>) -> String {
    let path = Path::new(value);
    if !sdk.is_some_and(|sdk| path.starts_with(sdk)) && path.starts_with(root) {
        shown_path(root, path)
    } else {
        redacted(value, sdk)
    }
}

/// How the measurements on a device run, for their headers.
#[derive(Clone, Debug)]
struct DeviceSetting {
    /// `--driver`'s name.
    driver: &'static str,
    /// The pinned SDK's version where its loader is the one loaded, `None` for the system's.
    sdk_version: Option<String>,
    /// Every variable the run sets, paths redacted.
    environment: Vec<(String, String)>,
    /// What `vulkaninfo` reported under the same environment.
    info: VulkanInfo,
}

/// The header's rows for a test on a device that named its adapter `adapter`.
fn device_notes(setting: &DeviceSetting, adapter: Option<&str>) -> Vec<(String, String)> {
    let mut notes = Vec::new();
    let mut note = |name: &str, value: String| notes.push((name.to_owned(), value));
    let gpu = match adapter {
        None => Err("unreported: the test printed no `device.adapter`".to_owned()),
        Some(adapter) => {
            setting.info.gpus.iter().find(|gpu| gpu.get("deviceName") == Some(adapter)).ok_or_else(
                || format!("unreported: `vulkaninfo` lists no device named `{adapter}`"),
            )
        }
    };
    let field = |gpu: &Gpu, key: &str| gpu.get(key).unwrap_or("unreported").to_owned();
    let instance = setting.info.instance.as_deref();
    match &gpu {
        Ok(gpu) => {
            let (name, vendor, id) =
                (field(gpu, "deviceName"), field(gpu, "vendorID"), field(gpu, "deviceID"));
            note("Device", format!("{name}, vendor {vendor}, device {id}"));
            let (driver, info) = (field(gpu, "driverName"), field(gpu, "driverInfo"));
            let version = field(gpu, "driverVersion");
            let flag = setting.driver;
            note("Driver", format!("{driver} {info}, driver version {version}, `--driver {flag}`"));
            note(
                "Vulkan",
                format!(
                    "the device's API {}, the instance's {}",
                    field(gpu, "apiVersion"),
                    instance.unwrap_or("unreported")
                ),
            );
        }
        Err(why) => note("Device", format!("{why}; the test's `device.*` figures name it")),
    }
    // The system's loader is the instance `vulkaninfo` reports; the SDK's is the pin's.
    let loader = setting.sdk_version.as_ref().map_or_else(
        || format!("the system's, instance version {}", instance.unwrap_or("unreported")),
        |version| format!("the Vulkan SDK {version}'s"),
    );
    note("Loader", loader);
    // A run whose `vulkaninfo` does not run, or lists a layer, is refused (`on_device`).
    note(
        "Validation",
        "off: no layer loaded, as `vulkaninfo` under the same environment lists none; the \
         loader's implicit and explicit layer paths an empty directory \
         (`VK_IMPLICIT_LAYER_PATH`, `VK_LAYER_PATH`) and no loader settings file in reach; no \
         Metal API or shader validation"
            .to_owned(),
    );
    note(
        "Presentation",
        "none: the run makes no surface and presents nothing, so it has no present mode and \
         reads no display's refresh rate"
            .to_owned(),
    );
    if let Ok(gpu) = &gpu {
        let ring = upload_type(&gpu.memory_types).map_or_else(
            || "no host-visible type is listed".to_owned(),
            |at| {
                format!(
                    "type {at} of {}, {}: the first `lactose-rhi-vulkan` chooses for \
                     `MemoryClass::Upload`, the buffer's own memory-type bits unreported",
                    gpu.memory_types.len(),
                    memory_flags(gpu.memory_types[at])
                )
            },
        );
        note("Ring memory", ring);
    }
    let environment: Vec<String> =
        setting.environment.iter().map(|(name, value)| format!("`{name}={value}`")).collect();
    note("Environment", environment.join(", "));
    notes
}

/// What the machine was doing around a run.
#[derive(Clone, Debug, PartialEq)]
enum Load {
    /// The load averages before and after, as `uptime` prints them.
    Averages { before: String, after: String },
    /// The processor's mean idle share over the run, in percent, or why it has none.
    Idle(Result<f64, String>),
}

/// The header of a result file.
#[derive(Clone, Debug)]
struct Header {
    measurement: &'static Measurement,
    /// The part of the measurement its files are named for too, where it has several.
    part: Option<&'static str>,
    /// What the files of a measurement that writes several are named for beside it: the
    /// driver's flag of one run under each driver, or `metal`.
    variant: Option<&'static str>,
    /// What its first line says of the machine and of what the file is read against, where a
    /// criterion's figure needs it said there (decisions 5.3 and 5.4 of the milestone 3 plan).
    label: Option<String>,
    machine: String,
    date: String,
    short: bool,
    cpu: String,
    os: String,
    arch: &'static str,
    /// Performance and efficiency cores, as the executor detected them.
    topology: Option<(u64, u64)>,
    workers: String,
    commit: String,
    profile: &'static str,
    /// The command as given, and what it ran.
    command: String,
    ran: String,
    load: Load,
    /// Rows beside the standard ones.
    notes: Vec<(String, String)>,
    /// The machine's directories, cut from every line of the files.
    cut: Cut,
}

fn load_text(load: &Load) -> (&'static str, String) {
    match load {
        Load::Averages { before, after } => {
            ("Load average", format!("{before} before, {after} after"))
        }
        Load::Idle(Ok(share)) => ("Processor idle", format!("{share:.1}% over the run")),
        Load::Idle(Err(why)) => ("Processor idle", format!("unavailable: {why}")),
    }
}

/// The Markdown result file: the header, the figures and the measurement's own output.
#[must_use]
fn markdown(header: &Header, figures: &[(String, String)], output: &str) -> String {
    let m = header.measurement;
    let mut text = String::new();
    let short = if header.short { ", short run" } else { "" };
    let part = header.part.map_or_else(String::new, |part| format!(", {part}"));
    let under = header.variant.map_or_else(String::new, |variant| format!(" under {variant}"));
    let label = header.label.as_ref().map_or_else(String::new, |label| format!(" ({label})"));
    let (machine, date) = (&header.machine, &header.date);
    let _ = writeln!(text, "# {}{part}{under}, {machine}, {date}{short}{label}\n", m.name);
    let _ = writeln!(text, "{}. Threshold: {}.\n", m.what, m.threshold);
    if header.short {
        let _ = writeln!(
            text,
            "A short run (`--short`): its repetitions were cut so that the command is known to \
             finish; its numbers mean nothing.\n"
        );
    }
    let topology = header.topology.map_or_else(
        || "unknown".to_owned(),
        |(p, e)| format!("{p} performance + {e} efficiency cores"),
    );
    let (load_name, load) = load_text(&header.load);
    let _ = writeln!(text, "| | |\n|---|---|");
    let _ = writeln!(text, "| CPU | {} ({}, {}) |", header.cpu, header.os, header.arch);
    let _ = writeln!(text, "| Topology | {topology}, as the executor detected them |");
    let _ = writeln!(text, "| Workers | {} |", header.workers);
    let _ = writeln!(text, "| Commit | `{}` |", header.commit);
    let _ = writeln!(text, "| Profile | {} |", header.profile);
    let _ = writeln!(text, "| Command | `{}`, which ran `{}` |", header.command, header.ran);
    let _ = writeln!(text, "| {load_name} | {load} |");
    for (name, value) in &header.notes {
        let _ = writeln!(text, "| {name} | {value} |");
    }
    if !figures.is_empty() {
        let _ = writeln!(text, "\n## Figures\n\n| Figure | Value |\n|---|---|");
        for (name, value) in figures {
            let _ = writeln!(text, "| `{name}` | {value} |");
        }
    }
    if !output.trim().is_empty() {
        let _ = writeln!(text, "\n## Output\n\n```text\n{}\n```", output.trim_end());
    }
    text
}

/// The JSON result file: the header's fields and the figures.
#[must_use]
fn json(header: &Header, figures: &[(String, String)]) -> String {
    let mut load = serde_json::Map::new();
    match &header.load {
        Load::Averages { before, after } => {
            load.insert("load_average_before".into(), before.as_str().into());
            load.insert("load_average_after".into(), after.as_str().into());
        }
        Load::Idle(share) => {
            load.insert("processor_idle_percent".into(), share.as_ref().ok().copied().into());
        }
    }
    let figures: serde_json::Map<String, serde_json::Value> =
        figures.iter().map(|(name, value)| (name.clone(), json_value(value))).collect();
    let notes: serde_json::Map<String, serde_json::Value> =
        header.notes.iter().map(|(name, value)| (name.clone(), value.as_str().into())).collect();
    let mut value = serde_json::json!({
        "measurement": header.measurement.name,
        "machine": header.machine,
        "date": header.date,
        "short": header.short,
        "cpu": header.cpu,
        "os": header.os,
        "arch": header.arch,
        "topology": header.topology.map(|(p, e)| serde_json::json!({
            "performance": p,
            "efficiency": e,
        })),
        "workers": header.workers,
        "commit": header.commit,
        "profile": header.profile,
        "command": header.command,
        "ran": header.ran,
        "load": load,
        "notes": notes,
        "figures": figures,
    });
    if let Some(label) = &header.label {
        value["label"] = label.as_str().into();
    }
    let mut text = serde_json::to_string_pretty(&value).unwrap_or_default();
    text.push('\n');
    text
}

/// `program` and `args` as one shell line, each argument quoted where it needs it.
#[must_use]
fn shell_line(env: &[(&str, String)], program: &str, args: &[String]) -> String {
    let quote = |arg: &str| {
        let plain = arg.chars().all(|c| c.is_ascii_alphanumeric() || "-_=./:,".contains(c));
        if plain && !arg.is_empty() { arg.to_owned() } else { format!("'{arg}'") }
    };
    let mut words: Vec<String> =
        env.iter().map(|(name, value)| format!("{name}={value}")).collect();
    words.push(program.to_owned());
    words.extend(args.iter().map(|arg| quote(arg)));
    words.join(" ")
}

/// The report of one Vulkan step of the gate, `<driver>-vulkan[-gpu-assisted].txt` under the
/// target directory's `gpu`, as `cargo xtask gpu` writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct GateReport {
    /// Its `name: value` lines before the entries: `driver`, `shaders`, `layer`, `inherited
    /// and cleared`, `canaries` and `failed`.
    fields: Vec<(String, String)>,
    /// The variables the run set, in order.
    environment: Vec<(String, String)>,
    /// The `DeviceInfo` line, as the suite printed it.
    device: Option<String>,
    /// The `Capabilities` line, as the suite printed it.
    capabilities: Option<String>,
    entries: Vec<GateEntry>,
}

/// One entry of a [`GateReport`]: a test's verdict and what it heard.
#[derive(Clone, Debug, PartialEq, Eq)]
struct GateEntry {
    /// The package, where the entry names one: a listed canary no test binary holds has none.
    package: Option<String>,
    test: String,
    /// `passed`, `skipped, <why>` or `FAILED, <why>`.
    word: String,
    /// The messages and the lines of the driver's or Metal's log the entry records; not a
    /// retry's line, nor how a failed test ended and its output's tail.
    heard: Vec<String>,
    /// Each part of itself the case says it skipped, its `skipped in part, <what>` lines'
    /// `<what>`; none of them is a message.
    parts: Vec<String>,
    /// Each setting its process took beyond the run's, its `set for it alone, NAME=value`
    /// lines' `NAME=value`; none of them is a message.
    own: Vec<String>,
}

impl GateReport {
    fn field(&self, name: &str) -> Option<&str> {
        self.fields.iter().find(|(field, _)| field == name).map(|(_, value)| value.as_str())
    }
}

/// Reads the gate's report.
///
/// # Errors
/// On a report with no `driver`, `layer` or `failed` line, or with a line after them that is
/// no entry.
fn gate_report(text: &str) -> Result<GateReport, String> {
    let mut report = GateReport::default();
    let mut lines = text.lines();
    let mut in_environment = false;
    for line in lines.by_ref() {
        if in_environment && let Some(set) = line.strip_prefix("  ") {
            let (name, value) = set.split_once('=').unwrap_or((set, ""));
            report.environment.push((name.to_owned(), value.to_owned()));
            continue;
        }
        in_environment = line == "environment:";
        if in_environment {
            continue;
        }
        let Some((name, value)) = line.split_once(": ") else {
            return Err(format!("the gate's report has a line that is no field: `{line}`"));
        };
        report.fields.push((name.to_owned(), value.to_owned()));
        if name == "failed" {
            break;
        }
    }
    for needed in ["driver", "layer", "failed"] {
        if report.field(needed).is_none() {
            return Err(format!("the gate's report has no `{needed}` line"));
        }
    }
    // Past how a failed test ended, an entry's lines are its output's tail.
    let mut ended = false;
    for line in lines {
        if line.starts_with("DeviceInfo") {
            report.device = Some(line.to_owned());
        } else if line.starts_with("Capabilities") {
            report.capabilities = Some(line.to_owned());
        } else if let Some(heard) = line.strip_prefix("  ") {
            let Some(entry) = report.entries.last_mut() else {
                return Err(format!(
                    "the gate's report has a line before its first entry: `{line}`"
                ));
            };
            // Every line before it is one the verdict heard, a driver's that the driver
            // indented among them; the output's tail, indented further, comes after it.
            ended |= heard.starts_with("ended with ");
            if ended || vulkan::kept(heard) {
                continue;
            }
            if let Some(part) = heard.strip_prefix(vulkan::PART) {
                entry.parts.push(part.to_owned());
            } else if let Some(set) = heard.strip_prefix(vulkan::SET_ALONE) {
                entry.own.push(set.to_owned());
            } else {
                entry.heard.push(heard.to_owned());
            }
        } else if let Some((name, word)) = line.split_once(": ") {
            let (package, test) = match name.split_once(' ') {
                Some((package, test)) => (Some(package.to_owned()), test),
                None => (None, name),
            };
            report.entries.push(GateEntry {
                package,
                test: test.to_owned(),
                word: word.to_owned(),
                heard: Vec::new(),
                parts: Vec::new(),
                own: Vec::new(),
            });
            ended = false;
        } else if !line.is_empty() {
            return Err(format!("the gate's report has a line that is no entry: `{line}`"));
        }
    }
    Ok(report)
}

/// What a line an entry heard came from: the debug messenger's `MessageSource` in its
/// message, or the driver's or Metal's own log.
fn source_of(heard: &str) -> &'static str {
    match heard.strip_prefix("message: ") {
        Some(message) if message.contains("source: Driver") => "Driver",
        Some(_) => "Validation",
        None => "log",
    }
}

/// The top-level fields of a line the suite printed with `Debug`, `Name { a: 1, b: B { .. } }`,
/// each `(a, 1)`; `None` for a line not of that form.
fn debug_fields(line: &str) -> Option<Vec<(String, String)>> {
    let inner = line.split_once(" { ")?.1.strip_suffix(" }")?;
    let (mut fields, mut depth, mut start) = (Vec::new(), 0_i32, 0);
    let mut push = |part: &str| -> Option<()> {
        let (name, value) = part.trim().split_once(": ")?;
        fields.push((name.to_owned(), value.to_owned()));
        Some(())
    };
    for (at, character) in inner.char_indices() {
        match character {
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' => depth -= 1,
            ',' if depth == 0 => {
                push(&inner[start..at])?;
                start = at + 1;
            }
            _ => {}
        }
    }
    push(&inner[start..])?;
    Some(fields)
}

/// The directories of the machine a result file names by no path of the machine: the
/// repository's root, the SDK's, the home directory, and the two a run is given, its output's
/// and the build's.
#[derive(Clone, Debug, Default)]
struct Cut {
    root: PathBuf,
    sdk: Option<PathBuf>,
    home: Option<PathBuf>,
    /// The output directory and the target directory, absolute, each where it is not the one
    /// a checkout has. They may be anywhere, so neither is written relative to the repository,
    /// which would name what stands between.
    given: Vec<PathBuf>,
}

impl Cut {
    /// Of a run in `workspace` that writes its files into `out`, on a machine whose user's
    /// directory is `home`. No SDK: a measurement that finds one names it.
    fn new(workspace: &Workspace, out: &Path, home: Option<PathBuf>) -> Self {
        let root = workspace.root.clone();
        let usual = [root.join(RESULTS), root.join("target")];
        let given = [out, &workspace.target_dir].map(|dir| root.join(dir));
        let given = given.into_iter().filter(|dir| !usual.contains(dir)).collect();
        Self { root, sdk: None, home, given }
    }

    /// A value that may be a path, as [`cut_path`] writes it.
    fn value(&self, value: &str) -> String {
        cut_path(value, &self.root, self.sdk.as_deref())
    }

    /// `text` with each of the directories in it written as `<sdk>`, as `.../` and its own
    /// name for one a run was given, relative to the repository, or as `~`, in that order:
    /// the SDK may be inside any other, and a given one inside the repository or the home.
    fn text(&self, text: &str) -> String {
        let mut named: Vec<(String, String)> = Vec::new();
        let mut name = |dir: &Path, name: &str| {
            named.extend(spellings(dir).into_iter().map(|dir| (dir, name.to_owned())));
        };
        if let Some(sdk) = &self.sdk {
            name(sdk, "<sdk>");
        }
        // The inner of two first, where one holds the other.
        let mut given: Vec<&Path> = self.given.iter().map(|dir| &**dir).collect();
        given.sort_by_key(|dir| std::cmp::Reverse(dir.components().count()));
        for dir in given {
            let Some(own) = dir.file_name() else { continue };
            let own = format!(".../{}", own.to_string_lossy());
            name(dir, &own);
            // As the command names one inside the repository. A name alone says nothing of the
            // machine, and may be any word of the text.
            if let Ok(inside) = dir.strip_prefix(&self.root)
                && inside.components().count() > 1
            {
                name(inside, &own);
            }
        }
        name(&self.root, ".");
        if let Some(home) = &self.home {
            name(home, "~");
        }
        named.iter().fold(text.to_owned(), |text, (dir, name)| replace_dir(&text, dir, name))
    }
}

/// `dir` as a result file may hold it: as the machine writes it and, where that has a
/// backslash, with slashes and as a JSON string escapes it. macOS has `/tmp`, `/var` and
/// `/etc` as links into `/private`, so a directory in one of them has two names, of which a
/// program that resolves its path prints the longer.
fn spellings(dir: &Path) -> Vec<String> {
    let dir = dir.to_string_lossy().into_owned();
    if dir.contains('\\') {
        return vec![dir.replace('\\', "\\\\"), dir.replace('\\', "/"), dir];
    }
    // As text and not as a path, which a Windows host would join with a backslash.
    let linked = |path: &str| {
        ["/tmp", "/var", "/etc"].iter().any(|link| {
            path.strip_prefix(link).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    };
    let twin = match dir.strip_prefix("/private") {
        Some(rest) if linked(rest) => Some(rest.to_owned()),
        _ => linked(&dir).then(|| format!("/private{dir}")),
    };
    std::iter::once(dir).chain(twin).collect()
}

/// `text` with the directory `dir` written as `name` wherever it starts a path, that of a
/// `file://` address too: not where it is the end of another path or the start of a longer
/// name, which a full stop after it does not make it, and never for a directory of no
/// name, such as `/` or a drive's root, which would cut every path.
fn replace_dir(text: &str, dir: &str, name: &str) -> String {
    if Path::new(dir).file_name().is_none() {
        return text.to_owned();
    }
    let in_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.');
    let (mut cut, mut from) = (String::with_capacity(text.len()), 0);
    for (at, _) in text.match_indices(dir) {
        let (before, after) = (&text[..at], &text[at + dir.len()..]);
        let stops = after.strip_prefix('.').is_some_and(|rest| !rest.starts_with(in_name));
        if (before.ends_with(|c| in_name(c) || matches!(c, '/' | '\\'))
            && !before.ends_with("file://"))
            || (after.starts_with(in_name) && !stops)
        {
            continue;
        }
        cut.push_str(&text[from..at]);
        cut.push_str(name);
        from = at + dir.len();
    }
    cut.push_str(&text[from..]);
    cut
}

/// What a file of `rhi-conformance` says of its run, beside the gate's report.
#[derive(Clone)]
struct ConformanceHeader {
    /// The driver's flag, `-gpu-assisted` after it for that run.
    variant: String,
    machine: String,
    date: String,
    cpu: String,
    os: String,
    arch: &'static str,
    commit: String,
    command: String,
    ran: String,
    load: Load,
    /// The device `--adapter` chose, where one was given.
    adapter: Option<Chosen>,
    /// The rows of [`device_notes`] named in [`DEVICE_ROWS`], for the device the gate's
    /// report names.
    device: Vec<(String, String)>,
}

/// The rows of a device file's header an `rhi-conformance` file's takes: the device's identity,
/// its driver, the API versions and the loader. The rest are the measured environment's.
const DEVICE_ROWS: [&str; 4] = ["Device", "Driver", "Vulkan", "Loader"];

/// The adapter the gate's report names in its `DeviceInfo` line.
fn reported_adapter(report: &GateReport) -> Option<String> {
    let fields = report.device.as_deref().and_then(debug_fields)?;
    let (_, value) = fields.into_iter().find(|(name, _)| name == "adapter")?;
    Some(value.trim_matches('"').to_owned())
}

/// A cell of a Markdown table: no `|` in it ends the cell, and no line break the row.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

/// A code span of `text`, in which no backtick of its own ends the span.
fn code(text: &str) -> String {
    format!("`{}`", text.replace('`', "'"))
}

/// The file of one `rhi-conformance` run: a header of its own, for the gate is no timed
/// measurement and its run no device file's, then section 4's four contents, the cases run,
/// the capabilities reported, each canary's message and the count of other messages by
/// source. Every path in it is `cut`.
fn conformance_markdown(
    m: &Measurement,
    header: &ConformanceHeader,
    report: &GateReport,
    cut: &Cut,
) -> String {
    let field = |name: &str| report.field(name).unwrap_or("unreported");
    let mut text = String::new();
    let (variant, machine, date) = (&header.variant, &header.machine, &header.date);
    let _ = writeln!(text, "# {} under {variant}, {machine}, {date}\n", m.name);
    let _ = writeln!(text, "{}. Threshold: {}.\n", m.what, m.threshold);
    let (load_name, load) = load_text(&header.load);
    let device = report.device.as_deref();
    let adapter = match (reported_adapter(report), &header.adapter) {
        (Some(name), Some(chosen)) if chosen.is(&name) => {
            format!("{name}, chosen by `--adapter {}`", chosen.asked)
        }
        // The gate fails such a run; its file says so as well.
        (Some(name), Some(chosen)) => format!(
            "{name}, whose name {} `{}`: not the device `--adapter {}` chose",
            chosen.test(),
            chosen.asked,
            chosen.asked
        ),
        (Some(name), None) => format!("{name}, the loader's first device (no `--adapter`)"),
        (None, _) => "unreported: no case printed the device".to_owned(),
    };
    let (layer, library) = match field("layer").split_once(", library ") {
        Some((layer, library)) => (layer.to_owned(), format!(", library `{}`", cut.value(library))),
        None => (field("layer").to_owned(), String::new()),
    };
    let validating = |name: &str| {
        name.starts_with("VK_KHRONOS_VALIDATION_")
            || name.starts_with("MTL_")
            || name == vulkan::LAYER_TIMEOUT.0
    };
    let shown = |(name, value): &(String, String)| code(&format!("{name}={}", cut.value(value)));
    let settings: Vec<String> =
        report.environment.iter().filter(|(name, _)| validating(name)).map(shown).collect();
    let others: Vec<String> =
        report.environment.iter().filter(|(name, _)| !validating(name)).map(shown).collect();
    let mut rows = vec![
        ("CPU", format!("{} ({}, {})", header.cpu, header.os, header.arch)),
        ("Commit", format!("`{}`", header.commit)),
        ("Command", format!("`{}`, which ran `{}`", header.command, header.ran)),
        (load_name, load),
        ("Adapter", adapter),
    ];
    // `vulkaninfo`'s rows, or the gate's flag alone where there are none.
    rows.extend(header.device.iter().map(|(name, value)| (name.as_str(), value.clone())));
    if header.device.is_empty() {
        rows.push(("Driver", format!("`--driver {}`", field("driver"))));
    }
    rows.extend([
        ("Device info", device.map_or_else(|| "unreported".to_owned(), code)),
        ("Shaders", cut.text(field("shaders"))),
        (
            "Validation",
            format!(
                "{layer}{library}, loaded from the implicit layer path alone, no loader or \
                 layer settings file in reach: {}",
                settings.join(", ")
            ),
        ),
        ("Environment", others.join(", ")),
        ("Inherited and cleared", field("inherited and cleared").to_owned()),
    ]);
    let _ = writeln!(text, "| | |\n|---|---|");
    for (name, value) in rows {
        let _ = writeln!(text, "| {name} | {} |", cell(&value));
    }
    // The cases, counted by verdict, then each.
    let mut words: Vec<(&str, usize)> = Vec::new();
    for entry in &report.entries {
        let word = if entry.word.starts_with("FAILED") { "FAILED" } else { entry.word.as_str() };
        match words.iter_mut().find(|(seen, _)| *seen == word) {
            Some((_, count)) => *count += 1,
            None => words.push((word, 1)),
        }
    }
    let counted: Vec<String> =
        words.iter().map(|(word, count)| format!("{count} {word}")).collect();
    let _ = writeln!(text, "\n## Cases run\n");
    let _ = writeln!(
        text,
        "{} entries, the gate's `failed: {}`: {}.\n",
        report.entries.len(),
        field("failed"),
        counted.join("; ")
    );
    let _ = writeln!(text, "| Package | Case | Verdict |\n|---|---|---|");
    for entry in &report.entries {
        let package = entry.package.as_deref().map_or_else(|| "none".to_owned(), code);
        let mut verdict = entry.word.clone();
        for set in &entry.own {
            verdict.push_str(&format!("; {}{}", vulkan::SET_ALONE, code(set)));
        }
        for part in &entry.parts {
            verdict.push_str(&format!("; skipped in part, {part}"));
        }
        let _ =
            writeln!(text, "| {package} | {} | {} |", code(&entry.test), cell(&cut.text(&verdict)));
    }
    let _ = writeln!(text, "\n## Capabilities reported\n");
    match report.capabilities.as_deref() {
        Some(line) => match debug_fields(line) {
            Some(fields) => {
                let _ = writeln!(text, "| Capability | Value |\n|---|---|");
                for (name, value) in fields {
                    let _ = writeln!(text, "| `{name}` | {} |", cell(&code(&value)));
                }
            }
            None => {
                let _ = writeln!(text, "{}", code(line));
            }
        },
        None => {
            let _ = writeln!(text, "Unreported: no case printed the device's capabilities.");
        }
    }
    let _ = writeln!(text, "\n## Each canary's message\n");
    let _ = writeln!(text, "The gate's canaries: {}.\n", cut.text(field("canaries")));
    let canary = |entry: &&GateEntry| vulkan::is_canary(&entry.test);
    for entry in report.entries.iter().filter(canary) {
        let _ = writeln!(text, "- {}: {}", code(&entry.test), cut.text(&entry.word));
        for heard in &entry.heard {
            let _ = writeln!(text, "  - {}", code(&cut.text(heard)));
        }
    }
    let _ = writeln!(text, "\n## Other messages by source\n");
    let mut sources = [("Validation", 0_usize), ("Driver", 0), ("log", 0)];
    for entry in report.entries.iter().filter(|entry| !canary(entry)) {
        for heard in &entry.heard {
            if let Some((_, count)) =
                sources.iter_mut().find(|(source, _)| *source == source_of(heard))
            {
                *count += 1;
            }
        }
    }
    let _ = writeln!(text, "| Source | Messages |\n|---|---|");
    let [validation, driver, log] = sources.map(|(_, count)| count);
    let _ =
        writeln!(text, "| `Validation`: the layer's, through the debug messenger | {validation} |");
    let _ = writeln!(text, "| `Driver`: the driver's, through the debug messenger | {driver} |");
    let _ = writeln!(text, "| The driver's or Metal's own log, on standard error | {log} |");
    text
}

// ---- Running ----

/// What `cargo xtask measure` was asked to do.
#[derive(Clone, Debug)]
pub struct Options {
    selected: Vec<&'static Measurement>,
    short: bool,
    /// `--backend metal`: the measurements on native Metal alone.
    metal: bool,
    /// `--driver`: the driver of the measurements on a device, or the host's default.
    driver: Option<vulkan::Driver>,
    /// `--adapter`: the device's name, or the loader's first.
    adapter: Option<String>,
    /// `--part`: the one part to run of the measurement that has parts, or all of them.
    part: Option<dispatch::Part>,
    /// The directory the result files are written to, relative to the repository root once
    /// [`resolved`](Self::resolved).
    out: PathBuf,
    /// The arguments as given, for the header's command.
    args: Vec<String>,
}

impl Options {
    /// These options with `--out` relative to `root`: an absolute directory inside the
    /// repository is rewritten relative to it, in the command too, so that no result file
    /// names a path of this machine; one outside it, or a relative one that climbs out of it,
    /// is refused.
    fn resolved(&self, root: &Path) -> Result<Self, String> {
        let outside = || {
            format!(
                "`--out {}` is outside the repository; give a directory inside it",
                self.out.display()
            )
        };
        let out = if self.out.is_absolute() {
            self.out.strip_prefix(root).map_err(|_| outside())?.to_owned()
        } else {
            self.out.clone()
        };
        if out.components().any(|part| !matches!(part, Component::Normal(_) | Component::CurDir)) {
            return Err(outside());
        }
        let out = if out.as_os_str().is_empty() { PathBuf::from(".") } else { out };
        let mut args = self.args.clone();
        if let Some(at) = args.iter().position(|arg| arg == "--out")
            && let Some(value) = args.get_mut(at + 1)
        {
            *value = out.to_string_lossy().replace('\\', "/");
        }
        Ok(Self { out, args, ..self.clone() })
    }

    /// The driver of the measurements on a device: `--driver`'s, or MoltenVK on macOS and the
    /// system's elsewhere.
    fn driver(&self) -> vulkan::Driver {
        self.driver.unwrap_or(if cfg!(target_os = "macos") {
            vulkan::Driver::MoltenVk
        } else {
            vulkan::Driver::System
        })
    }

    /// The drivers of a measurement on a device that runs under each of the host's:
    /// `--driver`'s alone, or MoltenVK and KosmicKrisp on macOS and the system's elsewhere.
    fn drivers(&self) -> Vec<vulkan::Driver> {
        match self.driver {
            Some(driver) => vec![driver],
            None if cfg!(target_os = "macos") => MACOS_DRIVERS.to_vec(),
            None => vec![vulkan::Driver::System],
        }
    }

    /// The backends of a measurement that runs on native Metal too, in order: Metal alone for
    /// `--backend metal`; `--driver`'s alone; with neither, on `mac` Metal first, then
    /// [`drivers`](Self::drivers)', which `--adapter` alone names a device of, so that Metal is
    /// left out with it; elsewhere the system's.
    fn backends(&self, mac: bool) -> Vec<Backend> {
        if self.metal {
            return vec![Backend::Metal];
        }
        let drivers = match self.driver {
            Some(driver) => vec![driver],
            None if mac => MACOS_DRIVERS.to_vec(),
            None => vec![vulkan::Driver::System],
        };
        let metal = mac && self.driver.is_none() && self.adapter.is_none();
        let metal = metal.then_some(Backend::Metal);
        metal.into_iter().chain(drivers.into_iter().map(Backend::Vulkan)).collect()
    }

    /// The command as given, `--out` as resolved.
    fn command(&self) -> String {
        let mut command = String::from("cargo xtask measure");
        for arg in &self.args {
            command.push(' ');
            command.push_str(arg);
        }
        command
    }
}

/// The Vulkan drivers a measurement on a device runs under on macOS with no `--driver`, one
/// after the other, each with files named for it. Not the gate's list, `vulkan::MACOS_GATE`:
/// MoltenVK left the gate and stays measured (D154, 24 December 2026).
const MACOS_DRIVERS: [vulkan::Driver; 2] = [vulkan::Driver::MoltenVk, vulkan::Driver::KosmicKrisp];

/// What a measurement on a device runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    /// `lactose-rhi-metal`, on the system's default Metal device.
    Metal,
    /// `lactose-rhi-vulkan`, under a driver.
    Vulkan(vulkan::Driver),
}

impl Backend {
    /// The variant its files are named for: `metal`, or the driver's flag.
    fn name(self) -> &'static str {
        match self {
            Self::Metal => "metal",
            Self::Vulkan(driver) => driver.name(),
        }
    }
}

/// Parses the arguments after `measure`: `--all` or names, `--short`, `--no-device` (which
/// leaves out of `--all` the measurements on a device, and refuses one named), `--backend
/// metal` (which refuses a measurement with no run there, and any machine but a Mac), `--driver
/// <name>`, `--adapter <name>`, `--part <name>`, which `surface-dispatch` alone has, and `--out
/// <dir>`.
pub fn parse(args: &[&str]) -> Result<Options, String> {
    parse_on(args, cfg!(target_os = "macos"))
}

/// [`parse`] on a machine that is a Mac where `mac` says so.
fn parse_on(args: &[&str], mac: bool) -> Result<Options, String> {
    let names = || MEASUREMENTS.iter().map(|m| m.name).collect::<Vec<_>>().join(", ");
    let (mut selected, mut all, mut short, mut out) = (Vec::new(), false, false, None);
    let (mut no_device, mut metal, mut driver, mut adapter) = (false, false, None, None);
    let mut part = None;
    let mut rest = args;
    while let [first, tail @ ..] = rest {
        rest = tail;
        match *first {
            "--all" => all = true,
            "--short" => short = true,
            "--no-device" => no_device = true,
            "--out" => {
                let [dir, tail @ ..] = rest else { return Err("`--out` takes a directory".into()) };
                if out.replace(PathBuf::from(dir)).is_some() {
                    return Err("`--out` is given once".into());
                }
                rest = tail;
            }
            "--backend" => {
                let [name, tail @ ..] = rest else {
                    return Err("`--backend` takes a name, `metal`".into());
                };
                if *name != "metal" {
                    return Err(format!(
                        "`--backend` takes `metal` alone, not `{name}`; `--driver` names a Vulkan \
                         driver"
                    ));
                }
                if std::mem::replace(&mut metal, true) {
                    return Err("`--backend` is given once".into());
                }
                rest = tail;
            }
            "--driver" => {
                let [name, tail @ ..] = rest else { return Err("`--driver` takes a name".into()) };
                let given = vulkan::Driver::of(name).ok_or_else(|| {
                    format!("no driver is named `{name}`: lavapipe, moltenvk, kosmickrisp, system")
                })?;
                if driver.replace(given).is_some() {
                    return Err("`--driver` is given once".into());
                }
                rest = tail;
            }
            "--part" => {
                let [name, tail @ ..] = rest else { return Err("`--part` takes a name".into()) };
                let parts = dispatch::Part::ALL;
                let given =
                    parts.into_iter().find(|part| part.name() == *name).ok_or_else(|| {
                        format!("no part is named `{name}`: {}", parts.map(|p| p.name()).join(", "))
                    })?;
                if part.replace(given).is_some() {
                    return Err("`--part` is given once".into());
                }
                rest = tail;
            }
            "--adapter" => {
                let [name, tail @ ..] = rest else { return Err("`--adapter` takes a name".into()) };
                // An empty name is a part of every adapter's, so it would choose none.
                if name.is_empty() {
                    return Err("`--adapter` takes a name, not an empty one".into());
                }
                if adapter.replace((*name).to_owned()).is_some() {
                    return Err("`--adapter` is given once".into());
                }
                rest = tail;
            }
            name => {
                let m = find(name).ok_or_else(|| {
                    format!("no measurement is named `{name}`; the names are {}", names())
                })?;
                if !selected.iter().any(|s: &&Measurement| s.name == m.name) {
                    selected.push(m);
                }
            }
        }
    }
    if all == !selected.is_empty() {
        return Err(format!("give `--all` or one or more of {}", names()));
    }
    if all {
        selected = MEASUREMENTS.iter().filter(|m| !(no_device && m.run.on_device())).collect();
    } else if let Some(m) = selected.iter().find(|m| no_device && m.run.on_device()) {
        return Err(format!("`--no-device` leaves out `{}`, which runs on a device", m.name));
    }
    if metal {
        if driver.is_some() || adapter.is_some() {
            return Err("`--backend metal` takes the system's default Metal device, and \
                        `--driver` and `--adapter` name a Vulkan one: give one or the other"
                .into());
        }
        if !mac {
            return Err("`--backend metal` runs on macOS alone".into());
        }
        let without: Vec<String> = selected
            .iter()
            .filter(|m| !m.run.on_metal())
            .map(|m| format!("`{}`", m.name))
            .collect();
        if !without.is_empty() {
            return Err(format!("`--backend metal`: no Metal run has {}", without.join(", ")));
        }
    }
    if (driver.is_some() || adapter.is_some()) && !selected.iter().any(|m| m.run.on_device()) {
        return Err("`--driver` and `--adapter` name the device, and no measurement on one \
                    is selected"
            .into());
    }
    let has_parts = |m: &Measurement| matches!(m.run, Run::SurfaceDispatch { .. });
    if part.is_some() && !matches!(selected[..], [m] if has_parts(m)) {
        return Err("`--part` names a part of `surface-dispatch`, given alone".into());
    }
    Ok(Options {
        selected,
        short,
        metal,
        driver,
        adapter,
        part,
        out: out.unwrap_or_else(|| PathBuf::from(RESULTS)),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
    })
}

/// The workspace the measurements run in.
#[derive(Clone, Debug)]
pub struct Workspace {
    /// The cargo binary.
    pub cargo: String,
    /// The repository root.
    pub root: PathBuf,
    /// The workspace's target directory.
    pub target_dir: PathBuf,
}

/// What every file of one run shares.
struct Machine {
    name: String,
    cpu: String,
    os: String,
    date: String,
    /// `HEAD`, abbreviated.
    head: String,
    /// `head`, with `-dirty` when a tracked file has changes.
    commit: String,
    topology: Option<(u64, u64)>,
    default_workers: Option<String>,
    /// [`WORKERS_VAR`], where it is set and not empty.
    workers_override: Option<u32>,
    /// What every file of the run is cut by.
    cut: Cut,
}

/// Runs the selected measurements, each writing its files; one that fails is reported and
/// the rest still run. Returns the files written, or what failed.
pub fn run(workspace: &Workspace, options: &Options) -> Result<Vec<PathBuf>, String> {
    let options = &options.resolved(&workspace.root)?;
    let workers_override = workers_override(std::env::var_os(WORKERS_VAR).as_deref())?;
    let out = workspace.root.join(&options.out);
    fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let cpu = cpu_name();
    let (head, dirty) = commit(&workspace.root);
    let mut machine = Machine {
        name: std::env::var(MACHINE_VAR)
            .ok()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| slug(&machine_source(&cpu))),
        os: os_name(),
        cpu,
        date: date(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())),
        commit: if dirty { format!("{head}-dirty") } else { head.clone() },
        head,
        topology: None,
        default_workers: None,
        workers_override,
        cut: Cut::new(workspace, &out, home()),
    };
    eprintln!(
        "measure: {} ({}), machine `{}`, commit {}, {}",
        machine.cpu,
        machine.os,
        machine.name,
        machine.commit,
        if options.short { "short run" } else { "full run" }
    );
    match probe(workspace, &machine) {
        Ok(found) => {
            let get = |name: &str| found.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
            let core = |name: &str| get(name).and_then(|v| v.parse::<u64>().ok());
            machine.topology = core("topology.performance").zip(core("topology.efficiency"));
            machine.default_workers = get("frame_workers");
        }
        Err(error) => eprintln!("measure: the topology probe failed, so it is unknown: {error}"),
    }
    let (mut written, mut failed) = (Vec::new(), Vec::new());
    // Each driver's, made before the first measurement under it; its failure fails each of
    // them.
    let mut devices = Devices::default();
    for m in &options.selected {
        eprintln!("measure: {} ...", m.name);
        let result = match m.run {
            Run::Test { .. } => run_test(workspace, options, &machine, m, &out, None),
            Run::Device { .. } => match devices.get(workspace, options, options.driver()) {
                Ok(device) => run_test(workspace, options, &machine, m, &out, Some(device)),
                Err(error) => Err(error),
            },
            Run::GpuCost { .. } => {
                run_gpu_cost(workspace, options, &machine, m, &out, &mut devices)
            }
            Run::Triangle => run_triangle(workspace, options, &machine, m, &out, &mut devices),
            Run::SceneField { .. } => {
                frame::run_scene_field(workspace, options, &machine, m, &out, &mut devices)
            }
            Run::SurfaceDispatch { .. } => {
                dispatch::run_surface_dispatch(workspace, options, &machine, m, &out, &mut devices)
            }
            Run::SceneFrame => {
                frame::run_scene_frame(workspace, options, &machine, m, &out, &mut devices)
            }
            Run::Memory => memory::run_memory(workspace, options, &machine, m, &out, &mut devices),
            Run::FramePace => run_frame_pace(workspace, options, &machine, m, &out, &mut devices),
            Run::SpikeReplays => run_spike_replays(workspace, options, &machine, m, &out),
            Run::TaskBench => run_task_bench(workspace, options, &machine, &out),
            Run::Headless => run_headless(workspace, options, &machine, m, &out),
            Run::EditToPlaying => run_edit_to_playing(workspace, options, &machine, m, &out),
            Run::Conformance => {
                run_conformance(workspace, options, &machine, m, &out, &mut devices)
            }
        };
        match result {
            Ok(files) => {
                for file in &files {
                    eprintln!("measure: wrote {}", file.display());
                }
                written.extend(files);
            }
            Err(error) => {
                eprintln!("measure: {} failed: {error}", m.name);
                failed.push(m.name);
            }
        }
    }
    if failed.is_empty() {
        Ok(written)
    } else {
        Err(format!("{} failed: {}", failed.len(), failed.join(", ")))
    }
}

/// The home directory of whoever runs it, where the environment names one.
fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// The standard output of `program` given `args`, trimmed, where it ran and succeeded.
pub(crate) fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).stderr(Stdio::null()).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The CPU's model name: as the WHISK benchmark reads it on macOS and Linux, and on Windows
/// the registry's `ProcessorNameString`, `PROCESSOR_IDENTIFIER` where that cannot be read.
fn cpu_name() -> String {
    let name = if cfg!(target_os = "macos") {
        command_output("sysctl", &["-n", "machdep.cpu.brand_string"])
    } else if cfg!(target_os = "linux") {
        fs::read_to_string("/proc/cpuinfo").ok().and_then(|info| {
            let line = info.lines().find(|line| line.starts_with("model name"))?;
            Some(line.split_once(':')?.1.trim().to_owned())
        })
    } else if cfg!(windows) {
        let key = r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0";
        command_output("reg", &["query", key, "/v", "ProcessorNameString"])
            .and_then(|output| registry_value(&output, "ProcessorNameString"))
            .or_else(|| std::env::var("PROCESSOR_IDENTIFIER").ok())
    } else {
        std::env::var("PROCESSOR_IDENTIFIER").ok()
    };
    name.filter(|name| !name.is_empty()).unwrap_or_else(|| "unknown CPU".to_owned())
}

/// What the machine's slug is derived from, by the WHISK benchmark's rule, so that its files
/// and these share the name: the CPU's model name, but `PROCESSOR_IDENTIFIER` on Windows.
fn machine_source(cpu: &str) -> String {
    if cfg!(windows) {
        std::env::var("PROCESSOR_IDENTIFIER")
            .ok()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "unknown CPU".to_owned())
    } else {
        cpu.to_owned()
    }
}

/// The operating system and its version, where it says.
fn os_name() -> String {
    let os = std::env::consts::OS;
    let version = if cfg!(target_os = "macos") {
        command_output("sw_vers", &["-productVersion"])
    } else if cfg!(target_os = "linux") {
        fs::read_to_string("/etc/os-release").ok().and_then(|release| {
            let line = release.lines().find(|line| line.starts_with("PRETTY_NAME="))?;
            Some(line.trim_start_matches("PRETTY_NAME=").trim_matches('"').to_owned())
        })
    } else if cfg!(windows) {
        command_output("cmd", &["/C", "ver"])
    } else {
        None
    };
    match version.filter(|v| !v.is_empty()) {
        Some(version) => format!("{os} {version}"),
        None => os.to_owned(),
    }
}

/// `HEAD`, abbreviated, and whether a tracked file has changes.
fn commit(root: &Path) -> (String, bool) {
    let root = root.to_string_lossy();
    let hash = command_output("git", &["-C", &root, "rev-parse", "--short=12", "HEAD"]);
    let dirty =
        command_output("git", &["-C", &root, "status", "--porcelain", "--untracked-files=no"])
            .is_some_and(|status| !status.is_empty());
    (hash.unwrap_or_else(|| "unknown".to_owned()), dirty)
}

/// The Windows sampler, run by the Windows PowerShell the platform ships: the processor's
/// idle share every second, one number per line, from WMI's formatted performance class,
/// whose names are not localized as `typeperf`'s counter paths are. No double quote, so
/// that the argument needs no escaping on the command line.
const IDLE_SAMPLER: &str = "while ($true) { \
    $total = Get-CimInstance -ClassName Win32_PerfFormattedData_PerfOS_Processor \
    -Filter 'Name=''_Total'''; \
    [Console]::Out.WriteLine($total.PercentIdleTime); [Console]::Out.Flush(); \
    Start-Sleep -Seconds 1 }";

/// What the machine is doing, sampled across one run. A sampler dropped unstopped, on an
/// early return, stops its process all the same.
enum Sampler {
    Uptime(String),
    /// [`IDLE_SAMPLER`], the thread reading it, and when it was started, until stopped.
    Wmi(Option<(Child, thread::JoinHandle<String>, Instant)>),
    /// Why the sampler could not be started.
    Unavailable(&'static str),
}

impl Sampler {
    fn start() -> Self {
        if cfg!(windows) {
            let spawned = Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", IDLE_SAMPLER])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            match spawned {
                Ok(mut child) => match child.stdout.take() {
                    Some(mut stdout) => {
                        let reader = thread::spawn(move || {
                            let mut text = String::new();
                            let _ = stdout.read_to_string(&mut text);
                            text
                        });
                        Self::Wmi(Some((child, reader, Instant::now())))
                    }
                    None => Self::Unavailable("the sampler's output could not be read"),
                },
                Err(_) => Self::Unavailable("Windows PowerShell could not be started"),
            }
        } else {
            Self::Uptime(uptime())
        }
    }

    fn stop(mut self) -> Load {
        match &mut self {
            Self::Uptime(before) => {
                Load::Averages { before: std::mem::take(before), after: uptime() }
            }
            Self::Wmi(running) => Load::Idle(match running.take() {
                Some((mut child, reader, started)) => {
                    let seconds = started.elapsed().as_secs_f64();
                    let _ = child.kill();
                    let _ = child.wait();
                    match reader.join() {
                        Ok(samples) => idle_share(&samples, seconds),
                        Err(_) => Err("the sampler's output could not be read".to_owned()),
                    }
                }
                None => Err("the sampler was stopped twice".to_owned()),
            }),
            Self::Unavailable(why) => Load::Idle(Err((*why).to_owned())),
        }
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        if let Self::Wmi(running) = self
            && let Some((mut child, _, _)) = running.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn uptime() -> String {
    command_output("uptime", &[])
        .as_deref()
        .and_then(load_average)
        .unwrap_or_else(|| "unknown".to_owned())
}

/// Runs `command` with its standard output read line by line, each line echoed to standard
/// error as it comes and handed to `line` with the time since the start. Returns the output,
/// or why the command failed.
fn capture(command: &mut Command, mut line: impl FnMut(&str, Duration)) -> Result<String, String> {
    let start = Instant::now();
    let mut child = command
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run `{}`: {e}", command.get_program().to_string_lossy()))?;
    let stdout = child.stdout.take().ok_or("no standard output")?;
    let mut output = String::new();
    for read in BufReader::new(stdout).lines() {
        let text = read.map_err(|e| format!("reading the output: {e}"))?;
        line(&text, start.elapsed());
        eprintln!("{text}");
        output.push_str(&text);
        output.push('\n');
    }
    let status = child.wait().map_err(|e| format!("waiting for the command: {e}"))?;
    if status.success() { Ok(output) } else { Err(format!("the command ended with {status}")) }
}

/// The arguments of `cargo nextest run` for one ignored test in release, of the package's
/// test target `target`: [`TARGET`], or one `[test_targets]` keeps separate.
fn nextest_args(run: Run, target: &str) -> Vec<String> {
    let Some((package, file, test)) = run.ignored_test() else { return Vec::new() };
    // The module's path is the file's under the package's `tests`; the target's root has none.
    let module = file.split_once("/tests/").map_or(file, |(_, module)| module);
    let module = module.strip_suffix(".rs").unwrap_or(module);
    let path = if module == target {
        test.to_owned()
    } else {
        format!("{}::{test}", module.replace('/', "::"))
    };
    [
        "nextest",
        "run",
        "--locked",
        "--cargo-profile",
        "release",
        "--package",
        package,
        "--test",
        target,
        "--run-ignored",
        "only",
        // A retried test's output holds every attempt, and its time the failed ones'.
        "--retries",
        "0",
        "--no-capture",
        "--no-tests=fail",
        "-E",
        &format!("test(={path})"),
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect()
}

fn probe(workspace: &Workspace, machine: &Machine) -> Result<Vec<(String, String)>, String> {
    let mut command = Command::new(&workspace.cargo);
    command.args(nextest_args(PROBE, TARGET)).current_dir(&workspace.root);
    pass_workers(&mut command, machine);
    figures(&capture(&mut command, |_, _| {})?)
}

/// Gives a test the workers' override as read here, and no empty one.
fn pass_workers(command: &mut Command, machine: &Machine) {
    command.env_remove(WORKERS_VAR);
    if let Some(n) = machine.workers_override {
        command.env(WORKERS_VAR, n.to_string());
    }
}

/// The header's common fields for `m`.
fn header(
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    profile: &'static str,
    workers: String,
    ran: String,
    load: Load,
) -> Header {
    Header {
        measurement: m,
        part: None,
        variant: None,
        label: None,
        machine: machine.name.clone(),
        date: machine.date.clone(),
        short: options.short && m.run.cut_by_short(),
        cpu: machine.cpu.clone(),
        os: machine.os.clone(),
        arch: std::env::consts::ARCH,
        topology: machine.topology,
        workers,
        commit: machine.commit.clone(),
        profile,
        command: options.command(),
        ran,
        load,
        notes: Vec::new(),
        cut: machine.cut.clone(),
    }
}

/// The default executor's frame workers, as the probe found them.
fn default_workers(machine: &Machine) -> String {
    machine.default_workers.as_ref().map_or_else(
        || "the default executor's".to_owned(),
        |n| format!("{n} frame workers, the default executor's"),
    )
}

/// The stem of `header`'s files: [`file_stem`]'s, the measurement's name followed by its part
/// and its variant where it has them.
fn header_stem(header: &Header) -> String {
    let names = [Some(header.measurement.name), header.part, header.variant];
    let name = names.into_iter().flatten().collect::<Vec<_>>().join("-");
    file_stem(&name, &header.machine, &header.date, header.short)
}

fn write(
    out: &Path,
    header: &Header,
    figures: &[(String, String)],
    output: &str,
) -> Result<Vec<PathBuf>, String> {
    let stem = header_stem(header);
    let md = out.join(format!("{stem}.md"));
    let json_file = out.join(format!("{stem}.json"));
    fs::write(&md, header.cut.text(&markdown(header, figures, output)))
        .map_err(|e| format!("{}: {e}", md.display()))?;
    if figures.is_empty() {
        return Ok(vec![md]);
    }
    fs::write(&json_file, header.cut.text(&json(header, figures)))
        .map_err(|e| format!("{}: {e}", json_file.display()))?;
    Ok(vec![md, json_file])
}

/// Runs the cargo command `args` to build what a measured command then runs, before its
/// sampler starts, so that the sampled window holds the run alone on a cold tree too. The
/// variables a measured command sets are read when it runs, not when it builds. A failed
/// build fails the measurement.
fn build(workspace: &Workspace, args: &[String]) -> Result<(), String> {
    let status = Command::new(&workspace.cargo)
        .args(args)
        .current_dir(&workspace.root)
        // Standard output stays the measurement's; cargo's own is on standard error.
        .stdout(std::io::stderr())
        .status()
        .map_err(|e| format!("cannot run `{}`: {e}", workspace.cargo))?;
    if status.success() { Ok(()) } else { Err(format!("the build ended with {status}")) }
}

/// `args`, a `cargo nextest run` or `cargo bench` command, building only.
fn no_run(args: &[String]) -> Vec<String> {
    args.iter().cloned().chain(["--no-run".to_owned()]).collect()
}

fn short_env(options: &Options) -> Vec<(&'static str, String)> {
    if options.short { vec![(SHORT_VAR, "1".to_owned())] } else { Vec::new() }
}

/// The environment of the measurements on a device and what their headers say of it.
struct OnDevice {
    run: vulkan::Run,
    setting: DeviceSetting,
    /// The device `--adapter` chose, where it names one.
    chosen: Option<Chosen>,
}

/// How long `vulkaninfo` may run.
const VULKANINFO_DEADLINE: Duration = Duration::from_secs(60);

/// What the runs on a device share, each made once a run: each driver's [`OnDevice`], and the
/// engine's shaders cooked with the pinned Slang.
#[derive(Default)]
struct Devices {
    made: Vec<(vulkan::Driver, Result<OnDevice, String>)>,
    shaders: Option<Result<PathBuf, String>>,
}

impl Devices {
    fn get(
        &mut self,
        workspace: &Workspace,
        options: &Options,
        driver: vulkan::Driver,
    ) -> Result<&OnDevice, String> {
        let at = match self.made.iter().position(|(made, _)| *made == driver) {
            Some(at) => at,
            None => {
                self.made.push((driver, on_device(workspace, options, driver)));
                self.made.len() - 1
            }
        };
        self.made[at].1.as_ref().map_err(Clone::clone)
    }

    /// The directory of the engine's whole cooked shaders, as `cargo xtask gpu` gives its
    /// tests: `shaders` under `target/measure/shaders`.
    fn shaders(&mut self, workspace: &Workspace) -> Result<PathBuf, String> {
        self.shaders.get_or_insert_with(|| cook_engine_shaders(workspace)).clone()
    }
}

/// The environment of `driver`, the pinned SDK's loader where the driver is the SDK's or the
/// host has no loader of its own (macOS), and `vulkaninfo`'s report under it: the SDK's copy
/// on the Mac, elsewhere the one on the path. It refuses a run that [`vulkan::Run::refuse_overrides`]
/// refuses, and one whose `vulkaninfo` or `--adapter` [`on_listed`] refuses, before anything
/// runs on the driver.
fn on_device(
    workspace: &Workspace,
    options: &Options,
    driver: vulkan::Driver,
) -> Result<OnDevice, String> {
    let sdk = if driver == vulkan::Driver::System && !cfg!(target_os = "macos") {
        None
    } else {
        let file = workspace.root.join(vulkan::PIN_FILE);
        let pin = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let pin = vulkan::Pin::parse(&pin)?;
        let sdk = vulkan::sdk(&pin, &workspace.target_dir)?;
        Some((pin.version, sdk))
    };
    let no_layers = vulkan::no_layer_dir(&workspace.target_dir.join("measure"))?;
    let measured = |adapter: Option<&str>| {
        let run =
            vulkan::Run::measured(driver, sdk.as_ref().map(|(_, sdk)| sdk), &no_layers, adapter)?;
        run.refuse_overrides(&workspace.root)?;
        Ok::<_, String>(run)
    };
    let root = sdk.as_ref().map(|(_, sdk)| sdk.root.as_path());
    let listing = run_vulkaninfo(&measured(None)?, root);
    on_listed(listing, options.adapter.as_deref(), |info, chosen| {
        let run = measured(chosen)?;
        let environment = run
            .set
            .iter()
            .map(|(name, value)| (name.clone(), cut_path(value, &workspace.root, root)))
            .collect();
        let sdk_version = sdk.as_ref().map(|(version, _)| version.clone());
        Ok((run, DeviceSetting { driver: driver.name(), sdk_version, environment, info }))
    })
}

/// The device of the measurements under a driver whose `vulkaninfo` `ended`, where
/// [`listed_info`] takes it: the device of those it lists that `asked`, `--adapter`'s name,
/// chooses ([`adapter_choice`]), where one is asked, and the environment and header `made`
/// of what it listed and the name of the choice alone, so that a run is given the adapter it
/// is held to.
fn on_listed(
    ended: std::io::Result<vulkan::Ended>,
    asked: Option<&str>,
    made: impl FnOnce(VulkanInfo, Option<&str>) -> Result<(vulkan::Run, DeviceSetting), String>,
) -> Result<OnDevice, String> {
    let info = listed_info(ended)?;
    let chosen = asked.map(|asked| adapter_choice(&info, asked)).transpose()?;
    let (run, setting) = made(info, chosen.as_ref().map(|chosen| chosen.asked.as_str()))?;
    Ok(OnDevice { run, setting, chosen })
}

/// Runs `vulkaninfo` under `run`: the copy in the SDK at `sdk_root` on the Mac, elsewhere the
/// one on the path, as the tool unpacks none from the Linux archive and the system's loads
/// the SDK's loader by the run's library path.
fn run_vulkaninfo(run: &vulkan::Run, sdk_root: Option<&Path>) -> std::io::Result<vulkan::Ended> {
    let program = match sdk_root {
        Some(root) if cfg!(target_os = "macos") => root.join("bin/vulkaninfo"),
        _ => PathBuf::from("vulkaninfo"),
    };
    let mut command = Command::new(&program);
    run.apply(&mut command).stdin(Stdio::null());
    vulkan::run_bounded(&mut command, VULKANINFO_DEADLINE)
}

/// `vulkaninfo`'s listing under `driver`'s environment with no layer at all, the loader
/// `sdk`'s and empty layer paths at `no_layers` ([`vulkan::Run::measured`]), from which
/// `cargo xtask gpu` chooses the device `--adapter` names ([`listed_choice`]) before anything
/// runs.
///
/// # Errors
///
/// The environment cannot be made, or `vulkaninfo` does not run.
pub fn listing(
    driver: vulkan::Driver,
    sdk: &vulkan::Sdk,
    no_layers: &Path,
) -> Result<vulkan::Ended, String> {
    let run = vulkan::Run::measured(driver, Some(sdk), no_layers, None)?;
    run_vulkaninfo(&run, Some(&sdk.root)).map_err(|e| format!("`vulkaninfo` did not run: {e}"))
}

/// The device `--adapter <asked>` chooses of those `listing`, `vulkaninfo`'s, lists, held to
/// [`adapter_choice`] as a measurement's is.
///
/// # Errors
///
/// `vulkaninfo` ended with a failure, or the name chooses no device.
pub fn listed_choice(listing: &vulkan::Ended, asked: &str) -> Result<Chosen, String> {
    if !listing.succeeded {
        return Err(format!("`vulkaninfo` ended with {}", listing.status));
    }
    adapter_choice(&vulkaninfo(&listing.stdout), asked)
}

/// What `vulkaninfo` reported, where it ran, ended with success and listed no instance
/// layer. Its list is the run's one check that no layer reaches it by a way
/// [`vulkan::Run::refuse_overrides`] does not read, so a `vulkaninfo` that did not run, ran
/// past its deadline or failed refuses the run, as one that lists a layer does.
fn listed_info(ended: std::io::Result<vulkan::Ended>) -> Result<VulkanInfo, String> {
    let ended = ended.map_err(|e| format!("`vulkaninfo` did not run: {e}"))?;
    if ended.killed_at.is_some() {
        return Err(format!("`vulkaninfo` ran past {VULKANINFO_DEADLINE:?}"));
    }
    if !ended.succeeded {
        return Err(format!("`vulkaninfo` ended with {}", ended.status));
    }
    // The layer paths keep every layer out: one listed came by another way, a settings file
    // or the registry, which the measurement's sink would not hear.
    match instance_layers(&ended.stdout) {
        Some(layers) if layers.is_empty() => Ok(vulkaninfo(&ended.stdout)),
        Some(layers) => Err(format!(
            "`vulkaninfo` lists the layer(s) {} under the measured environment, which loads \
             none: a run would measure them",
            layers.join(", ")
        )),
        None => Err("`vulkaninfo` printed no list of instance layers this tool reads, so no \
                     layer is shown kept out"
            .to_owned()),
    }
}

fn run_test(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    out: &Path,
    device: Option<&OnDevice>,
) -> Result<Vec<PathBuf>, String> {
    run_test_with(workspace, options, machine, m, out, device, None, &[])
}

/// [`run_test`], its files named for `variant` where there is one, and the test given the
/// directories `dirs` by variable, each as its absolute path, which the header's command
/// shows relative to the repository root.
#[expect(clippy::too_many_arguments, reason = "run_test's, and the two a variant adds")]
fn run_test_with(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    out: &Path,
    device: Option<&OnDevice>,
    variant: Option<&'static str>,
    dirs: &[(&'static str, PathBuf)],
) -> Result<Vec<PathBuf>, String> {
    if let Some(device) = device {
        held(options.adapter.as_deref(), device.chosen.as_ref())?;
    }
    let args = nextest_args(m.run, m.run.target());
    build(workspace, &no_run(&args))?;
    let env = short_env(options);
    let mut command = Command::new(&workspace.cargo);
    command.args(&args).current_dir(&workspace.root);
    // The device's environment first: it clears what it does not set.
    if let Some(device) = device {
        device.run.apply(&mut command);
    }
    // A short run sets the variable; a full one makes sure the caller's does not leak in.
    command.env_remove(SHORT_VAR).envs(env.iter().map(|(name, value)| (name, value)));
    // A test runs in its package's directory, so a directory is given whole.
    command.envs(dirs.iter().map(|(name, dir)| (name, dir)));
    pass_workers(&mut command, machine);
    let sampler = Sampler::start();
    let output = capture(&mut command, |_, _| {});
    let load = sampler.stop();
    let output = output?;
    let found = figures(&output)?;
    if found.is_empty() {
        return Err(format!("the test printed no line `{FIGURE_PREFIX}<name> <value>`"));
    }
    let workers = found
        .iter()
        .find(|(name, _)| name == "workers" || name == "frame_workers")
        .map_or_else(|| default_workers(machine), |(_, value)| value.clone());
    let mut shown = env.clone();
    shown.extend(dirs.iter().map(|(name, dir)| (*name, shown_path(&workspace.root, dir))));
    if let Some(n) = machine.workers_override {
        shown.push((WORKERS_VAR, n.to_string()));
    }
    let ran = shell_line(&shown, "cargo", &args);
    let mut header = header(options, machine, m, "release", workers, ran, load);
    header.variant = variant;
    if let Some(n) = machine.workers_override {
        header.notes.push((
            "Workers override".to_owned(),
            format!("`{WORKERS_VAR}={n}`: N, in place of the topology's"),
        ));
    }
    if let Some(device) = device {
        header.notes.extend(device_rows(device, &found)?);
    }
    write(out, &header, &found, &output)
}

/// The header's rows of `device` for a test on it, of the adapter its `device.adapter` figure
/// among `found` names, held to the device chosen where `--adapter` chose one
/// ([`tested_adapter`]).
///
/// # Errors
///
/// A device was chosen, and the test named another or none.
fn device_rows(
    device: &OnDevice,
    found: &[(String, String)],
) -> Result<Vec<(String, String)>, String> {
    let adapter = tested_adapter(device.chosen.as_ref(), found)?;
    Ok(device_notes(&device.setting, adapter))
}

/// The adapter a test on a device names in its `device.adapter` figure, among `found`, held
/// to the device `chosen` where `--adapter` chose one, as a client run is
/// ([`adapter_refusal`]): the test takes the backend's choice, which is the one chosen only
/// where the loader enumerates in the order `vulkaninfo` listed.
///
/// # Errors
///
/// A device was chosen, and the test named another or none, so that no figure of it is
/// filed under the one chosen.
fn tested_adapter<'f>(
    chosen: Option<&Chosen>,
    found: &'f [(String, String)],
) -> Result<Option<&'f str>, String> {
    let adapter = found.iter().find(|(name, _)| name == "device.adapter");
    let adapter = adapter.map(|(_, value)| value.as_str());
    match (chosen, adapter) {
        (Some(chosen), Some(name)) if !chosen.is(name) => Err(format!(
            "the test's device is `{name}`, whose name {} `{}`, the adapter `--adapter` names, \
             so no figure of it is recorded",
            chosen.test(),
            chosen.asked
        )),
        (Some(chosen), None) => Err(format!(
            "the test printed no `device.adapter`, so nothing shows its device is the adapter \
             `--adapter {}` names",
            chosen.asked
        )),
        _ => Ok(adapter),
    }
}

/// The variable naming the directory of the engine's cooked shaders for a test on a device, as
/// `cargo xtask gpu` sets it.
const SHADERS_VAR: &str = "LACTOSE_GPU_SHADERS";
/// The variable naming the directory of `gpu-cost`'s cooked salted source and its salt.
const SALTED_VAR: &str = "LACTOSE_MEASURE_SALTED";
/// The pipelines `gpu-cost` makes from each source, the salted one's entry pairs among them.
const COST_PIPELINES: u32 = 96;
/// The engine's shader sources, relative to the repository root.
const SHADER_SOURCES: &str = "shaders";

/// The source `gpu-cost` makes its source-cold pipelines from, `salted.slang`: `pipelines`
/// pairs of entry points, `vs_NN` and `fs_NN`, each folding the link-time constant `SALT`
/// with its own number into a literal, so that each entry's SPIR-V and MSL differ from every
/// other entry's and, under another salt, from every earlier run's. The vertex stage reads
/// `shaders/measure/cost.slang`'s push block.
#[must_use]
pub fn salted_source(pipelines: u32) -> String {
    let mut text = String::from(
        "// Written by `cargo xtask measure gpu-cost` for one run, never checked in: its \
         source-cold\n// pipelines, each entry pair folding the salted link-time constant \
         into its own literal.\n\nextern static const uint SALT;\n\nstruct Push\n{\n    \
         float4* positions;\n};\n\n[[vk::push_constant]] ConstantBuffer<Push> push;\n\n\
         struct Varyings\n{\n    float4 position : SV_Position;\n};\n\nstruct Colour\n{\n    \
         [[vk::location(0)]] float4 colour : SV_Target0;\n};\n",
    );
    for at in 0..pipelines {
        let _ = write!(
            text,
            "\n[shader(\"vertex\")]\nVaryings vs_{at:02}(uint vertex : SV_VulkanVertexID)\n{{\n    \
             Varyings result;\n    result.position = push.positions[vertex];\n    \
             result.position.z = float((SALT + {at}u) % 16777216u) / 33554432.0;\n    \
             return result;\n}}\n\n[shader(\"fragment\")]\nColour fs_{at:02}()\n{{\n    \
             Colour result;\n    result.colour = float4(float((SALT + {at}u) % 16777216u) / \
             16777216.0, 0.5, 0.25, 1.0);\n    return result;\n}}\n"
        );
    }
    text
}

/// `salted.slang`'s link module, which gives `SALT` its value.
#[must_use]
pub fn salted_link(salt: u32) -> String {
    format!(
        "// Written by `cargo xtask measure gpu-cost` for one run: the salt of its source-cold \
         pipelines.\nmodule salted_link;\n\nexport static const uint SALT = {salt}u;\n"
    )
}

/// A path for a header: relative to the repository root where it is inside it, else cut to
/// its file name, so that no file names a path of this machine.
fn shown_path(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(inside) => inside.to_string_lossy().replace('\\', "/"),
        Err(_) => redacted(&path.to_string_lossy(), None),
    }
}

/// The pinned Slang compiler, installed under the target directory where it is not.
fn slang_compiler(workspace: &Workspace) -> Result<PathBuf, String> {
    let pin = crate::slang::Pin::parse(&read_file(&workspace.root.join(crate::slang::PIN_FILE))?)?;
    crate::slang::install(&pin, &workspace.target_dir)
}

/// The engine's shaders cooked with the pinned Slang under `target/measure/shaders`, as
/// `cargo xtask gpu` cooks them: the whole cooked shaders' directory.
fn cook_engine_shaders(workspace: &Workspace) -> Result<PathBuf, String> {
    let slangc = slang_compiler(workspace)?;
    let dir = workspace.target_dir.join("measure").join("shaders");
    eprintln!("measure: cooking {SHADER_SOURCES}");
    let sources = workspace.root.join(SHADER_SOURCES);
    crate::slang::cook(&workspace.cargo, &workspace.root, &slangc, &sources, &dir)?;
    Ok(dir.join("shaders"))
}

/// `gpu-cost`: the engine's shaders cooked once, then under each driver a source salted for
/// that run cooked and the test run, each driver's pair of files named for it. A salt is the
/// clock's nanoseconds, folded to 24 bits, as the source folds it; the cook and the build
/// are before each window opens.
fn run_gpu_cost(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    out: &Path,
    devices: &mut Devices,
) -> Result<Vec<PathBuf>, String> {
    let shaders = devices.shaders(workspace)?;
    let slangc = slang_compiler(workspace)?;
    let dir = workspace.target_dir.join("measure").join("gpu-cost");
    let mut written = Vec::new();
    for driver in options.drivers() {
        let device = devices.get(workspace, options, driver)?;
        let salt = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.subsec_nanos() ^ (since.as_secs() as u32))
            % (1 << 24);
        let salted = dir.join(format!("salted-{}", driver.name()));
        let source = salted.join("src");
        let _ = fs::remove_dir_all(&salted);
        fs::create_dir_all(&source).map_err(|e| format!("{}: {e}", source.display()))?;
        for (name, text) in [
            ("salted.slang", salted_source(COST_PIPELINES)),
            ("salted.link.slang", salted_link(salt)),
        ] {
            let file = source.join(name);
            fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
        }
        eprintln!("measure: cooking the source salted {salt} for {}", driver.name());
        crate::slang::cook(&workspace.cargo, &workspace.root, &slangc, &source, &salted)?;
        // The whole cooked shaders, as `cargo xtask gpu` gives the tests, not the code alone.
        let cooked = salted.join("shaders");
        let file = cooked.join("salt");
        fs::write(&file, salt.to_string()).map_err(|e| format!("{}: {e}", file.display()))?;
        let extra = [(SHADERS_VAR, shaders.clone()), (SALTED_VAR, cooked)];
        written.extend(run_test_with(
            workspace,
            options,
            machine,
            m,
            out,
            Some(device),
            Some(driver.name()),
            &extra,
        )?);
    }
    Ok(written)
}

/// The frames of `triangle`'s fixed-frame run, criterion 1's.
pub const TRIANGLE_FRAMES: &str = "600";

/// The frames of the walk's fixed-frame run, criterion 5(b)'s. Its comparison reads the last one
/// alone, and at the walk's extent each costs about 0.13 s under Metal's shader validation.
pub const WALK_FRAMES: &str = "150";

/// How long `triangle`'s run of the client binary may take: the run is about 20 seconds on
/// the M1 under its validators, so this is a margin for a loaded machine.
const TRIANGLE_DEADLINE: Duration = Duration::from_secs(600);

/// The test binaries of `lactose-rhi-vulkan` that hold the layer's canaries: its library's
/// unit tests and its `integration` target.
const CANARY_BINARIES: [Option<&str>; 2] = [None, Some("integration")];

/// The fields of the client binary's `Outcome` line, as its `Debug` prints them between its
/// braces. `None` where the line is not one.
fn outcome_fields(line: &str) -> Option<&str> {
    line.trim().strip_prefix("Outcome { ")?.strip_suffix(" }")
}

/// A field's value in `text`: what follows `name: ` at its start or after a `, ` or `{ `.
fn outcome_field(text: &str, name: &str) -> Option<String> {
    let key = format!("{name}: ");
    let at = text
        .match_indices(&key)
        .map(|(at, _)| at)
        .find(|&at| at == 0 || text[..at].ends_with(", ") || text[..at].ends_with("{ "))?;
    let rest = &text[at + key.len()..];
    let end = if rest.starts_with("Some(") {
        // To the parenthesis that closes `Some(`.
        let mut depth = 0usize;
        rest.char_indices().find_map(|(at, c)| match c {
            '(' | '[' | '{' => {
                depth += 1;
                None
            }
            ')' | ']' | '}' => {
                depth -= 1;
                (depth == 0).then_some(at + 1)
            }
            _ => None,
        })?
    } else {
        rest.find(", ").unwrap_or(rest.len())
    };
    Some(rest[..end].to_owned())
}

/// The figures of the client binary's `Outcome` line, as its `Debug` prints it: each count
/// under its field's name, the comparison's counts as `counts.<field>` and `surely` as its
/// list, `none` for a field that is `None`. `None` where the line is not one.
#[must_use]
pub fn outcome_figures(line: &str) -> Option<Vec<(String, String)>> {
    let body = outcome_fields(line)?;
    let mut found = Vec::new();
    for name in ["frames", "drew", "held", "shed", "dropped", "busy", "messages"] {
        let value = outcome_field(body, name)?;
        value.parse::<u64>().ok()?;
        found.push((name.to_owned(), value));
    }
    match outcome_field(body, "counts")?.as_str() {
        "None" => found.push(("counts".to_owned(), "none".to_owned())),
        counts => {
            let inner = counts.strip_prefix("Some(Counts { ")?.strip_suffix(" })")?;
            for name in ["drawn", "clear", "margin"] {
                let value = outcome_field(inner, name)?;
                value.parse::<u64>().ok()?;
                found.push((format!("counts.{name}"), value));
            }
        }
    }
    match outcome_field(body, "surely")?.as_str() {
        "None" => found.push(("surely".to_owned(), "none".to_owned())),
        surely => {
            let list = surely.strip_prefix("Some([")?.strip_suffix("])")?;
            found.push(("surely".to_owned(), list.to_owned()));
        }
    }
    Some(found)
}

/// Why the client binary's fixed-frame run fails criterion 1 beside what [`vulkan::judge`]
/// reads: no `Outcome` line, fewer than [`TRIANGLE_FRAMES`] frames, the comparison not made, a
/// slot with no pixel surely its colour, or a line its log wrote at warn or above. How many of
/// the frames were presented is not held: a window may drop them.
#[must_use]
pub fn triangle_failures(output: &str) -> Vec<String> {
    let mut failures = fixed_failures(output, TRIANGLE_FRAMES);
    if let Some(found) = output.lines().find_map(outcome_figures) {
        let surely = found.iter().find(|(name, _)| name == "surely").map(|(_, list)| list);
        match surely.map(String::as_str) {
            Some("none") | None => {
                failures.push("the run counted no pixels surely drawn".to_owned());
            }
            Some(list) => {
                if list.split(", ").any(|n| n == "0") {
                    failures.push(format!("a slot has no pixel surely its colour: [{list}]"));
                }
            }
        }
    }
    failures
}

/// What [`triangle_failures`] holds of every fixed-frame run of the client binary, whatever its
/// reference counts: the `Outcome` line, the `frames` asked for, a comparison made and a quiet log.
fn fixed_failures(output: &str, frames: &str) -> Vec<String> {
    let mut failures = Vec::new();
    let found = output.lines().find_map(outcome_figures);
    match &found {
        None => failures.push("the binary printed no `Outcome` line".to_owned()),
        Some(found) => {
            let get = |name: &str| found.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
            let count = |text: &str| text.parse::<u64>().unwrap_or(0);
            let ran = get("frames").map_or(0, count);
            if ran < count(frames) {
                failures.push(format!("{ran} frames ran, where {frames} were asked for"));
            }
            if get("counts") == Some("none") {
                failures.push("the last frame was not compared with the reference".to_owned());
            }
        }
    }
    // `tracing`'s format: the time, then the level.
    let loud = output
        .lines()
        .filter(|line| {
            let mut words = line.split_whitespace();
            words.next().is_some_and(|time| time.ends_with('Z') && time.contains('T'))
                && words.next().is_some_and(|level| level == "WARN" || level == "ERROR")
        })
        .count();
    if loud > 0 {
        failures.push(format!("{loud} line(s) of the binary's log at warn or above"));
    }
    failures
}

/// Why the client binary's fixed-frame run over a cooked scene of `instances` static instances
/// fails criterion 1(c) beside what [`vulkan::judge`] reads: [`triangle_failures`]'s, no pack
/// mounted, no frame of those that ran before the region had loaded, or a count of pixels surely
/// drawn for more or fewer instances than the scene has. The binary counts the frames asked for
/// from the load on, and a store answers a step after it is asked at the soonest, so a run of
/// those frames alone counted from a region that had not loaded.
#[must_use]
pub fn streamed_failures(output: &str, instances: usize) -> Vec<String> {
    let mut failures = triangle_failures(output);
    if let Some(outcome) = output.lines().find_map(outcome_fields)
        && outcome_field(outcome, "packs").is_none_or(|packs| packs == "0")
    {
        failures.push("the run mounted no pack".to_owned());
    }
    let found = output.lines().find_map(outcome_figures).unwrap_or_default();
    let ran = found.iter().find(|(name, _)| name == "frames").map(|(_, ran)| ran.as_str());
    if ran == Some(TRIANGLE_FRAMES) {
        failures.push(format!(
            "{TRIANGLE_FRAMES} frames ran and none before the region had loaded, so they were not \
             counted from its load"
        ));
    }
    let list = found.iter().find(|(name, _)| name == "surely").map(|(_, list)| list.as_str());
    let counted = list.filter(|list| *list != "none").map(|list| list.split(", ").count());
    if let Some(counted) = counted.filter(|counted| *counted != instances) {
        failures.push(format!("{counted} instances were drawn, where the scene has {instances}"));
    }
    failures
}

/// Why the client binary's fixed-frame run over the walk's two packs fails criterion 5(b)
/// beside what [`vulkan::judge`] reads: what every fixed-frame run is held to, another count of
/// packs mounted, no join its last frame is counted from, fewer than [`WALK_FRAMES`] frames from
/// that join on, or a last frame that was not held, as the walk's is, to `characters` skinned on
/// the host. The binary holds the pixels and the vertices itself, and exits 1 on a difference.
#[must_use]
pub fn walk_failures(output: &str, characters: usize) -> Vec<String> {
    let mut failures = fixed_failures(output, WALK_FRAMES);
    let Some(outcome) = output.lines().find_map(outcome_fields) else { return failures };
    let packs = outcome_field(outcome, "packs").unwrap_or_default();
    if packs != "2" {
        failures.push(format!("the run mounted {packs} pack(s), where the walk has 2"));
    }
    let joined = outcome_field(outcome, "joined").unwrap_or_default();
    let joined = joined.strip_prefix("Some(").and_then(|joined| joined.strip_suffix(')'));
    match joined.and_then(|joined| joined.parse::<u64>().ok()) {
        None => {
            failures.push("the run held no join, so its last frame may be of any tick".to_owned());
        }
        // A frame runs each tick from the first, so those before the join are its tick's count.
        Some(joined) => {
            let ran = outcome_field(outcome, "frames").unwrap_or_default();
            let least = joined + WALK_FRAMES.parse::<u64>().expect("a number of frames");
            if ran.parse::<u64>().is_ok_and(|ran| ran < least) {
                failures.push(format!(
                    "{ran} frames ran, where {WALK_FRAMES} from the join at {joined} make {least}"
                ));
            }
        }
    }
    let walk = outcome_field(outcome, "walk").unwrap_or_default();
    let held = walk.split_once("Skinned { characters: ").and_then(|(_, rest)| rest.split_once(','));
    let held = held.map_or("0", |(held, _)| held);
    if held != characters.to_string() {
        failures.push(format!(
            "{held} characters were held to the host's, where the walk has {characters}"
        ));
    }
    failures
}

/// The adapter of each `DeviceInfo` line the client binary logged in `output`, in order, as
/// its `Debug` prints the name: the escapes of a quote and of a backslash undone, and no other.
fn logged_adapters(output: &str) -> impl Iterator<Item = String> + '_ {
    const KEY: &str = "adapter: \"";
    output.lines().filter_map(|line| {
        let info = &line[line.find("DeviceInfo { ")?..];
        let mut chars = info[info.find(KEY)? + KEY.len()..].chars();
        let mut name = String::new();
        loop {
            match chars.next()? {
                '"' => return Some(name),
                '\\' => match chars.next()? {
                    escaped @ ('"' | '\\') => name.push(escaped),
                    other => name.extend(['\\', other]),
                },
                c => name.push(c),
            }
        }
    })
}

/// Why the device test whose output is `text`, one that logs its `DeviceInfo`, ran on no
/// device `chosen`: a `DeviceInfo` line names another ([`Chosen::is`]), or none is logged.
/// `None` where every line it logged names the device chosen.
#[must_use]
pub fn logged_refusal(text: &str, chosen: &Chosen) -> Option<String> {
    let asked = &chosen.asked;
    let logged: Vec<String> = logged_adapters(text).collect();
    if let Some(name) = logged.iter().find(|name| !chosen.is(name)) {
        let test = chosen.test();
        return Some(format!(
            "the test's device is `{name}`, whose name {test} `{asked}`, the adapter `--adapter` \
             names"
        ));
    }
    logged.is_empty().then(|| {
        format!(
            "the test logged no `DeviceInfo` line, so nothing shows its device is the adapter \
             `--adapter {asked}` names"
        )
    })
}

/// The adapter the client binary's first `DeviceInfo` line names in `output`, the run's
/// output, where it logged one.
#[must_use]
pub fn client_adapter(output: &str) -> Option<String> {
    logged_adapters(output).next()
}

/// The most of its last lines a refused run of the client binary that made no device leaves
/// in its record.
const REFUSED_LINES: usize = 8;

/// Why a run of the client binary given `--adapter` is not the adapter's, so that no figure
/// of it is recorded under the adapter's name, and the lines of its output its record keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// Why, in a line.
    pub why: String,
    /// The `DeviceInfo` lines of a run on another adapter; the last lines, [`REFUSED_LINES`]
    /// at most, of one that ended with a failure before it logged its device, the binary's
    /// error among them; none of one that ended with success and logged no device, whose
    /// figures may be among its last lines.
    pub lines: Vec<String>,
}

impl Refusal {
    /// The refused run `ended` as its record keeps it: how it ended, and [`lines`](Self::lines)
    /// alone as its output, so that no figure of another adapter is recorded.
    #[must_use]
    pub fn kept(&self, ended: &vulkan::Ended) -> vulkan::Ended {
        let stderr = self.lines.iter().map(|line| format!("{line}\n")).collect();
        vulkan::Ended { stdout: String::new(), stderr, ..ended.clone() }
    }
}

/// Why the run of the client binary given `--adapter` that `ended` is not the device it
/// `chosen`: it logged a `DeviceInfo` line naming another ([`Chosen::is`]: by a name that does
/// not contain the one asked, the test by which `lactose-rhi-vulkan` chooses an adapter, or,
/// where the one asked is a whole name, by any other), or none. `None` where every line it
/// logged names the device chosen.
#[must_use]
pub fn adapter_refusal(ended: &vulkan::Ended, chosen: &Chosen) -> Option<Refusal> {
    let text = ended.text();
    let asked = &chosen.asked;
    let logged: Vec<String> = logged_adapters(&text).collect();
    if let Some(name) = logged.iter().find(|name| !chosen.is(name)) {
        let test = chosen.test();
        return Some(Refusal {
            why: format!(
                "the client's device is `{name}`, whose name {test} `{asked}`, the adapter \
                 `--adapter` names"
            ),
            lines: text
                .lines()
                .filter(|line| line.contains("DeviceInfo { "))
                .map(str::to_owned)
                .collect(),
        });
    }
    if !logged.is_empty() {
        return None;
    }
    if ended.succeeded {
        return Some(Refusal {
            why: format!(
                "the client ended with {} and logged no `DeviceInfo` line, so nothing shows its \
                 device is the adapter `--adapter {asked}` names",
                ended.status
            ),
            lines: Vec::new(),
        });
    }
    let lines: Vec<&str> = text.lines().collect();
    let last = &lines[lines.len().saturating_sub(REFUSED_LINES)..];
    let deadline = ended.killed_at.map_or_else(String::new, |at| {
        format!(", killed at its deadline of {} s,", at.as_secs_f64())
    });
    Some(Refusal {
        why: format!(
            "the client ended with {}{deadline} before it logged its device, so it ran on no \
             adapter `--adapter {asked}` names{}",
            ended.status,
            last.last().map_or_else(String::new, |line| format!(": `{}`", line.trim()))
        ),
        lines: last.iter().map(|line| (*line).to_owned()).collect(),
    })
}

/// The backend a run of the client binary asks for (`--backend`), always named: the binary's
/// default is Metal on macOS, and a run under a Vulkan driver must not take it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientBackend {
    /// `--backend metal`.
    Metal,
    /// `--backend vulkan`.
    Vulkan,
}

impl ClientBackend {
    /// The value of `--backend`.
    #[must_use]
    pub fn arg(self) -> &'static str {
        match self {
            Self::Metal => "metal",
            Self::Vulkan => "vulkan",
        }
    }
}

/// The client binary's arguments a run of the tool gives it ahead of its mode's: the
/// shaders' directory, the pipeline cache, the backend and, where one is named, the adapter.
#[must_use]
pub fn client_args(
    shaders: &Path,
    cache: &Path,
    backend: ClientBackend,
    adapter: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "--shaders".to_owned(),
        shaders.to_string_lossy().into_owned(),
        "--cache".to_owned(),
        cache.to_string_lossy().into_owned(),
        "--backend".to_owned(),
        backend.arg().to_owned(),
    ];
    if let Some(adapter) = adapter {
        args.extend(["--adapter".to_owned(), adapter.to_owned()]);
    }
    args
}

/// The arguments of `triangle`'s fixed-frame run on the Vulkan device `chosen`, where
/// `--adapter` chose one, in `run_dir`, its pipeline cache and its dump there.
fn triangle_args(chosen: Option<&Chosen>, shaders: &Path, run_dir: &Path) -> Vec<String> {
    let cache = run_dir.join("pipeline-cache.bin");
    let asked = chosen.map(|chosen| chosen.asked.as_str());
    let mut args = client_args(shaders, &cache, ClientBackend::Vulkan, asked);
    args.extend([
        "--fixed".to_owned(),
        TRIANGLE_FRAMES.to_owned(),
        run_dir.join("dump").to_string_lossy().into_owned(),
    ]);
    args
}

/// What `triangle`'s fixed-frame run adds to its driver's record.
#[derive(Debug)]
struct TriangleRun {
    /// Its rows: how it ended, then where it is the adapter's its figures, its validators'
    /// messages and its driver's lines.
    found: Vec<(String, String)>,
    /// Why it fails criterion 1, each a clause.
    failures: Vec<String>,
    /// Its entry and output for the file's output.
    output: String,
    /// The adapter its `DeviceInfo` line names, where it is the one asked: the header's
    /// device.
    adapter: Option<String>,
    /// Where it is refused as not the adapter's, what standard error shows of it, which the
    /// file does not: how it ended, why, and its whole output.
    refused: Option<String>,
}

/// Judges `triangle`'s fixed-frame run that `ended`, on the device `chosen` where `--adapter`
/// chose one, `metal` where Metal's validation was on. A run refused as not the adapter's
/// ([`adapter_refusal`]) records how it ended and the refusal's lines alone, and fails the
/// criterion; the driver's canaries, judged on the adapter named, stand beside it.
fn triangle_run(chosen: Option<&Chosen>, ended: vulkan::Ended, metal: bool) -> TriangleRun {
    if let Some(refusal) = chosen.and_then(|chosen| adapter_refusal(&ended, chosen)) {
        let kept = refusal.kept(&ended);
        let mut verdict = vulkan::judge_ended(CLIENT, &kept, None, metal);
        verdict.failure = Some(refusal.why.clone());
        let mut output = vulkan::entry(CLIENT, "--fixed", &[], &verdict, &kept);
        output.push_str(&vulkan::output(CLIENT, &kept));
        return TriangleRun {
            found: vec![("run".to_owned(), ended.status.clone())],
            failures: vec![format!("the run: {} (no figure of it is recorded)", refusal.why)],
            output,
            adapter: None,
            refused: Some(format!(
                "the run ended with {} and is refused: {}\n{}",
                ended.status,
                refusal.why,
                vulkan::output(CLIENT, &ended)
            )),
        };
    }
    let text = ended.text();
    let verdict = vulkan::judge_ended(CLIENT, &ended, None, metal);
    let mut failures: Vec<String> = verdict.failure.iter().cloned().collect();
    failures.extend(triangle_failures(&text));
    let mut found = vec![("run".to_owned(), ended.status.clone())];
    found.extend(text.lines().find_map(outcome_figures).unwrap_or_default());
    found.push(("validator_messages".to_owned(), verdict.messages.len().to_string()));
    found.push(("driver_lines".to_owned(), verdict.driver.len().to_string()));
    let mut output = vulkan::entry(CLIENT, "--fixed", &[], &verdict, &ended);
    output.push_str(&vulkan::output(CLIENT, &ended));
    TriangleRun {
        found,
        failures: failures.iter().map(|why| format!("the run: {why}")).collect(),
        output,
        adapter: client_adapter(&text),
        refused: None,
    }
}

/// The rows, failures and output of one backend's file of the client binary's runs.
#[derive(Debug, Default)]
struct Record {
    found: Vec<(String, String)>,
    failures: Vec<String>,
    output: String,
}

/// One driver's `triangle` record: its `canaries`' rows, failures and output, then the
/// fixed-frame run's as [`triangle_run`] judged it, a refused run's figures and output
/// among none of them, then the criterion.
fn triangle_record(canaries: Record, client: TriangleRun) -> Record {
    let Record { mut found, mut failures, mut output } = canaries;
    found.extend(client.found);
    failures.extend(client.failures);
    found.push((
        "criterion".to_owned(),
        if failures.is_empty() {
            "met".to_owned()
        } else {
            format!("not met: {}", failures.join("; "))
        },
    ));
    output.push_str(&client.output);
    Record { found, failures, output }
}

/// Builds the release client and returns its path.
fn build_client(workspace: &Workspace) -> Result<PathBuf, String> {
    let args = ["build", "--locked", "--release", "-p", CLIENT, "--bin", CLIENT];
    build(workspace, &args.map(str::to_owned))?;
    let name = format!("{CLIENT}{}", std::env::consts::EXE_SUFFIX);
    Ok(workspace.target_dir.join("release").join(name))
}

/// The binaries of [`CANARY_BINARIES`], built, each with its ignored tests.
fn canary_binaries(workspace: &Workspace) -> Result<Vec<(PathBuf, Vec<String>)>, String> {
    let bin = workspace.target_dir.join("measure").join("bin");
    let (cargo, root) = (&workspace.cargo, &workspace.root);
    CANARY_BINARIES
        .into_iter()
        .map(|target| {
            let binary = vulkan::test_binary(cargo, root, &bin, "lactose-rhi-vulkan", target)?;
            let tests = vulkan::ignored_tests(&binary)?;
            Ok((binary, tests))
        })
        .collect()
}

/// Runs each canary of `run`'s validators in a process of its own, from `binaries`, then
/// Metal's API validation's where Metal's validation is on: their rows, failures and output.
fn run_canaries(
    workspace: &Workspace,
    run: &vulkan::Run,
    binaries: &[(PathBuf, Vec<String>)],
) -> Result<Record, String> {
    let mut canaries = Record::default();
    let Record { found, failures, output } = &mut canaries;
    // The canaries first: a layer that did not load reports nothing, and the run after
    // would pass for clean.
    for (canary, ids) in &run.canaries {
        let name = canary.rsplit("::").next().unwrap_or(canary);
        let Some((binary, _)) =
            binaries.iter().find(|(_, tests)| tests.iter().any(|t| t == canary))
        else {
            failures.push(format!("{canary}: a listed canary no test binary holds"));
            found.push((format!("canary.{name}"), "FAILED, no test binary holds it".to_owned()));
            continue;
        };
        let mut command = Command::new(binary);
        run.apply(&mut command)
            .args(["--exact", canary, "--ignored", "--nocapture", "--test-threads", "1"])
            .stdin(Stdio::null());
        let ended = vulkan::run_bounded(&mut command, vulkan::DEADLINE)
            .map_err(|e| format!("cannot run {}: {e}", binary.display()))?;
        let verdict = vulkan::judge_ended(canary, &ended, Some(ids), run.metal);
        output.push_str(&vulkan::entry("lactose-rhi-vulkan", canary, &[], &verdict, &ended));
        let word = match (&verdict.failure, &verdict.said) {
            (Some(_), _) => {
                failures.push(format!("{canary}: {}", verdict.word()));
                verdict.word()
            }
            // A canary skipped for what its device lacks, which it names.
            (None, Some(said)) if said.starts_with("skipped, ") => said.clone(),
            (None, _) => format!("heard {}", verdict.messages.len() + verdict.reports.len()),
        };
        found.push((format!("canary.{name}"), word));
    }
    if run.metal {
        metal_canary(workspace, vulkan::METAL_CANARIES[0], &mut canaries)?;
    }
    Ok(canaries)
}

/// Runs the canary of the validator of Metal's that `canary` names, through Metal's script and
/// under both, into `record`: heard where its message is and the script ended as it does.
fn metal_canary(
    workspace: &Workspace,
    (canary, phrasings, aborts): (&str, &[&str], bool),
    record: &mut Record,
) -> Result<(), String> {
    let step = vulkan::metal_step(&workspace.root, &["--canary", canary])?;
    let word = match vulkan::said(phrasings, &step.stderr) {
        Some(says) if step.status.success() != aborts => format!("heard `{says}`"),
        _ => {
            record.failures.push(format!(
                "Metal {canary} validation's canary was not heard: it ended with {}",
                step.status
            ));
            format!("FAILED, not heard; it ended with {}", step.status)
        }
    };
    record.output.push_str(&format!("{} --canary {canary}: {word}\n", vulkan::METAL_SCRIPT));
    record.found.push((format!("canary.metal_{canary}"), word));
    Ok(())
}

/// The header's rows of `device` for the client binary's run on it named `named`, on a window
/// under the validators of `run`, the layer `pin`'s. The first of `from` is the repository's
/// root and the second the SDK's, which its variables' paths are written from.
fn validated_notes(
    device: &OnDevice,
    named: Option<&str>,
    run: &vulkan::Run,
    pin: &vulkan::Pin,
    [root, sdk]: [&Path; 2],
) -> Vec<(String, String)> {
    let mut notes = device_notes(&device.setting, named);
    let environment: Vec<String> = run
        .set
        .iter()
        .map(|(name, value)| format!("`{name}={}`", cut_path(value, root, Some(sdk))))
        .collect();
    for (name, value) in &mut notes {
        match name.as_str() {
            "Validation" => {
                *value = format!(
                    "the pinned layer {}'s core, synchronisation (with load after store) and \
                     thread-safety validation{}, each canary run in a process of its own first",
                    pin.version,
                    if run.metal { ", and Metal's API and shader validation" } else { "" },
                );
            }
            "Environment" => *value = environment.join(", "),
            "Presentation" => WINDOWED.clone_into(value),
            _ => {}
        }
    }
    notes
}

/// The header's `Presentation` of the client binary's fixed-frame run.
const WINDOWED: &str = "a window, the present thread drawing each frame's offscreen target to \
                        the swapchain's image; the display held awake by the caller";

/// `triangle`: under each driver, the layer's canaries, Metal's API validation's canary under
/// MoltenVK, then the client binary's fixed-frame run, each in a process of its own under the
/// environment `cargo xtask gpu` gives its tests; each driver's pair of files named for it.
/// Every run and canary is judged and recorded before the measurement fails on any of them;
/// a client run refused as not the adapter's is recorded without its output ([`triangle_run`]).
fn run_triangle(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    out: &Path,
    devices: &mut Devices,
) -> Result<Vec<PathBuf>, String> {
    let shaders = devices.shaders(workspace)?;
    let pin = vulkan::Pin::parse(&read_file(&workspace.root.join(vulkan::PIN_FILE))?)?;
    let sdk = vulkan::sdk(&pin, &workspace.target_dir)?;
    let dir = workspace.target_dir.join("measure").join("triangle");
    let [layers, no_layers] = vulkan::layer_dirs(&sdk, &dir)?;
    let binary = build_client(workspace)?;
    let canary_binaries = canary_binaries(workspace)?;
    let mut written = Vec::new();
    let mut failed = Vec::new();
    for driver in options.drivers() {
        // The device's identity, `vulkaninfo`'s under the measured environment.
        let device = devices.get(workspace, options, driver)?;
        let chosen = held(options.adapter.as_deref(), device.chosen.as_ref())?;
        let run = vulkan::Run::environment(
            driver,
            &sdk,
            [&layers, &no_layers, &shaders],
            vulkan::Validators::Plain,
            chosen.map(|chosen| chosen.asked.as_str()),
        )?;
        // The canaries run in the repository's root, the client in a directory of its own.
        run.refuse_overrides(&workspace.root)?;
        let canaries = run_canaries(workspace, &run, &canary_binaries)?;
        let run_dir = dir.join(driver.name());
        let _ = fs::remove_dir_all(&run_dir);
        fs::create_dir_all(&run_dir).map_err(|e| format!("{}: {e}", run_dir.display()))?;
        run.refuse_overrides(&run_dir)?;
        let run_args = triangle_args(chosen, &shaders, &run_dir);
        let mut command = Command::new(&binary);
        run.apply(&mut command).args(&run_args).current_dir(&run_dir).stdin(Stdio::null());
        pass_workers(&mut command, machine);
        eprintln!("measure: triangle under {}, {TRIANGLE_FRAMES} frames", driver.name());
        let sampler = Sampler::start();
        let ended = vulkan::run_bounded(&mut command, TRIANGLE_DEADLINE);
        let load = sampler.stop();
        let ended = ended.map_err(|e| format!("cannot run {}: {e}", binary.display()))?;
        let client = triangle_run(chosen, ended, run.metal);
        if let Some(refused) = &client.refused {
            // Refused: the file keeps none of its output, the log all of it.
            eprint!("measure: triangle under {}: {refused}", driver.name());
        }
        // A refused run's device is not the header's: the one listed device the name asked
        // chose is, which the canaries ran on.
        let named = client.adapter.clone().or_else(|| {
            let chosen = chosen?;
            let names = device_names(&device.setting.info);
            names.into_iter().find(|name| chosen.is(name)).map(str::to_owned)
        });
        let Record { found, failures, output } = triangle_record(canaries, client);
        let shown: Vec<String> =
            run_args.iter().map(|arg| shown_path(&workspace.root, Path::new(arg))).collect();
        let ran = shell_line(&[], &format!("target/release/{CLIENT}"), &shown);
        let mut header =
            header(options, machine, m, "release", default_workers(machine), ran, load);
        header.variant = Some(driver.name());
        let from = [workspace.root.as_path(), &sdk.root];
        header.notes.extend(validated_notes(device, named.as_deref(), &run, &pin, from));
        header.notes.push((
            "Present split".to_owned(),
            "the frames that drew split between queued (`drew`), `held`, `shed` and `dropped` \
             as this one run's present thread met them: another run splits them otherwise, and \
             criterion 1 reads none of them"
                .to_owned(),
        ));
        written.extend(write(out, &header, &found, &output)?);
        if !failures.is_empty() {
            failed.push(format!("under {}: {}", driver.name(), failures.join("; ")));
        }
    }
    if failed.is_empty() {
        Ok(written)
    } else {
        for file in &written {
            eprintln!("measure: wrote {}", file.display());
        }
        Err(format!("criterion 1 is not met {}", failed.join(", and ")))
    }
}

/// `frame-pace`'s real-time run and floor run, in seconds: a full run's, then a short
/// run's. The real-time run is both the plan's shown run of ten seconds or more and its run
/// of a minute or more at real time.
const PACE_SECONDS: [(u32, u32); 2] = [(60, 60), (12, 20)];
/// How long past its seconds a run of `frame-pace` may take: its device, its pipelines and
/// its shutdown.
const PACE_GRACE: Duration = Duration::from_secs(120);
/// The Swift script that reads each active display's refresh rate on macOS.
pub const DISPLAY_SCRIPT: &str = "tools/xtask/display/rate.swift";

/// The display's refresh rate as `frame-pace` reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayRate {
    /// The display mode's exact rate in hertz, where it is read.
    pub hz: Option<f64>,
    /// Where it came from, or why it is unread, with what the screen reports beside it and
    /// every other display's rate.
    pub source: String,
}

/// The rate in the display script's output, one line a display: the main display's, where
/// the window opens, its mode's where that is not zero and its display link's nominal period
/// where it is (a display of variable rate reports none); its screen's greatest frames a
/// second, which MoltenVK falls back to only where the mode reports 0, named beside it; and
/// the mode's rate of each other display.
#[must_use]
pub fn display_rate_of(output: &str) -> DisplayRate {
    let displays: Vec<Vec<&str>> = output
        .lines()
        .filter_map(|line| line.strip_prefix("display "))
        .map(|line| line.split(' ').collect())
        .collect();
    let value = |fields: &[&str], name: &str| {
        let at = fields.iter().position(|field| *field == name)?;
        fields.get(at + 1)?.parse::<f64>().ok()
    };
    let others: Vec<String> = displays
        .iter()
        .filter(|fields| !fields.contains(&"main"))
        .map(|fields| {
            value(fields, "mode_hz").map_or_else(
                || format!("display {} no mode's rate", fields[0]),
                |hz| format!("display {} {hz:.6} Hz", fields[0]),
            )
        })
        .collect();
    let others = if others.is_empty() {
        "no other display".to_owned()
    } else {
        format!("the other displays: {}", others.join(", "))
    };
    let Some(main) = displays.iter().find(|fields| fields.contains(&"main")) else {
        return DisplayRate { hz: None, source: format!("unread: no main display; {others}") };
    };
    let screen = value(main, "screen_fps").map_or_else(
        || "the screen's greatest frames a second unreported".to_owned(),
        |fps| format!("the screen's greatest frames a second {fps}"),
    );
    let mode = value(main, "mode_hz").filter(|hz| *hz > 0.0);
    match (mode, value(main, "link_hz").filter(|hz| *hz > 0.0)) {
        (Some(hz), link) => DisplayRate {
            hz: Some(hz),
            source: format!(
                "{hz:.6} Hz, the main display's mode (`CGDisplayModeGetRefreshRate`); {}; \
                 {screen}; {others}",
                link.map_or_else(
                    || "the display link's nominal period unreported".to_owned(),
                    |link| format!("the display link's nominal period {link:.6} Hz"),
                ),
            ),
        },
        (None, Some(hz)) => DisplayRate {
            hz: Some(hz),
            source: format!(
                "{hz:.6} Hz, the main display's link's nominal period, the mode reporting no \
                 rate; {screen}; {others}"
            ),
        },
        (None, None) => DisplayRate {
            hz: None,
            source: format!(
                "unread: neither the main display's mode nor its display link gave a rate; \
                 {screen}; {others}"
            ),
        },
    }
}

fn display_rate(root: &Path) -> DisplayRate {
    if !cfg!(target_os = "macos") {
        return DisplayRate {
            hz: None,
            source: "unread: `frame-pace` reads the display mode's rate on macOS alone".to_owned(),
        };
    }
    let output =
        Command::new("swift").current_dir(root).arg(DISPLAY_SCRIPT).stdin(Stdio::null()).output();
    match output {
        Ok(output) if output.status.success() => {
            display_rate_of(&String::from_utf8_lossy(&output.stdout))
        }
        Ok(output) => DisplayRate {
            hz: None,
            source: format!("unread: {DISPLAY_SCRIPT} ended with {}", output.status),
        },
        Err(e) => DisplayRate { hz: None, source: format!("unread: cannot run swift: {e}") },
    }
}

/// Why a swapchain reports no display times, as `frame-pace`'s file says it.
const NO_DISPLAY_TIMES: &str = "`lactose-rhi-vulkan` reads display times from \
    `VK_GOOGLE_display_timing` alone, and D162 admits `VK_EXT_present_timing` and \
    `VK_KHR_present_wait`'s completions only once a run shows they follow the display: a \
    driver that offers neither of the first two, as KosmicKrisp offers neither, \
    reports none";

/// What `frame-pace`'s figures hold, as its file's header says it.
const READINGS: &str = "the lateness is the first tick's start against the deadline, split \
    into the timer's wake (the deadline to `Shown::frame`'s call) and the engine's start (the \
    call to the first tick), and read at its P99, the count over the criterion a figure beside \
    it; the frame before a late one is classed by what it deferred, or as `joined_at_limit` \
    where its call returned at or after this frame's deadline less `JOIN_MARGIN`, its join \
    having waited to its limit, or as `joined` where it returned sooner; reading 1 counts the \
    submits that began during a present's driver call by the two spans' stamps, a submit that \
    began before a call and ran into it being its own cost, and reads them against the driver \
    call on a shared queue and, on two queues, by their P99's excess over the P99 of the \
    submits begun outside one, a defect past the latter's P50-to-P99 spread; a missing \
    `join_margin_ns` or `shed_depth` is written as unread; a present call's \
    parts are its waits (for its last read, the resize and, where the present side holds \
    its bound of four encoders, the oldest one's read; none waits for the present's own \
    submit), the acquire, the record (the encoder's reset or creation and \
    the blit's recording), the driver's call (`Swapchain::present`: the wait for the image's \
    last-present fence, then the submit and the present under the queue's lock) and the rest; \
    `waiting` counts presents displayed and not yet reported as well, and `undisplayed` counts \
    those not yet displayed by their own display times; a display report earlier than its \
    present's return is dropped and counted, and a present with no display report kept, the \
    last calls' among them and those whose report was dropped, counted as missing; the latch's median age at the display depends \
    on the latches' phase against the refresh, which `latch_phase` gives; the grid test is \
    D162's, the reported refresh refined by the floor run's fit to five parts in 10,000 at \
    most, beside the period the free fit lands on";

/// What `frame-pace`'s runs of the client binary share, and what each is given and judged by.
struct PaceClient<'a> {
    /// The device `--adapter` chose, where it names one.
    chosen: Option<&'a Chosen>,
    shaders: &'a Path,
    /// The driver's directory: the pipeline cache, and each run's stamps.
    dir: &'a Path,
}

impl PaceClient<'_> {
    /// The arguments of the run `label`, paced for `seconds` at `scale`, minimised or not, on
    /// the Vulkan backend: the adapter `--adapter` names where it names one, and the stamps to
    /// `<label>.stamps`.
    fn args(&self, label: &str, seconds: u32, scale: Option<u32>, minimised: bool) -> Vec<String> {
        let cache = self.dir.join("pipeline-cache.bin");
        let asked = self.chosen.map(|chosen| chosen.asked.as_str());
        let mut args = client_args(self.shaders, &cache, ClientBackend::Vulkan, asked);
        args.extend(["--seconds".to_owned(), seconds.to_string()]);
        if let Some(scale) = scale {
            args.extend(["--time-scale".to_owned(), scale.to_string()]);
        }
        if minimised {
            args.push("--minimised".to_owned());
        }
        let stamps = self.dir.join(format!("{label}.stamps"));
        args.extend(["--stamps".to_owned(), stamps.to_string_lossy().into_owned()]);
        args
    }

    /// The stamps of the run `label` that `ended`, whose log is `output`, read from
    /// `<label>.stamps` once it is judged: it fails where it is not the adapter's
    /// ([`adapter_refusal`]), so that no file is written of it, and where it ended with a
    /// failure, whatever stamps it left.
    fn stamps(
        &self,
        label: &str,
        ended: &vulkan::Ended,
        output: &str,
    ) -> Result<pace::Stamps, String> {
        if let Some(refusal) = self.chosen.and_then(|chosen| adapter_refusal(ended, chosen)) {
            return Err(format!(
                "the {label} run is refused, and no file is written: {}:\n{output}",
                refusal.why
            ));
        }
        if !ended.succeeded {
            return Err(format!("the {label} run ended with {}:\n{output}", ended.status));
        }
        pace::Stamps::parse(&read_file(&self.dir.join(format!("{label}.stamps")))?)
    }
}

/// One run of the client binary for `frame-pace`.
struct PaceRun<'a> {
    binary: &'a Path,
    device: &'a OnDevice,
    machine: &'a Machine,
    client: PaceClient<'a>,
}

impl PaceRun<'_> {
    /// Runs the binary paced for `seconds` at `scale`, minimised or not, on the adapter asked
    /// where one is, its stamps written to `<label>.stamps`; returns them, the command as the
    /// header shows it and the run's output, with the load before and after. A run whose
    /// device is not the adapter asked fails ([`PaceClient::stamps`]).
    fn run(
        &self,
        root: &Path,
        label: &str,
        seconds: u32,
        scale: Option<u32>,
        minimised: bool,
    ) -> Result<(pace::Stamps, String, String), String> {
        let args = self.client.args(label, seconds, scale, minimised);
        let dir = self.client.dir;
        let mut command = Command::new(self.binary);
        self.device.run.apply(&mut command).args(&args).current_dir(dir).stdin(Stdio::null());
        pass_workers(&mut command, self.machine);
        eprintln!("measure: frame-pace's {label} run, {seconds} s");
        let before = uptime();
        let ended =
            vulkan::run_bounded(&mut command, Duration::from_secs(seconds.into()) + PACE_GRACE)
                .map_err(|e| format!("cannot run {}: {e}", self.binary.display()))?;
        let after = uptime();
        let shown: Vec<String> = args.iter().map(|arg| shown_path(root, Path::new(arg))).collect();
        let ran = shell_line(&[], &format!("target/release/{CLIENT}"), &shown);
        let output = format!(
            "{label}: `{ran}`, load {before} before, {after} after\n{}",
            vulkan::output(CLIENT, &ended)
        );
        let stamps = self.client.stamps(label, &ended, &output)?;
        Ok((stamps, ran, output))
    }
}

fn run_frame_pace(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    out: &Path,
    devices: &mut Devices,
) -> Result<Vec<PathBuf>, String> {
    let shaders = devices.shaders(workspace)?;
    let args: Vec<String> = ["build", "--locked", "--release", "-p", CLIENT, "--bin", CLIENT]
        .map(str::to_owned)
        .to_vec();
    build(workspace, &args)?;
    let binary = workspace
        .target_dir
        .join("release")
        .join(format!("{CLIENT}{}", std::env::consts::EXE_SUFFIX));
    let rate = display_rate(&workspace.root);
    let mode_period = rate.hz.map(|hz| 1e9 / hz);
    let (real_seconds, floor_seconds) = PACE_SECONDS[usize::from(options.short)];
    let lateness = if cfg!(windows) {
        Some(1_000_000)
    } else if cfg!(target_os = "macos") {
        Some(50_000)
    } else {
        None
    };
    let mut written = Vec::new();
    for driver in options.drivers() {
        let device = devices.get(workspace, options, driver)?;
        let dir = workspace.target_dir.join("measure").join("frame-pace").join(driver.name());
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let runner = PaceRun {
            binary: &binary,
            device,
            machine,
            client: PaceClient {
                chosen: held(options.adapter.as_deref(), device.chosen.as_ref())?,
                shaders: &shaders,
                dir: &dir,
            },
        };
        let mut output = String::new();
        let mut found = vec![("display.rate".to_owned(), rate.source.clone())];
        let sampler = Sampler::start();
        let (real, ran, said) = runner.run(&workspace.root, "real", real_seconds, None, false)?;
        output.push_str(&said);
        // The floor, where the swapchain reports display times and the display mode's rate
        // is read, from that rate; once more from the floor's own fit where it swept fewer
        // than twice.
        let mut floor = None;
        let mut runs = vec![format!("the real-time run of {real_seconds} s")];
        match pace::floor_period(mode_period, real.reports_display_times()) {
            Ok(period) => {
                let tick = real.tick_period().ok_or("the stamps name no tick period")?;
                let scale = pace::floor_scale(1e9 / period, tick);
                found.push(("floor.scale_thousandths".to_owned(), scale.to_string()));
                let (stamps, _, said) =
                    runner.run(&workspace.root, "floor", floor_seconds, Some(scale), false)?;
                output.push_str(&said);
                runs.push(format!("the floor run of {floor_seconds} s at {scale} thousandths"));
                let first = pace::floor_figures("floor", &stamps, period);
                found.extend(first.figures);
                floor = first.ages;
                if first.ages.is_none()
                    && let Some(fitted) = first.period
                {
                    // A scale equal to the first run's is run again all the same: the
                    // thousandths are the finest step the flag takes.
                    let again = pace::floor_scale(1e9 / fitted, tick);
                    found.push(("floor_again.scale_thousandths".to_owned(), again.to_string()));
                    let (stamps, _, said) = runner.run(
                        &workspace.root,
                        "floor_again",
                        floor_seconds,
                        Some(again),
                        false,
                    )?;
                    output.push_str(&said);
                    runs.push(format!(
                        "the floor run made again, `floor_again`, of {floor_seconds} s at {again} \
                         thousandths, from the floor run's fitted refresh"
                    ));
                    let again = pace::floor_figures("floor_again", &stamps, period);
                    found.extend(again.figures);
                    floor = again.ages;
                }
            }
            Err(none) => found.push(("floor".to_owned(), none)),
        }
        if !real.reports_display_times() {
            found.push(("display_times.why".to_owned(), NO_DISPLAY_TIMES.to_owned()));
        }
        let refresh = mode_period;
        let against = pace::Against { lateness, floor, refresh };
        found.extend(pace::figures("real", &real, against));
        if cfg!(windows) {
            let (minimised, _, said) =
                runner.run(&workspace.root, "minimised", real_seconds, None, true)?;
            output.push_str(&said);
            found.extend(pace::figures(
                "minimised",
                &minimised,
                pace::Against { floor: None, ..against },
            ));
        }
        let load = sampler.stop();
        let mut header =
            header(options, machine, m, "release", default_workers(machine), ran, load);
        header.variant = Some(driver.name());
        header.notes.extend(device_notes(&device.setting, client_adapter(&output).as_deref()));
        for (name, value) in &mut header.notes {
            if name == "Presentation" {
                *value = format!(
                    "a window, the present thread drawing each frame's offscreen target to the \
                     swapchain's image, no validator on; the display's rate {}; whether the \
                     window was occluded is not read, `lactose-platform` forwarding none of \
                     winit's `WindowEvent::Occluded`, and whether another client was drawing is \
                     not read; the display held awake by the caller",
                    rate.source
                );
            }
        }
        if cfg!(windows) {
            runs.push("the minimised run".to_owned());
        }
        header.notes.push((
            "Runs".to_owned(),
            format!(
                "{}, each run's command and load in the output below; every figure is the \
                 binary's own stamps, taken while a run asks for them, each stamp one lock",
                runs.join(", ")
            ),
        ));
        header.notes.push(("Readings".to_owned(), READINGS.to_owned()));
        written.extend(write(out, &header, &found, &output)?);
    }
    Ok(written)
}

/// A file's text.
fn read_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The replays a run of `spike-net` makes: every one, or a short run's.
fn replays(short: bool) -> impl Iterator<Item = Replay> {
    REPLAYS.into_iter().filter(move |replay| replay.short || !short)
}

/// The netcode spike's replays, one `cargo nextest run` each so that each replay's rollback
/// times are its own, into one pair of files: each replay's report under its scene and
/// clock, and its seconds, `<scene>.<clock>.wall_s`, from the test's first line of output
/// to its report. The first replay that fails fails the measurement.
fn run_spike_replays(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    out: &Path,
) -> Result<Vec<PathBuf>, String> {
    // Every replay is a test of one target.
    build(workspace, &no_run(&nextest_args(REPLAYS[0].run(), TARGET)))?;
    let sampler = Sampler::start();
    let (mut found, mut output, mut ran) = (Vec::new(), String::new(), Vec::new());
    let mut reported = std::collections::BTreeSet::new();
    let mut most_held = (0, String::new());
    for replay in replays(options.short) {
        let mut command = Command::new(&workspace.cargo);
        command.args(nextest_args(replay.run(), TARGET)).current_dir(&workspace.root);
        // The replays read neither; a caller's must not reach them unrecorded.
        command.env_remove(SHORT_VAR).env_remove(WORKERS_VAR);
        // From the test's first line to its report: the build, whose output is not on
        // standard output, is not the replay's.
        let (mut first, mut last) = (None, Duration::ZERO);
        let text = capture(&mut command, |line, at| {
            first.get_or_insert(at);
            if line.trim_start().starts_with('{') {
                last = at;
            }
        })
        .map_err(|e| format!("{}: {e}", replay.test))?;
        let seconds = last.saturating_sub(first.unwrap_or_default()).as_secs_f64();
        let (prefix, figures) =
            replay_figures(&text).map_err(|e| format!("{}: {e}", replay.test))?;
        if !reported.insert(prefix.clone()) {
            return Err(format!("{}: a second report of `{prefix}`", replay.test));
        }
        let held = check_replay(&prefix, &figures).map_err(|e| format!("{}: {e}", replay.test))?;
        if held >= most_held.0 {
            most_held = (held, prefix.clone());
        }
        found.extend(figures);
        found.push((format!("{prefix}.wall_s"), format!("{seconds:.1}")));
        output.push_str(&text);
        ran.push(format!("`{}`", replay.test));
    }
    let load = sampler.stop();
    let args = nextest_args(test("lactose-app", SPIKE_FILE, "<replay>"), TARGET);
    let workers = format!("{SPIKE_WORKERS}, the spike's");
    let mut header =
        header(options, machine, m, "release", workers, shell_line(&[], "cargo", &args), load);
    header
        .notes
        .push(("Replays".to_owned(), format!("{}, one at a time, in this order", ran.join(", "))));
    // Written only once every replay has passed `check_replay`.
    header.notes.push((
        "Server's regions".to_owned(),
        "every replay's `server_frozen_ticks` is 0: the server held every loaded region \
         `Simulated` on every frame from the load to the end, so no correction is a \
         server-`Frozen` region's (architecture section 9.4); the measurement fails otherwise"
            .to_owned(),
    ));
    header.notes.push((
        "Prediction bound".to_owned(),
        format!(
            "at most {PREDICTION_BOUND} fixed colliders and proxies together in a prediction world \
             (plan decision 5.5); every replay's `prediction_fixed_and_proxies`, the most its \
             prediction world held after a client frame, is within it, the largest {} \
             (`{}`); the measurement fails otherwise",
            most_held.0, most_held.1
        ),
    ));
    if options.short {
        header.notes.push((
            "Short run".to_owned(),
            "the dynamic capsule on each clock, the cheapest pair; a replay is ten minutes of \
             ticks either way"
                .to_owned(),
        ));
    }
    write(out, &header, &found, &output)
}

/// The WHISK benchmark's own pair, written into a directory under the target directory and
/// moved into `out`, the summary prefaced with this command's rows (the command, the
/// profile, the operating system and the load); a short run's carry `-short` and say so at
/// the top of the summary.
fn run_task_bench(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    out: &Path,
) -> Result<Vec<PathBuf>, String> {
    let scratch = workspace.target_dir.join("measure").join("whisk");
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(&scratch).map_err(|e| format!("{}: {e}", scratch.display()))?;
    let args: Vec<String> = ["bench", "--locked", "-p", "lactose-task", "--bench", "whisk"]
        .iter()
        .map(|arg| (*arg).to_owned())
        .collect();
    let mut env = vec![("WHISK_BENCH_MACHINE", machine.name.clone())];
    if options.short {
        env.push(("WHISK_BENCH_RUNS", "100".to_owned()));
    }
    let mut command = Command::new(&workspace.cargo);
    command
        .args(&args)
        .current_dir(&workspace.root)
        .env("WHISK_BENCH_OUT", &scratch)
        // A short run sets the runs; a full one makes sure the caller's do not leak in.
        .env_remove("WHISK_BENCH_RUNS")
        .envs(env.iter().map(|(name, value)| (name, value)));
    build(workspace, &no_run(&args))?;
    let sampler = Sampler::start();
    let output = capture(&mut command, |_, _| {});
    let load = sampler.stop();
    output?;
    let (load_name, load) = load_text(&load);
    let mut preface = String::new();
    if options.short {
        preface.push_str(
            "> A short run (`WHISK_BENCH_RUNS=100`): its repetitions were cut so that the \
             command is known to finish; its numbers mean nothing.\n\n",
        );
    }
    let ran = shell_line(&env, "cargo", &args);
    let _ = writeln!(preface, "| | |\n|---|---|");
    let _ = writeln!(
        preface,
        "| Command | `{}`, which ran `{ran}`, its files written under the target directory and \
         moved here |",
        options.command()
    );
    let _ = writeln!(preface, "| Profile | bench |");
    let _ = writeln!(preface, "| OS | {} ({}) |", machine.os, std::env::consts::ARCH);
    let _ = writeln!(preface, "| {load_name} | {load} |\n");
    let mut moved = Vec::new();
    let entries = fs::read_dir(&scratch).map_err(|e| format!("{}: {e}", scratch.display()))?;
    for entry in entries {
        let from = entry.map_err(|e| e.to_string())?.path();
        let (Some(stem), Some(extension)) = (from.file_stem(), from.extension()) else { continue };
        let (stem, extension) = (stem.to_string_lossy(), extension.to_string_lossy());
        let suffix = if options.short { "-short" } else { "" };
        let to = out.join(format!("{stem}{suffix}.{extension}"));
        let mut text = fs::read_to_string(&from).map_err(|e| format!("{}: {e}", from.display()))?;
        if extension == "md" {
            text = format!("{preface}{text}");
        }
        fs::write(&to, machine.cut.text(&text)).map_err(|e| format!("{}: {e}", to.display()))?;
        moved.push(to);
    }
    if moved.is_empty() {
        return Err("the benchmark wrote no file".to_owned());
    }
    moved.sort();
    Ok(moved)
}

fn headless_args(ticks: &str, target_dir: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = vec!["run".into(), "--locked".into()];
    if let Some(dir) = target_dir {
        args.push("--target-dir".into());
        args.push(dir.to_owned());
    }
    args.extend(["-p", "lactose-app-headless", "--", ticks].iter().map(|arg| (*arg).to_owned()));
    args
}

fn run_headless(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    out: &Path,
) -> Result<Vec<PathBuf>, String> {
    let args = headless_args("120", None);
    // `cargo run` has no `--no-run`: `cargo build` with its options builds the binary.
    let until = args.iter().position(|arg| arg == "--").unwrap_or(args.len());
    build(workspace, &[&["build".to_owned()], &args[1..until]].concat())?;
    let mut command = Command::new(&workspace.cargo);
    command.args(&args).current_dir(&workspace.root);
    let sampler = Sampler::start();
    let output = capture(&mut command, |_, _| {});
    let load = sampler.stop();
    let output = output?;
    let report =
        output.lines().find_map(headless_report).ok_or("the binary printed no report line")?;
    let found = vec![
        ("ticks".to_owned(), report.ticks.to_string()),
        ("frames".to_owned(), report.frames.to_string()),
        ("behind".to_owned(), report.behind.to_string()),
        ("hash".to_owned(), report.hash),
    ];
    let ran = shell_line(&[], "cargo", &args);
    let header = header(options, machine, m, "dev", default_workers(machine), ran, load);
    write(out, &header, &found, &output)
}

/// The detached worktree of the edit-to-playing loop: registered under the target
/// directory, removed again however the loop ends, so the developer's tree is never
/// touched and no registration outlives a run that ends normally. Only this worktree is
/// ever removed; the repository's other registrations are not this command's.
struct Copy {
    root: PathBuf,
    tree: PathBuf,
}

impl Copy {
    fn git(&self, args: &[&str]) -> Result<(), String> {
        let status = Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .args(args)
            .stdout(Stdio::null())
            .status()
            .map_err(|e| format!("cannot run git: {e}"))?;
        if status.success() { Ok(()) } else { Err(format!("`git {}` failed", args.join(" "))) }
    }

    fn add(root: &Path, tree: PathBuf) -> Result<Self, String> {
        let copy = Self { root: root.to_owned(), tree };
        // What a killed run left behind.
        copy.remove();
        let path = copy.tree.to_string_lossy().into_owned();
        copy.git(&["worktree", "add", "--detach", &path, "HEAD"])?;
        Ok(copy)
    }

    /// Removes this worktree's registration, which fails harmlessly when there is none, then
    /// its directory. Forced twice, so that a registration a kill left locked mid-`add`
    /// ("initializing") goes too; quiet, since on a first run there is nothing to remove.
    fn remove(&self) {
        let _ = Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .args(["worktree", "remove", "--force", "--force"])
            .arg(&self.tree)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = fs::remove_dir_all(&self.tree);
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        self.remove();
    }
}

/// The bytes of every file under `dir`.
fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else { return 0 };
    entries
        .filter_map(Result::ok)
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => dir_size(&entry.path()),
            Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

fn run_edit_to_playing(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    out: &Path,
) -> Result<Vec<PathBuf>, String> {
    let dir = workspace.target_dir.join(COPY_DIR);
    let copy = Copy::add(&workspace.root, dir.join("tree"))?;
    // Relative to the copy, so that no file names a path of this machine.
    let args = headless_args("1", Some("../target"));
    // Builds and runs the binary in the copy; with the time the edit was saved, returns the
    // time from then to the report line.
    let run = |saved: Option<Instant>| -> Result<Option<Duration>, String> {
        let mut command = Command::new(&workspace.cargo);
        command.args(&args).current_dir(&copy.tree);
        let mut reported = None;
        capture(&mut command, |line, _| {
            if reported.is_none() && headless_report(line).is_some() {
                reported = saved.map(|saved| saved.elapsed());
            }
        })?;
        if saved.is_some() && reported.is_none() {
            return Err("the binary printed no report line".to_owned());
        }
        Ok(reported)
    };
    let sampler = Sampler::start();
    let mut found = Vec::new();
    let mut medians = Vec::new();
    let mut outcome = Ok(());
    'sites: for site in &SITES {
        let file = copy.tree.join(site.file);
        let original = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        eprintln!("measure: edit-to-playing: the warm build before {}", site.name);
        if let Err(error) = run(None) {
            outcome = Err(error);
            break;
        }
        let mut seconds = Vec::new();
        for n in 1..=EDITS_PER_SITE {
            let text = edited(&original, site, n)?;
            fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
            match run(Some(Instant::now())) {
                Ok(Some(at)) => seconds.push(at.as_secs_f64()),
                Ok(None) => unreachable!("a timed run reports or fails"),
                Err(error) => {
                    outcome = Err(error);
                    break 'sites;
                }
            }
        }
        // The next site's warm build starts from the tree as committed.
        fs::write(&file, &original).map_err(|e| format!("{}: {e}", file.display()))?;
        let runs: Vec<String> = seconds.iter().map(|s| format!("{s:.2}")).collect();
        found.push((format!("{}.runs_s", site.name), runs.join(", ")));
        found.push((format!("{}.median_s", site.name), format!("{:.2}", median(&seconds))));
        medians.push(median(&seconds));
    }
    let load = sampler.stop();
    drop(copy);
    outcome?;
    let slower = medians.iter().copied().fold(0.0, f64::max);
    found.push(("slower_median_s".to_owned(), format!("{slower:.2}")));
    let gib = dir_size(&dir.join("target")) as f64 / f64::from(1 << 30);
    found.push(("copy_target_gib".to_owned(), format!("{gib:.1}")));
    let ran = shell_line(&[], "cargo", &args);
    let mut header = header(options, machine, m, "dev", default_workers(machine), ran, load);
    // The copy is `HEAD` as committed, whatever the developer's tree holds.
    header.commit.clone_from(&machine.head);
    header.notes.push((
        "Local changes".to_owned(),
        "not measured: the loop runs on `HEAD` as committed".to_owned(),
    ));
    header.notes.push((
        "Loop".to_owned(),
        format!(
            "in a detached worktree of `HEAD` at `{COPY_DIR}/tree` under the target directory: \
             one warm build before each site, then {EDITS_PER_SITE} one-line edits there, each \
             timed from its save to the report line"
        ),
    ));
    for site in &SITES {
        header.notes.push((
            format!("Edit `{}`", site.name),
            format!("`{}`, after `{}`", site.file, site.anchor.trim()),
        ));
    }
    header.notes.push((
        "Copy".to_owned(),
        format!(
            "the worktree is removed after the run; its target directory, `{COPY_DIR}/target` \
             under the workspace's, {gib:.1} GiB, is kept for the next run's warm build"
        ),
    ));
    write(out, &header, &found, "")
}

/// `rhi-conformance`: the gate's Vulkan step, this binary's own `gpu --only vulkan`, once
/// under each of [`Options::drivers`] and again under GPU-assisted validation where the
/// driver takes it, each run's report read from the target directory and written out as
/// `rhi-conformance-<driver>[-gpu-assisted]-<machine>-<date>.md` ([`conformance_markdown`]).
/// A run whose gate fails still writes its file, and fails the measurement after the rest.
fn run_conformance(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    out: &Path,
    devices: &mut Devices,
) -> Result<Vec<PathBuf>, String> {
    let host = vulkan::Host::this()?;
    let file = workspace.root.join(vulkan::PIN_FILE);
    let pin = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let pin = vulkan::Pin::parse(&pin)?;
    let home = home();
    let sdk = vulkan::sdk_root(
        host,
        &pin,
        &workspace.target_dir,
        std::env::var_os("VULKAN_SDK"),
        home.map(PathBuf::into_os_string),
    );
    let cut = Cut { sdk: sdk.ok(), ..machine.cut.clone() };
    let gate = std::env::current_exe().map_err(|e| format!("this binary's path: {e}"))?;
    let (mut written, mut failed) = (Vec::new(), Vec::new());
    for driver in options.drivers() {
        if options.adapter.is_some() && driver != vulkan::Driver::System {
            return Err(format!(
                "`--adapter` names the device under `--driver system` alone, as `cargo xtask \
                 gpu` takes it, and this run is under {}",
                driver.name()
            ));
        }
        // The device's identity and the loader, `vulkaninfo`'s under the measured environment,
        // as a device file's header gives them.
        let device = devices.get(workspace, options, driver)?;
        let mut forms = vec![vulkan::Validators::Plain];
        if driver.takes_gpu_assisted() {
            forms.push(vulkan::Validators::GpuAssisted);
        }
        for validators in forms {
            let suffix = match validators {
                vulkan::Validators::Plain => "",
                vulkan::Validators::GpuAssisted => "-gpu-assisted",
            };
            let variant = format!("{}{suffix}", driver.name());
            let mut args = vec!["gpu", "--driver", driver.name(), "--only", "vulkan"];
            if !suffix.is_empty() {
                args.push("--gpu-assisted");
            }
            if let Some(adapter) = &options.adapter {
                args.extend(["--adapter", adapter]);
            }
            let args: Vec<String> = args.into_iter().map(str::to_owned).collect();
            let ran = shell_line(&[], "cargo xtask", &args);
            let stem =
                file_stem(&format!("{}-{variant}", m.name), &machine.name, &machine.date, false);
            let md = out.join(format!("{stem}.md"));
            // An earlier run's report would be read as this one's, and an earlier file of the
            // same day would stand beside a run that writes none.
            let report_file = workspace
                .target_dir
                .join("gpu")
                .join(format!("{}-vulkan{suffix}.txt", driver.name()));
            for stale in [&report_file, &md] {
                match fs::remove_file(stale) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        return Err(format!("{}: {e}", stale.display()));
                    }
                    _ => {}
                }
            }
            eprintln!("measure: rhi-conformance under {variant}: {ran}");
            let sampler = Sampler::start();
            let status = Command::new(&gate)
                .args(&args)
                .current_dir(&workspace.root)
                // Standard output stays the measurement's; the gate's goes to standard error.
                .stdout(std::io::stderr())
                .stdin(Stdio::null())
                .status();
            let load = sampler.stop();
            let status = status.map_err(|e| format!("cannot run `{}`: {e}", gate.display()))?;
            let report = fs::read_to_string(&report_file)
                .map_err(|e| format!("{}: {e}", report_file.display()))
                .and_then(|text| gate_report(&text));
            let report = match report {
                Ok(report) => report,
                Err(error) => {
                    failed.push(format!("under {variant} the gate ended with {status}: {error}"));
                    continue;
                }
            };
            let header = ConformanceHeader {
                variant: variant.clone(),
                machine: machine.name.clone(),
                date: machine.date.clone(),
                cpu: machine.cpu.clone(),
                os: machine.os.clone(),
                arch: std::env::consts::ARCH,
                commit: machine.commit.clone(),
                command: options.command(),
                ran,
                load,
                adapter: device.chosen.clone(),
                device: device_notes(&device.setting, reported_adapter(&report).as_deref())
                    .into_iter()
                    .filter(|(name, _)| DEVICE_ROWS.contains(&name.as_str()))
                    .map(|(name, value)| {
                        let named = "; the gate's `DeviceInfo` line names it";
                        (name, value.replace("; the test's `device.*` figures name it", named))
                    })
                    .collect(),
            };
            fs::write(&md, conformance_markdown(m, &header, &report, &cut))
                .map_err(|e| format!("{}: {e}", md.display()))?;
            if !status.success() {
                failed.push(format!(
                    "under {variant} the gate ended with {status}, {} case(s) failed; its file \
                     {} is written",
                    report.field("failed").unwrap_or("unreported"),
                    md.display()
                ));
            }
            written.push(md);
        }
    }
    if failed.is_empty() { Ok(written) } else { Err(failed.join("; ")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repository(path: &str) -> String {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        fs::read_to_string(root.join(path)).unwrap()
    }

    #[test]
    fn figures_are_the_measure_lines_in_order() {
        let output = "running 1 test\nmeasure: t1_us 1234.5\nT1 1234.5 µs\nmeasure: workers 1 and 4\n\
                      measure:unprefixed\nmeasure: hash 0x00ab\r\ntest ... ok\n";
        assert_eq!(
            figures(output).unwrap(),
            [
                ("t1_us".to_owned(), "1234.5".to_owned()),
                ("workers".to_owned(), "1 and 4".to_owned()),
                ("hash".to_owned(), "0x00ab".to_owned()),
            ]
        );
        assert_eq!(figures("running 1 test\ntest ... ok\n").unwrap(), []);
    }

    /// Review r1 of spike-net-file, M2: a retried test prints every attempt's figures, and
    /// the parse took both.
    #[test]
    fn a_figure_printed_twice_is_an_error() {
        let error = figures("measure: n 4\nmeasure: t1_us 1.5\nmeasure: n 4\n").unwrap_err();
        assert!(error.contains("`n` is printed twice"), "{error}");
        assert_eq!(figures("measure: n 4\nmeasure: n.w4 4\n").unwrap().len(), 2);
    }

    /// Review r1 of spike-net-file, M2: nextest retried a failed test under `NEXTEST_RETRIES`
    /// or a user's config, and the measurement read both attempts.
    #[test]
    fn a_measured_test_is_never_retried() {
        for run in [PROBE, REPLAYS[0].run()].into_iter().chain(MEASUREMENTS.iter().map(|m| m.run)) {
            if let Some((_, _, test)) = run.ignored_test() {
                let args = nextest_args(run, run.target());
                let at = args.iter().position(|arg| arg == "--retries").unwrap();
                assert_eq!(args[at + 1], "0", "{test}");
            }
        }
    }

    /// A test is selected in its package's one test binary by its path there (D150).
    #[test]
    fn a_measured_test_is_named_by_its_path_in_the_integration_target() {
        let args = nextest_args(PROBE, TARGET);
        let at = args.iter().position(|arg| arg == "--test").unwrap();
        assert_eq!(args[at + 1], "integration");
        assert_eq!(args.last().unwrap(), "test(=cost::the_topology_the_executor_detects)");
        let args = nextest_args(
            MEASUREMENTS.iter().find(|m| m.name == "composed-tick").unwrap().run,
            TARGET,
        );
        assert_eq!(args.last().unwrap(), "test(=cost::composed::cost_of_the_composed_tick)");
    }

    /// A target `[test_targets]` keeps separate has its tests in its root, so their paths name
    /// no module.
    #[test]
    fn a_measured_test_in_a_separate_target_is_named_in_its_root() {
        let args =
            nextest_args(test("lactose-asset", "crates/asset/tests/memory.rs", "a"), "memory");
        let at = args.iter().position(|arg| arg == "--test").unwrap();
        assert_eq!(args[at + 1], "memory");
        assert_eq!(args.last().unwrap(), "test(=a)");
        let run = find("server-regions").unwrap().run;
        let args = nextest_args(run, run.target());
        let at = args.iter().position(|arg| arg == "--test").unwrap();
        assert_eq!(args[at + 1], "server_regions");
        assert_eq!(args.last().unwrap(), "test(=cost_of_a_servers_regions)");
    }

    /// Review r1 of spike-net-file, M1: serde_json's default float parse is not correctly
    /// rounded, and some figures were 1 ULP from the printed report.
    #[test]
    fn a_replay_s_floats_are_the_printed_values_bit_for_bit() {
        let printed = "1.9990871056907666e-2";
        let output = REPLAY_OUTPUT.replace("1.99995710109393e-2", printed);
        let (prefix, figures) = replay_figures(&output).unwrap();
        let name = format!("{prefix}.absorbed.angular");
        let value = &figures.iter().find(|(n, _)| *n == name).unwrap().1;
        let expected = printed.parse::<f64>().unwrap();
        assert_eq!(value.parse::<f64>().unwrap().to_bits(), expected.to_bits(), "{value}");
        assert_eq!(json_value(value), serde_json::json!(expected));
    }

    /// Review r1 of spike-net-file, S1: the header said the server's region was `Simulated`
    /// whatever the replay did. A replay that held it otherwise, or a prediction world over
    /// the bound, fails the measurement and names its count.
    #[test]
    fn a_replay_outside_a_simulated_region_or_over_the_bound_fails() {
        let (prefix, figures) = replay_figures(REPLAY_OUTPUT).unwrap();
        let with = |key: &str, value: &str| {
            let name = format!("{prefix}.{key}");
            let mut changed = figures.clone();
            changed.iter_mut().find(|(n, _)| *n == name).unwrap().1 = value.to_owned();
            changed
        };
        let frozen = check_replay(&prefix, &with("server_frozen_ticks", "36000")).unwrap_err();
        assert!(frozen.contains("36000 server frames") && frozen.contains(&prefix), "{frozen}");
        assert_eq!(check_replay(&prefix, &with("prediction_fixed_and_proxies", "64")), Ok(64));
        let over = check_replay(&prefix, &with("prediction_fixed_and_proxies", "65")).unwrap_err();
        assert!(over.contains("held 65") && over.contains(&prefix), "{over}");
        for key in ["server_frozen_ticks", "prediction_fixed_and_proxies"] {
            let missing: Vec<_> =
                figures.iter().filter(|(n, _)| !n.ends_with(key)).cloned().collect();
            let error = check_replay(&prefix, &missing).unwrap_err();
            assert!(error.contains(key), "{error}");
            let error = check_replay(&prefix, &with(key, "-1")).unwrap_err();
            assert!(error.contains(key), "{error}");
        }
    }

    /// Review r1, M1: a figure line that does not read was dropped, and the file written
    /// without it.
    #[test]
    fn a_figure_line_that_does_not_read_is_an_error() {
        for line in ["measure: t1_us", "measure: t1_us   ", "measure:  1.5", "measure: "] {
            let output = format!("measure: n 4\n{line}\n");
            let error = figures(&output).unwrap_err();
            assert!(
                error.contains(line.trim_start_matches(FIGURE_PREFIX).trim_end()),
                "{line}: {error}"
            );
        }
    }

    #[test]
    fn a_figure_is_a_number_in_the_json_where_it_reads_as_one() {
        assert_eq!(json_value("100064"), serde_json::json!(100_064));
        assert_eq!(json_value("28043.3"), serde_json::json!(28_043.3));
        assert_eq!(json_value("0x00ab"), serde_json::json!("0x00ab"));
        assert_eq!(json_value("1 and 4"), serde_json::json!("1 and 4"));
        assert_eq!(json_value("NaN"), serde_json::json!("NaN"));
        assert_eq!(json_value("[0,3,95]"), serde_json::json!([0, 3, 95]));
        assert_eq!(json_value("true"), serde_json::json!(true));
        assert_eq!(json_value("null"), serde_json::Value::Null);
        assert_eq!(json_value("-0.0"), serde_json::json!(-0.0));
        assert_eq!(json_value("[0, 3"), serde_json::json!("[0, 3"));
        assert_eq!(json_value("\"quoted\""), serde_json::json!("\"quoted\""));
    }

    /// One replay's output as nextest passes it through, its report line as the spike's
    /// `report` prints it, shortened.
    const REPLAY_OUTPUT: &str = "\nrunning 1 test\n\
        {\"scene\":\"fifty thrown bodies\",\"clock_script\":true,\"ticks\":36000,\"prefix_equal\":true,\
        \"corrections_per_minute\":{\"mismatch\":772.60,\"substituted\":17.90,\"repaired\":3.00},\
        \"absorbed\":{\"fields\":1235914,\"translation\":1.998241455073213e-3,\"angular\":1.99995710109393e-2},\
        \"rollback_us_per_tick\":{\"median\":550.9,\"worst\":16981.9,\"rollbacks\":7935},\
        \"departure_tick\":null,\"mismatches_per_cycle\":[3, 49, 5],\
        \"yaw_error_rad_per_tick\":{\"mean\":-0e0,\"worst\":0e0},\
        \"server_frozen_ticks\":0,\"prediction_fixed_and_proxies\":12}\n\
        test ten_minutes_of_fifty_thrown_bodies_with_the_clock_script ... ok\n\n\
        test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 23 filtered out\n";

    #[test]
    fn a_replay_s_figures_are_its_report_under_its_scene_and_clock() {
        let (prefix, figures) = replay_figures(REPLAY_OUTPUT).unwrap();
        assert_eq!(prefix, "fifty_thrown_bodies.clock_script");
        let get = |name: &str| {
            let name = format!("{prefix}.{name}");
            figures.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
        };
        assert_eq!(get("ticks"), Some("36000"));
        assert_eq!(get("prefix_equal"), Some("true"));
        assert_eq!(get("corrections_per_minute.mismatch"), Some("772.6"));
        assert_eq!(get("absorbed.translation"), Some("0.001998241455073213"));
        assert_eq!(get("rollback_us_per_tick.median"), Some("550.9"));
        assert_eq!(get("departure_tick"), Some("null"));
        assert_eq!(get("mismatches_per_cycle"), Some("[3,49,5]"));
        assert_eq!(get("yaw_error_rad_per_tick.mean"), Some("-0.0"));
        assert_eq!(get("scene"), None);
        assert_eq!(get("clock_script"), None);
        assert_eq!(figures.len(), 17);
        assert_eq!(check_replay(&prefix, &figures), Ok(12));
        assert!(figures.iter().all(|(name, _)| !name.contains(' ')), "{figures:?}");
        let header = Header { measurement: find("spike-net").unwrap(), ..sample_header() };
        let value: serde_json::Value = serde_json::from_str(&json(&header, &figures)).unwrap();
        let figure = |name: &str| &value["figures"][format!("{prefix}.{name}")];
        assert_eq!(figure("prefix_equal"), &serde_json::json!(true));
        assert_eq!(figure("departure_tick"), &serde_json::Value::Null);
        assert_eq!(figure("mismatches_per_cycle"), &serde_json::json!([3, 49, 5]));
        assert_eq!(figure("absorbed.angular"), &serde_json::json!(1.99995710109393e-2));
        assert_eq!(figure("rollback_us_per_tick.rollbacks"), &serde_json::json!(7935));

        let server = REPLAY_OUTPUT.replace("\"clock_script\":true", "\"clock_script\":false");
        assert_eq!(replay_figures(&server).unwrap().0, "fifty_thrown_bodies.server_clock");
    }

    /// bef3455: a line read from a child process may end in CRLF on Windows. The report reads
    /// the same from output with CRLF line endings, and from a last line that ends in CR.
    #[test]
    fn a_replay_s_report_reads_with_crlf_line_endings() {
        let crlf = REPLAY_OUTPUT.replace('\n', "\r\n");
        assert_eq!(replay_figures(&crlf).unwrap(), replay_figures(REPLAY_OUTPUT).unwrap());
        let last = format!("{}\r", REPLAY_OUTPUT.lines().nth(2).unwrap());
        assert_eq!(replay_figures(&last).unwrap(), replay_figures(REPLAY_OUTPUT).unwrap());
    }

    #[test]
    fn a_replay_prints_one_report_that_reads() {
        let report = REPLAY_OUTPUT.lines().find(|line| line.starts_with('{')).unwrap();
        let none = REPLAY_OUTPUT.replace(report, "");
        assert!(replay_figures(&none).unwrap_err().contains("0 lines"));
        let twice = format!("{REPLAY_OUTPUT}{report}\n");
        assert!(replay_figures(&twice).unwrap_err().contains("2 lines"));
        let cut = REPLAY_OUTPUT.replace(report, &report[..report.len() / 2]);
        assert!(replay_figures(&cut).unwrap_err().contains("not a JSON object"));
        let unnamed = REPLAY_OUTPUT.replace("\"scene\":\"fifty thrown bodies\",", "");
        assert!(replay_figures(&unnamed).unwrap_err().contains("names no `scene`"));
        let clockless = REPLAY_OUTPUT.replace("\"clock_script\":true", "\"clock_script\":1");
        assert!(replay_figures(&clockless).unwrap_err().contains("names no `scene`"));
    }

    /// The replays are the file's ten-minute tests but the claim on approach, in its order,
    /// and a short run keeps one scene on each clock.
    #[test]
    fn the_replays_are_the_spike_s_and_a_short_run_keeps_one_scene_on_each_clock() {
        let source = repository(SPIKE_FILE).replace("\r\n", "\n");
        let in_file: Vec<&str> = source
            .split("fn ")
            .skip(1)
            .filter_map(|rest| rest.split_once('(').map(|(name, _)| name))
            .filter(|name| name.starts_with("ten_minutes_of_"))
            .collect();
        let named: Vec<&str> = REPLAYS.iter().map(|replay| replay.test).collect();
        let mut expected = in_file.clone();
        expected.retain(|name| *name != "ten_minutes_of_a_claim_on_approach_on_the_server_clock");
        assert_eq!(named, expected, "every replay but the claim on approach");
        assert_eq!(in_file.len(), named.len() + 1);

        assert_eq!(replays(false).count(), REPLAYS.len());
        let short: Vec<&str> = replays(true).map(|replay| replay.test).collect();
        let on = |clock: &str| short.iter().filter(|name| name.ends_with(clock)).count();
        assert_eq!(short.len(), 2, "{short:?}");
        assert_eq!((on("_with_the_clock_script"), on("_on_the_server_clock")), (1, 1), "{short:?}");
        let scene = |name: &str| {
            name.trim_end_matches("_with_the_clock_script")
                .trim_end_matches("_on_the_server_clock")
                .to_owned()
        };
        assert_eq!(scene(short[0]), scene(short[1]), "one scene: {short:?}");
        assert!(Run::SpikeReplays.cut_by_short());

        let body = source.split("fn measure(").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert!(
            body.contains(&format!("let executor = executor({SPIKE_WORKERS});")),
            "the replays' workers"
        );
    }

    #[test]
    fn the_machine_slug_follows_the_task_benchmark() {
        assert_eq!(slug("Apple M1"), "apple-m1");
        assert_eq!(slug("Intel(R) Core(TM) i9-13900K"), "intel-r-core-tm-i9-13900k");
        assert_eq!(
            slug("  AMD Ryzen 9 7950X 16-Core Processor  "),
            "amd-ryzen-9-7950x-16-core-processor"
        );
    }

    #[test]
    fn the_date_is_utc_days_to_civil() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(951_782_400), "2000-02-29");
        assert_eq!(date(1_794_787_199), "2026-11-15");
        assert_eq!(date(1_794_787_200), "2026-11-16");
    }

    #[test]
    fn a_short_run_s_files_say_so_in_their_name() {
        assert_eq!(
            file_stem("tick-100k", "apple-m1", "2026-11-15", false),
            "tick-100k-apple-m1-2026-11-15"
        );
        assert_eq!(
            file_stem("tick-100k", "apple-m1", "2026-11-15", true),
            "tick-100k-apple-m1-2026-11-15-short"
        );
        assert!(find("server-regions").unwrap().run.cut_by_short());
    }

    /// A measurement run under each driver writes each driver's files apart, named and
    /// headed for it.
    #[test]
    fn a_run_under_each_driver_names_its_files_for_the_driver() {
        let header = Header { variant: Some("kosmickrisp"), short: false, ..sample_header() };
        assert_eq!(header_stem(&header), "tick-100k-kosmickrisp-apple-m1-2026-11-15");
        let text = markdown(&header, &[], "");
        assert!(text.starts_with("# tick-100k under kosmickrisp, apple-m1, 2026-11-15\n"));
        assert_eq!(header_stem(&sample_header()), "tick-100k-apple-m1-2026-11-15-short");
        let one = parse(&["gpu-cost", "--driver", "kosmickrisp"]).unwrap().drivers();
        assert_eq!(one, [vulkan::Driver::KosmicKrisp]);
    }

    /// On the Mac a measurement keeps both Vulkan drivers, whatever the gate runs under: a
    /// file for each, and one for Metal where the measurement runs there.
    #[test]
    fn a_measurement_with_no_driver_runs_under_both_of_the_macs() {
        use vulkan::Driver::{KosmicKrisp, MoltenVk, System};
        let host: &[vulkan::Driver] =
            if cfg!(target_os = "macos") { &[MoltenVk, KosmicKrisp] } else { &[System] };
        for name in ["gpu-cost", "rhi-conformance"] {
            assert_eq!(parse(&[name]).unwrap().drivers(), host, "{name}");
        }
        assert_eq!(
            parse(&["surface-dispatch"]).unwrap().backends(true),
            [Backend::Metal, Backend::Vulkan(MoltenVk), Backend::Vulkan(KosmicKrisp)]
        );
    }

    /// `gpu-cost`'s salted source: every pipeline's pair of entries named once, each folding
    /// the salt with its own number, and the salt given by the link module alone.
    #[test]
    fn the_salted_source_gives_each_pipeline_its_own_entries() {
        let source = salted_source(COST_PIPELINES);
        for at in 0..COST_PIPELINES {
            for entry in [format!("Varyings vs_{at:02}("), format!("Colour fs_{at:02}(")] {
                assert_eq!(source.matches(&entry).count(), 1, "{entry}");
            }
            assert_eq!(source.matches(&format!("(SALT + {at}u)")).count(), 2, "{at}");
        }
        assert_eq!(source.matches("[shader(").count(), 2 * COST_PIPELINES as usize);
        assert!(source.contains("extern static const uint SALT;"));
        assert!(salted_link(7).contains("export static const uint SALT = 7u;"));
        assert_ne!(salted_link(7), salted_link(8));
    }

    #[test]
    fn the_load_average_is_read_from_uptime_on_macos_and_linux() {
        let mac = " 5:41  up 7 days, 16:08, 2 users, load averages: 10.73 46.34 37.61";
        assert_eq!(load_average(mac).as_deref(), Some("10.73 46.34 37.61"));
        let linux = " 05:41:02 up 3 days,  1:02,  1 user,  load average: 0.52, 0.58, 0.59";
        assert_eq!(load_average(linux).as_deref(), Some("0.52, 0.58, 0.59"));
        assert_eq!(load_average("no such line"), None);
    }

    #[test]
    fn the_idle_share_is_the_mean_of_the_wmi_sampler_s_lines_but_the_first() {
        assert_eq!(idle_share("0\r\n90\r\n80\r\n", 3.0), Ok(85.0));
        assert_eq!(
            idle_share("\r\n100\r\n97\r\nGet-CimInstance : Access denied\r\n93\r\n", 4.0),
            Ok(95.0)
        );
        // Two lines: the first dropped, the second the share.
        assert_eq!(idle_share("0\r\n90\r\n", 2.5), Ok(90.0));
    }

    #[test]
    fn a_run_with_no_idle_share_says_why() {
        let one = "the run took 1.6 s, and the sampler printed only its first sample, which is \
                   dropped, in it";
        assert_eq!(idle_share("97\r\n", 1.64), Err(one.to_owned()));
        assert_eq!(idle_share("97", 1.64), Err(one.to_owned()));
        let none = "the run took 0.8 s, and the sampler printed no sample in it";
        assert_eq!(idle_share("", 0.8), Err(none.to_owned()));
        assert_eq!(idle_share("\r\n", 0.8), Err(none.to_owned()));
        // A sampler whose query fails every time prints no sample, however long the run.
        assert_eq!(
            idle_share("Get-CimInstance : Invalid class\r\nNaN\r\n", 60.0),
            Err("the run took 60.0 s, and the sampler printed no sample in it".to_owned())
        );
    }

    /// Review r2, m1: an empty override was unset here but an error to every cost test, and
    /// a value that is not a count reached them.
    #[test]
    fn the_workers_override_is_a_count_above_zero_or_unset() {
        use std::ffi::OsStr;
        assert_eq!(workers_override(None), Ok(None));
        assert_eq!(workers_override(Some(OsStr::new(""))), Ok(None));
        assert_eq!(workers_override(Some(OsStr::new("2"))), Ok(Some(2)));
        for value in ["0", "-1", "two", " 2", "2.5"] {
            let error = workers_override(Some(OsStr::new(value))).unwrap_err();
            assert!(error.starts_with(WORKERS_VAR), "{value}: {error}");
            assert!(error.contains(&format!("`{value}`")), "{value}: {error}");
        }
    }

    #[test]
    fn the_cpu_name_is_read_from_reg_query_s_output() {
        let output = "\r\nHKEY_LOCAL_MACHINE\\HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0\r\n\
                      \x20   ProcessorNameString    REG_SZ    AMD EPYC 7763 64-Core Processor\r\n\r\n";
        assert_eq!(
            registry_value(output, "ProcessorNameString").as_deref(),
            Some("AMD EPYC 7763 64-Core Processor")
        );
        assert_eq!(registry_value("ERROR: not found", "ProcessorNameString"), None);
    }

    /// The WHISK benchmark names its machine and reads the CPU name with copies of these
    /// functions, since a benchmark cannot depend on this tool and one without the test
    /// harness runs no test; this keeps the copies the same.
    #[test]
    fn the_benchmark_s_copies_of_the_naming_functions_are_the_same() {
        fn function<'a>(source: &'a str, name: &str) -> &'a str {
            let start = source.find(&format!("\nfn {name}(")).unwrap_or_else(|| panic!("{name}"));
            let end = start + source[start..].find("\n}\n").unwrap_or_else(|| panic!("{name}"));
            &source[start..end]
        }
        let measure = repository("tools/xtask/src/measure.rs").replace("\r\n", "\n");
        let bench = repository("crates/task/benches/whisk.rs").replace("\r\n", "\n");
        for name in ["registry_value", "slug"] {
            assert_eq!(function(&bench, name), function(&measure, name), "{name}");
        }
    }

    #[test]
    fn the_headless_report_line_is_read_whole() {
        let line = "120 ticks in 121 frames (0 behind), hash 0x3a5f00c1d2e3f405";
        assert_eq!(
            headless_report(line),
            Some(HeadlessReport {
                ticks: 120,
                frames: 121,
                behind: 0,
                hash: "0x3a5f00c1d2e3f405".to_owned()
            })
        );
        assert_eq!(headless_report("saved to slot"), None);
        assert_eq!(headless_report("1 ticks in 1 frames (0 behind), hash 12"), None);
    }

    /// The edits land in the files as they are now: each anchor occurs once, inside the
    /// function decision 5.9 names, and the edit adds one line.
    #[test]
    fn each_edit_s_anchor_occurs_once_in_its_file() {
        for site in &SITES {
            let source = repository(site.file);
            let first = edited(&source, site, 1).unwrap();
            let second = edited(&source, site, 2).unwrap();
            assert_eq!(first.lines().count(), source.lines().count() + 1, "{}", site.file);
            assert_ne!(first, second);
        }
        // As the tree is checked out: with CRLF line endings on a Windows runner.
        let body_of = |site: &Site, function: &str| {
            let source = repository(site.file).replace("\r\n", "\n");
            let body = source.split(function).nth(1).unwrap().split("\n}\n").next().unwrap();
            body.lines().any(|line| line == site.anchor)
        };
        assert!(body_of(&SITES[0], "fn count("), "the sketch system's body");
        assert!(body_of(&SITES[1], "pub fn start_executor("), "a lactose-app function's body");
        let twice = format!("{0}\n{0}\n", SITES[0].anchor);
        assert!(edited(&twice, &SITES[0], 1).unwrap_err().contains("2 lines"));
        let indented = format!("    {}\n", SITES[0].anchor);
        assert!(edited(&indented, &SITES[0], 1).unwrap_err().contains("0 lines"));
        assert!(edited(SITES[0].anchor, &SITES[0], 1).unwrap_err().contains("no ending"));
    }

    /// CI run 43654643980: the Windows runner checks the tree out with CRLF line endings,
    /// and an anchor that ended in "\n" was in neither file. Each site's edit of a CRLF copy
    /// of its file is the edit of the LF file with CRLF endings: one line more, every line
    /// still ended by CRLF.
    #[test]
    fn each_edit_keeps_a_crlf_file_s_line_endings() {
        for site in &SITES {
            let lf = repository(site.file).replace("\r\n", "\n");
            let crlf = lf.replace('\n', "\r\n");
            let first = edited(&crlf, site, 1).unwrap();
            let second = edited(&crlf, site, 2).unwrap();
            assert_eq!(first.lines().count(), crlf.lines().count() + 1, "{}", site.file);
            assert_eq!(first.matches('\n').count(), first.matches("\r\n").count(), "{}", site.file);
            assert_eq!(first.matches('\r').count(), first.matches("\r\n").count(), "{}", site.file);
            assert_ne!(first, second);
            assert_eq!(first, edited(&lf, site, 1).unwrap().replace('\n', "\r\n"), "{}", site.file);
            assert!(!edited(&lf, site, 1).unwrap().contains('\r'), "{}", site.file);
        }
    }

    /// Every test a measurement names is in its file, ignored, and every measurement is
    /// listed in the results README with its command.
    #[test]
    fn every_measurement_names_a_test_that_exists_and_is_listed() {
        let readme = repository("docs/results/README.md");
        let mut names = std::collections::BTreeSet::new();
        let replays = REPLAYS.map(|replay| Measurement {
            name: replay.test,
            what: "",
            threshold: "",
            run: replay.run(),
        });
        let worlds = memory::WORLDS.map(|world| Measurement {
            name: world.test,
            what: "",
            threshold: "",
            run: world.run(),
        });
        for m in MEASUREMENTS.iter().chain(&replays).chain(&worlds).chain([&Measurement {
            name: "probe",
            what: "",
            threshold: "",
            run: PROBE,
        }]) {
            assert!(names.insert(m.name), "{} is named twice", m.name);
            if let Some((_, file, test)) = m.run.ignored_test() {
                let source = repository(file);
                let name = test.rsplit("::").next().unwrap();
                let at = source
                    .find(&format!("fn {name}("))
                    .unwrap_or_else(|| panic!("{test} in {file}"));
                let before = &source[..at];
                let attributes = &before[before.rfind("#[test]").unwrap()..];
                assert!(attributes.contains("#[ignore"), "{test} is ignored");
            }
            let part = replays.iter().chain(&worlds).any(|part| part.name == m.name);
            if m.name != "probe" && !part {
                assert!(readme.contains(&format!("`{}`", m.name)), "{} in the README", m.name);
            }
        }
    }

    /// The client binary's `Outcome` line, as `frame-impl`'s run on the M1 printed it.
    const OUTCOME: &str = "Outcome { packs: 0, frames: 600, drew: 571, held: 0, shed: 2, \
                           dropped: 27, busy: 0, counts: Some(Counts { drawn: 1044, clear: \
                           195304, margin: 260 }), surely: Some([140, 151, 149, 150, 152, 151, \
                           151]), messages: 0 }";

    #[test]
    fn the_outcome_line_gives_each_count_and_the_comparison() {
        let found = outcome_figures(OUTCOME).unwrap();
        let get = |name: &str| found.iter().find(|(n, _)| n == name).unwrap().1.as_str();
        assert_eq!(get("frames"), "600");
        assert_eq!(get("drew"), "571");
        assert_eq!(get("held"), "0");
        assert_eq!(get("shed"), "2");
        assert_eq!(get("dropped"), "27");
        assert_eq!(get("messages"), "0");
        assert_eq!(get("counts.drawn"), "1044");
        assert_eq!(get("counts.clear"), "195304");
        assert_eq!(get("counts.margin"), "260");
        assert_eq!(get("surely"), "140, 151, 149, 150, 152, 151, 151");
        let paced = OUTCOME
            .replace("Some(Counts { drawn: 1044, clear: 195304, margin: 260 })", "None")
            .replace("Some([140, 151, 149, 150, 152, 151, 151])", "None");
        let found = outcome_figures(&paced).unwrap();
        assert!(found.contains(&("counts".to_owned(), "none".to_owned())));
        assert!(found.contains(&("surely".to_owned(), "none".to_owned())));
        assert!(outcome_figures("Outcome { frames: 600 }").is_none(), "a field missing");
        assert!(outcome_figures(&OUTCOME.replace("drew: 571", "drew: many")).is_none());
        assert!(outcome_figures("a line of the log").is_none());
    }

    #[test]
    fn the_run_fails_without_a_comparison_a_slot_unseen_or_a_warning() {
        let log = "2026-11-25T03:00:00.000000Z  INFO lactose_app_client: started";
        assert!(triangle_failures(&format!("{log}\n{OUTCOME}\n")).is_empty());
        assert_eq!(triangle_failures(log), ["the binary printed no `Outcome` line"]);
        let unseen = OUTCOME.replace("[140, 151", "[0, 151");
        let failures = triangle_failures(&unseen);
        assert!(failures[0].starts_with("a slot has no pixel surely its colour"), "{failures:?}");
        let uncompared =
            OUTCOME.replace("Some(Counts { drawn: 1044, clear: 195304, margin: 260 })", "None");
        assert_eq!(
            triangle_failures(&uncompared),
            ["the last frame was not compared with the reference"]
        );
        for level in ["WARN", "ERROR"] {
            let loud = format!("2026-11-25T03:00:00.000000Z  {level} lactose_app: late\n{OUTCOME}");
            assert_eq!(
                triangle_failures(&loud),
                ["1 line(s) of the binary's log at warn or above"],
                "{level}"
            );
        }
        // A word in a message is not a level.
        assert!(triangle_failures(&format!("the WARN word\n{OUTCOME}")).is_empty());
    }

    /// The run's frames are held to those asked for, however few of them were presented.
    #[test]
    fn the_run_fails_for_fewer_frames_than_it_was_asked_for() {
        let of = |ran: u64, drew: u64, dropped: u64| {
            let ran = OUTCOME.replace("frames: 600", &format!("frames: {ran}"));
            ran.replace("drew: 571", &format!("drew: {drew}"))
                .replace("dropped: 27", &format!("dropped: {dropped}"))
        };
        assert_eq!(
            triangle_failures(&of(599, 599, 0)),
            ["599 frames ran, where 600 were asked for"]
        );
        assert_eq!(triangle_failures(&of(0, 0, 0)), ["0 frames ran, where 600 were asked for"]);
        assert!(triangle_failures(&of(606, 0, 606)).is_empty(), "a window dropped every present");
    }

    /// A run over a cooked scene is held to the scene's count of instances too: a scene cooked
    /// a row short is drawn as its own reference says, and only the count tells it. One that
    /// mounted no pack fails too: it drew another scene.
    #[test]
    fn a_streamed_run_fails_for_another_count_of_instances_and_without_a_pack() {
        let streamed =
            OUTCOME.replace("packs: 0", "packs: 1").replace("frames: 600", "frames: 606");
        let surely = outcome_figures(&streamed).unwrap().pop().unwrap().1;
        let drawn = surely.split(", ").count();
        assert!(streamed_failures(&streamed, drawn).is_empty());
        assert_eq!(
            streamed_failures(&streamed, drawn + 1),
            [format!("{drawn} instances were drawn, where the scene has {}", drawn + 1)]
        );
        let unmounted = streamed.replace("packs: 1", "packs: 0");
        assert_eq!(streamed_failures(&unmounted, drawn), ["the run mounted no pack"]);
        // The binary counts from the load, a step after the first at the soonest.
        let early = streamed_failures(&streamed.replace("frames: 606", "frames: 600"), drawn);
        assert_eq!(early.len(), 1, "{early:?}");
        assert!(early[0].contains("none before the region had loaded"), "{early:?}");
        assert_eq!(streamed_failures("", 64), ["the binary printed no `Outcome` line"]);
        let unseen = streamed.replace("[140, 151", "[0, 151");
        assert_eq!(streamed_failures(&unseen, drawn), triangle_failures(&unseen));
    }

    /// A run of the walk is held to both its packs and to its whole crowd, and counts no slot's
    /// pixels: its reference has its own report.
    #[test]
    fn a_run_of_the_walk_fails_for_another_crowd_and_without_its_packs() {
        let walk = "walk: Some(Walk { skinned: Skinned { characters: 256, vertices: 1245184, \
                    position: 5.9, normal: 3.0 }, terrain: 900000, lit: 800000, clear: 5 })";
        let start = OUTCOME.find("surely: ").unwrap();
        let end = OUTCOME.find(", messages").unwrap();
        let walked = format!("{}surely: None, {walk}{}", &OUTCOME[..start], &OUTCOME[end..]);
        let walked = walked.replace("packs: 0", "packs: 2, joined: Some(60)");
        let walked = walked.replace("frames: 600", "frames: 210");
        assert_eq!(walk_failures(&walked, 256), Vec::<String>::new(), "{walked}");
        assert_eq!(
            walk_failures(&walked, 255),
            ["256 characters were held to the host's, where the walk has 255"]
        );
        let one = walked.replace("packs: 2", "packs: 1");
        assert_eq!(walk_failures(&one, 256), ["the run mounted 1 pack(s), where the walk has 2"]);
        for any in ["joined: None", "given: Some(60)"] {
            assert_eq!(
                walk_failures(&walked.replace("joined: Some(60)", any), 256),
                ["the run held no join, so its last frame may be of any tick"]
            );
        }
        let sketch = walked.replace(walk, "walk: None");
        assert_eq!(
            walk_failures(&sketch, 256),
            ["0 characters were held to the host's, where the walk has 256"]
        );
        // The sixty before the join are none of the 150.
        for ran in [150, 209] {
            let short = walked.replace("frames: 210", &format!("frames: {ran}"));
            assert_eq!(
                walk_failures(&short, 256),
                [format!("{ran} frames ran, where 150 from the join at 60 make 210")]
            );
        }
        let last = walked.replace("Some(60)", "Some(1200)");
        assert_eq!(
            walk_failures(&last, 256),
            ["210 frames ran, where 150 from the join at 1200 make 1350"]
        );
        assert_eq!(walk_failures("", 256), ["the binary printed no `Outcome` line"]);
    }

    /// The client's `DeviceInfo` line as the work desktop's run logged it on its discrete GPU.
    const DISCRETE: &str = "2026-12-01T08:50:00.000000Z  INFO lactose_app_client: DeviceInfo { \
                            backend: \"vulkan\", adapter: \"AMD Radeon RX 9060 XT\", driver: \
                            \"AMD proprietary driver 26.11.2 (LLPC)\" }";

    /// A run of the client binary that ended with `status` and wrote `stderr`.
    fn client_ended(status: i32, stderr: &str) -> vulkan::Ended {
        vulkan::Ended {
            succeeded: status == 0,
            status: format!("exit status: {status}"),
            stdout: String::new(),
            stderr: stderr.to_owned(),
            killed_at: None,
        }
    }

    /// The binary's line where `--adapter` names no adapter the loader offers.
    const NOT_FOUND: &str = "lactose-app-client: NotFound: no adapter named like `(TM)`; the \
                             loader offers [\"AMD Radeon RX 9060 XT\"]";

    /// The device chosen by `asked`, a part of its name alone.
    fn part(asked: &str) -> Chosen {
        Chosen { asked: asked.to_owned(), whole: false }
    }

    /// The device chosen by `asked`, its whole name.
    fn whole(asked: &str) -> Chosen {
        Chosen { asked: asked.to_owned(), whole: true }
    }

    #[test]
    fn a_client_run_is_held_to_the_adapter_asked() {
        let started = "2026-12-01T08:50:00.000000Z  INFO lactose_app_client: started";
        let output = format!("{started}\n{DISCRETE}\n{OUTCOME}\n");
        let ran = client_ended(0, &output);
        assert_eq!(client_adapter(&output).as_deref(), Some("AMD Radeon RX 9060 XT"));
        // A match: a part of the name, as `lactose-rhi-vulkan` chooses by.
        assert_eq!(adapter_refusal(&ran, &part("RX 9060")), None);
        assert_eq!(adapter_refusal(&ran, &part("AMD Radeon RX 9060 XT")), None);
        // A mismatch: the integrated GPU asked, the discrete one made (the pin run's E3). Its
        // record keeps the device's line and how it ended, and no figure.
        let refusal = adapter_refusal(&ran, &part("(TM)")).expect("another adapter");
        let why = &refusal.why;
        assert!(why.contains("`AMD Radeon RX 9060 XT`") && why.contains("`(TM)`"), "{why}");
        assert_eq!(refusal.lines, [DISCRETE]);
        let kept = refusal.kept(&ran);
        assert_eq!((kept.stdout.as_str(), kept.status.as_str()), ("", "exit status: 0"));
        assert!(!kept.text().contains("Outcome {"), "{kept:?}");
        assert!(adapter_refusal(&ran, &part("rx 9060")).is_some(), "the test is case-sensitive");
        // No line from a run that ended before its device: its status and its last lines.
        let early = client_ended(1, &format!("{started}\n{NOT_FOUND}\n"));
        let refusal = adapter_refusal(&early, &part("(TM)")).expect("no line");
        assert!(
            refusal.why.starts_with("the client ended with exit status: 1 before"),
            "{refusal:?}"
        );
        assert!(refusal.why.ends_with(&format!("`{NOT_FOUND}`")), "{refusal:?}");
        assert!(!refusal.why.contains("logged no"), "{refusal:?}");
        assert_eq!(refusal.lines, [started, NOT_FOUND]);
        let many: String = (0..20).map(|n| format!("line {n}\n")).collect();
        let lines =
            adapter_refusal(&client_ended(101, &many), &part("(TM)")).expect("no line").lines;
        assert_eq!(lines.len(), REFUSED_LINES);
        assert_eq!(lines.last().map(String::as_str), Some("line 19"));
        let killed = vulkan::Ended { killed_at: Some(Duration::from_secs(9)), ..early.clone() };
        let refusal = adapter_refusal(&killed, &part("(TM)")).expect("no line");
        assert!(refusal.why.contains("killed at its deadline of 9 s"), "{refusal:?}");
        // No line from a run that ended well: it logged none, and its output is not kept.
        for output in [started.to_owned(), String::new(), format!("{started}\n{OUTCOME}\n")] {
            let refusal =
                adapter_refusal(&client_ended(0, &output), &part("(TM)")).expect("no line");
            assert!(refusal.why.contains("logged no `DeviceInfo` line"), "{refusal:?}");
            assert!(refusal.lines.is_empty(), "{refusal:?}");
            assert_eq!(client_adapter(&output), None, "{output}");
        }
        // Every line is held to it, and the name is read to its closing quote alone.
        let integrated = DISCRETE.replace("RX 9060 XT", "Radeon(TM) Graphics");
        assert_eq!(adapter_refusal(&client_ended(0, &integrated), &part("(TM)")), None);
        let both = client_ended(0, &format!("{integrated}\n{DISCRETE}"));
        assert_eq!(adapter_refusal(&both, &part("(TM)")).expect("one is another's").lines.len(), 2);
        let quoted = DISCRETE.replace("RX 9060 XT", r#"\"Q\" \\ RX"#);
        assert_eq!(client_adapter(&quoted).as_deref(), Some(r#"AMD Radeon "Q" \ RX"#));
        let quoted = client_ended(0, &quoted);
        assert_eq!(adapter_refusal(&quoted, &part("Q\" \\ RX")), None);
        assert!(
            adapter_refusal(&quoted, &part("LLPC")).is_some(),
            "the driver's field is not the name"
        );
        // A whole name is held whole: its D3D12-layered twin, whose name contains it, is
        // another device.
        let native =
            DISCRETE.replace("AMD Radeon RX 9060 XT", "NVIDIA GeForce RTX 4070 Laptop GPU");
        let twin = native.replace(
            "NVIDIA GeForce RTX 4070 Laptop GPU",
            "Microsoft Direct3D12 (NVIDIA GeForce RTX 4070 Laptop GPU)",
        );
        let asked = whole("NVIDIA GeForce RTX 4070 Laptop GPU");
        assert_eq!(adapter_refusal(&client_ended(0, &native), &asked), None);
        let refusal = adapter_refusal(&client_ended(0, &twin), &asked).expect("the twin");
        assert!(refusal.why.contains("whose name is not `NVIDIA"), "{refusal:?}");
        assert_eq!(adapter_refusal(&client_ended(0, &twin), &part("RTX 4070")), None);
    }

    /// `vulkaninfo`'s devices, each `GPU<n>:` with its name alone.
    fn listed(names: &[&str]) -> VulkanInfo {
        let text: String = names
            .iter()
            .enumerate()
            .map(|(n, name)| format!("GPU{n}:\n\tdeviceName        = {name}\n"))
            .collect();
        vulkaninfo(&text)
    }

    #[test]
    fn an_adapter_is_a_part_of_exactly_one_listed_device_s_name() {
        let laptop = listed(&["Intel(R) UHD Graphics 770", "NVIDIA GeForce RTX 4070 Laptop GPU"]);
        assert_eq!(adapter_choice(&laptop, "Intel"), Ok(part("Intel")));
        assert_eq!(adapter_choice(&laptop, "RTX 4070"), Ok(part("RTX 4070")));
        let none = adapter_choice(&laptop, "RX 9060").unwrap_err();
        assert!(none.contains("no device's name") && none.contains("UHD Graphics 770"), "{none}");
        // The work desktop's two GPUs: `Radeon` is a part of both names, `(TM)` of one.
        let desktop = listed(&["AMD Radeon RX 9060 XT", "AMD Radeon(TM) Graphics"]);
        assert_eq!(adapter_choice(&desktop, "(TM)"), Ok(part("(TM)")));
        assert_eq!(adapter_choice(&desktop, "RX 9060"), Ok(part("RX 9060")));
        let two = adapter_choice(&desktop, "Radeon").unwrap_err();
        assert!(two.contains("2 devices' names") && two.contains("Radeon(TM) Graphics"), "{two}");
        // Each whole name chooses its device too, and is said so in the refusal.
        assert!(two.contains(r#"whole name of one listed before every other whose name contains it, ["AMD Radeon RX 9060 XT", "AMD Radeon(TM) Graphics"]"#), "{two}");
        assert_eq!(
            adapter_choice(&desktop, "AMD Radeon RX 9060 XT"),
            Ok(whole("AMD Radeon RX 9060 XT"))
        );
        // A name that is a part of another's: `XT` of `XTX`, whose whole name chooses it where
        // it is listed first, as the backend takes the first.
        let xt = listed(&["AMD Radeon RX 7900 XTX", "AMD Radeon RX 7900 XT"]);
        assert!(adapter_choice(&xt, "AMD Radeon RX 7900 XT").is_err());
        assert_eq!(adapter_choice(&xt, "XTX"), Ok(part("XTX")));
        let tx = listed(&["AMD Radeon RX 7900 XT", "AMD Radeon RX 7900 XTX"]);
        assert_eq!(
            adapter_choice(&tx, "AMD Radeon RX 7900 XT"),
            Ok(whole("AMD Radeon RX 7900 XT"))
        );
        // Two GPUs of one name, as both drivers' under `--driver system` on the M1: refused,
        // whatever part or whole is given, and no whole name offered.
        let m1 = listed(&["Apple M1", "Apple M1"]);
        for asked in ["Apple M1", "M1"] {
            let refused = adapter_choice(&m1, asked).unwrap_err();
            assert!(refused.contains("2 devices' names"), "{refused}");
            assert!(refused.ends_with("no whole name of them chooses one either"), "{refused}");
        }
        assert_eq!(adapter_choice(&listed(&["Apple M1"]), "M1"), Ok(part("M1")));
        assert_eq!(adapter_choice(&listed(&["Apple M1"]), "Apple M1"), Ok(whole("Apple M1")));
        // The name is read whole, its parenthesised part too, and nothing else is a name.
        let lavapipe = listed(&["llvmpipe (LLVM 17.0.6, 256 bits)"]);
        assert_eq!(adapter_choice(&lavapipe, "(LLVM 17"), Ok(part("(LLVM 17")));
        assert!(adapter_choice(&vulkaninfo(VULKANINFO), "Metal").is_err(), "a layered API's name");
    }

    /// The review's m1: a native device beside its D3D12-layered twin, whose name contains the
    /// native one's whole, with the integrated GPU's twin and WARP beside them.
    #[test]
    fn a_native_device_is_chosen_by_its_whole_name_where_it_is_listed_before_its_twin() {
        let native = "NVIDIA GeForce RTX 4070 Laptop GPU";
        let layered = "Microsoft Direct3D12 (NVIDIA GeForce RTX 4070 Laptop GPU)";
        let igpu = "Intel(R) UHD Graphics";
        let igpu_layered = "Microsoft Direct3D12 (Intel(R) UHD Graphics)";
        let warp = "Microsoft Direct3D12 (Microsoft Basic Render Driver)";
        // The loader's order: each native device before its twin.
        let loader = listed(&[native, layered, igpu, igpu_layered, warp]);
        assert_eq!(adapter_choice(&loader, native), Ok(whole(native)));
        assert_eq!(adapter_choice(&loader, igpu), Ok(whole(igpu)));
        assert_eq!(adapter_choice(&loader, layered), Ok(whole(layered)));
        assert_eq!(adapter_choice(&loader, "Direct3D12 (N"), Ok(part("Direct3D12 (N")));
        // A part both contain stays refused, and the refusal names the whole names to give.
        for asked in ["RTX 4070", "Laptop GPU", "Intel", "UHD"] {
            let refused = adapter_choice(&loader, asked).unwrap_err();
            assert!(refused.contains("2 devices' names"), "{refused}");
            assert!(
                refused.contains("listed before every other whose name contains it"),
                "{refused}"
            );
        }
        let refused = adapter_choice(&loader, "RTX 4070").unwrap_err();
        assert!(refused.ends_with(&format!("{:?}", [native, layered])), "{refused}");
        // The twin listed first: the backend would take it, so the native whole name is
        // refused, and only the twin's whole name is offered.
        let twin_first = listed(&[layered, native, igpu_layered, igpu, warp]);
        for asked in [native, igpu, "RTX 4070", "UHD"] {
            assert!(adapter_choice(&twin_first, asked).is_err(), "{asked}");
        }
        let refused = adapter_choice(&twin_first, native).unwrap_err();
        assert!(refused.ends_with(&format!("{:?}", [layered])), "{refused}");
        assert_eq!(adapter_choice(&twin_first, layered), Ok(whole(layered)));
    }

    /// `measure`'s listing: what `listed_info` takes, and the device `--adapter` chooses of it,
    /// refused before anything runs where it chooses none.
    /// A device's environment and header as `on_device` makes them, of what was listed and the
    /// name of the choice alone.
    fn made(info: VulkanInfo, asked: Option<&str>) -> Result<(vulkan::Run, DeviceSetting), String> {
        let run = vulkan::Run::measured(vulkan::Driver::System, None, Path::new("n"), asked)?;
        let setting =
            DeviceSetting { driver: "system", sdk_version: None, environment: Vec::new(), info };
        Ok((run, setting))
    }

    #[test]
    fn a_measurement_s_listing_chooses_its_adapter_before_anything_runs() {
        let text = "Layers: count = 0\n=======\nGPU0:\n\tdeviceName = Apple M1\n\
                    GPU1:\n\tdeviceName = Apple M1\n";
        let listing = || Ok(vulkan::Ended { stdout: text.to_owned(), ..client_ended(0, "") });
        let given = |device: &OnDevice| {
            let set = device.run.set.iter().find(|(name, _)| name == "LACTOSE_GPU_ADAPTER");
            set.map(|(_, value)| value.clone())
        };
        let device = on_listed(listing(), None, made).expect("no adapter asked");
        assert_eq!(device_names(&device.setting.info), ["Apple M1", "Apple M1"]);
        assert_eq!((given(&device), device.chosen), (None, None));
        let refused = on_listed(listing(), Some("M1"), made).err().expect("two devices");
        assert!(refused.contains("2 devices' names"), "{refused}");
        let one = text.replace("GPU1:\n\tdeviceName = Apple M1\n", "");
        let listing = vulkan::Ended { stdout: one, ..client_ended(0, "") };
        let device = on_listed(Ok(listing.clone()), Some("M1"), made).expect("one device");
        assert_eq!((given(&device).as_deref(), device.chosen), (Some("M1"), Some(part("M1"))));
        // `gpu`'s: the same choice, and a listing that failed refused.
        assert_eq!(listed_choice(&listing, "Apple M1"), Ok(whole("Apple M1")));
        assert!(listed_choice(&listing, "RX 9060").unwrap_err().contains("no device's name"));
        let failed = vulkan::Ended { succeeded: false, ..listing };
        assert!(listed_choice(&failed, "M1").unwrap_err().contains("`vulkaninfo` ended with"));
    }

    /// A device test, which takes the backend's choice and logs no `DeviceInfo` line, held by
    /// its `device.adapter` figure to the device chosen as a client run is; and a run given
    /// `--adapter` held to the choice that reached it.
    #[test]
    fn a_device_test_s_figures_are_held_to_the_adapter_chosen() {
        let figures = |name: &str| {
            let backend = ("device.backend".to_owned(), "vulkan".to_owned());
            vec![backend, ("device.adapter".to_owned(), name.to_owned())]
        };
        let native = "NVIDIA GeForce RTX 4070 Laptop GPU";
        let twin = format!("Microsoft Direct3D12 ({native})");
        assert_eq!(tested_adapter(Some(&whole(native)), &figures(native)), Ok(Some(native)));
        // A loader that enumerates otherwise than `vulkaninfo` listed gives the twin.
        let other = tested_adapter(Some(&whole(native)), &figures(&twin)).unwrap_err();
        assert!(other.contains(&format!("`{twin}`, whose name is not `{native}`")), "{other}");
        let other = tested_adapter(Some(&part("(TM)")), &figures(native)).unwrap_err();
        assert!(other.contains("whose name does not contain `(TM)`"), "{other}");
        let silent = tested_adapter(Some(&part("RTX")), &[]).unwrap_err();
        assert!(silent.contains("printed no `device.adapter`"), "{silent}");
        // With none chosen, the device the test names is the header's, whichever it is.
        assert_eq!(tested_adapter(None, &figures(&twin)), Ok(Some(twin.as_str())));
        assert_eq!(tested_adapter(None, &[]), Ok(None));
        // The header's rows of a device chosen by its whole name, listed before its twin.
        let gpus = format!("GPU0:\n\tdeviceName = {native}\nGPU1:\n\tdeviceName = {twin}\n");
        let listed = format!("Layers: count = 0\n=======\n{gpus}");
        let listing = || Ok(vulkan::Ended { stdout: listed.clone(), ..client_ended(0, "") });
        let device = on_listed(listing(), Some(native), made).expect("the native device");
        let rows = device_rows(&device, &figures(native)).expect("its own device");
        assert!(rows.iter().any(|(row, value)| row == "Device" && value.starts_with(native)));
        let other = device_rows(&device, &figures(&twin)).unwrap_err();
        assert!(other.contains("whose name is not"), "{other}");
        let device = on_listed(listing(), None, made).expect("none asked");
        assert!(device_rows(&device, &figures(&twin)).is_ok());
        let tm = part("(TM)");
        assert_eq!(held(None, None), Ok(None));
        assert_eq!(held(Some("(TM)"), Some(&tm)), Ok(Some(&tm)));
        assert!(held(Some("(TM)"), None).unwrap_err().contains("no device chosen"));
        assert!(held(None, Some(&tm)).unwrap_err().contains("given no `--adapter`"));
        assert!(held(Some("Radeon"), Some(&tm)).unwrap_err().contains("`--adapter Radeon`"));
    }

    #[test]
    fn the_header_finds_a_device_whose_name_has_a_parenthesised_part() {
        // The two sittings' GPUs, a D3D12-layered driver's, and lavapipe's in CI.
        for name in [
            "AMD Radeon RX 9060 XT",
            "AMD Radeon(TM) Graphics",
            "NVIDIA GeForce RTX 4070 Laptop GPU",
            "Intel(R) UHD Graphics",
            "Microsoft Direct3D12 (NVIDIA GeForce RTX 4070 Laptop GPU)",
            "llvmpipe (LLVM 17.0.6, 256 bits)",
        ] {
            let text = format!(
                "GPU0:\n\tapiVersion = 1.4.318 (4210942)\n\tvendorID = 0x1002\n\tdeviceName = \
                 {name}\n"
            );
            let setting = DeviceSetting {
                driver: "system",
                sdk_version: None,
                environment: Vec::new(),
                info: vulkaninfo(&text),
            };
            let notes = device_notes(&setting, Some(name));
            let row = |key: &str| notes.iter().find(|(row, _)| row == key).map(|(_, v)| v.clone());
            assert_eq!(row("Device"), Some(format!("{name}, vendor 0x1002, device unreported")));
            assert!(row("Vulkan").unwrap().starts_with("the device's API 1.4.318, "), "{notes:?}");
        }
    }

    #[test]
    fn the_triangle_run_passes_the_adapter_and_records_no_figure_of_another() {
        let (shaders, dir) = (Path::new("shaders"), Path::new("run"));
        let args = triangle_args(Some(&part("RX 9060")), shaders, dir);
        let at = args.iter().position(|arg| arg == "--adapter").expect("passed on");
        assert_eq!(args[at + 1], "RX 9060");
        assert!(at > args.iter().position(|arg| arg == "--cache").unwrap());
        assert!(at < args.iter().position(|arg| arg == "--fixed").unwrap());
        assert!(!triangle_args(None, shaders, dir).iter().any(|arg| arg == "--adapter"));
        // The binary's default is Metal on macOS: the run names Vulkan, with or without an
        // adapter.
        for chosen in [Some(part("RX 9060")), None] {
            let args = triangle_args(chosen.as_ref(), shaders, dir);
            let at = args.iter().position(|arg| arg == "--backend").expect("a backend");
            assert_eq!(args[at + 1], "vulkan");
            assert_eq!(args.iter().filter(|arg| *arg == "--backend").count(), 1);
        }
        // The adapter's own run: its figures.
        let ran = client_ended(0, &format!("{DISCRETE}\n{OUTCOME}\n"));
        let own = triangle_run(Some(&part("RX 9060")), ran.clone(), false);
        assert!(own.refused.is_none() && own.failures.is_empty(), "{own:?}");
        assert_eq!(own.adapter.as_deref(), Some("AMD Radeon RX 9060 XT"));
        assert!(own.found.iter().any(|(key, _)| key == "counts.drawn"), "{own:?}");
        // Another's: refused, how it ended alone, and none of its figures or output; its
        // whole output and how it ended go to standard error.
        let refused = triangle_run(Some(&part("(TM)")), ran.clone(), false);
        assert!(refused.adapter.is_none(), "{refused:?}");
        assert_eq!(refused.found, [("run".to_owned(), "exit status: 0".to_owned())]);
        assert!(refused.failures[0].contains("`AMD Radeon RX 9060 XT`"), "{refused:?}");
        assert!(!refused.output.contains("Outcome {"), "{}", refused.output);
        assert!(refused.output.contains(DISCRETE), "{}", refused.output);
        let shown = refused.refused.as_deref().expect("refused");
        assert!(shown.starts_with("the run ended with exit status: 0 and is refused: "), "{shown}");
        assert!(shown.contains("Outcome {"), "{shown}");
        // One that made no device: how it ended, and the binary's error.
        let early = client_ended(1, &format!("{NOT_FOUND}\n"));
        let early = triangle_run(Some(&part("(TM)")), early, false);
        assert!(early.refused.is_some() && early.failures[0].contains("exit status: 1"));
        assert!(early.output.contains(NOT_FOUND), "{}", early.output);
        // With no adapter named, any device's run is its own.
        assert!(triangle_run(None, ran, false).refused.is_none());
    }

    /// What `triangle` writes of a driver: the canaries beside the run, and of a refused run
    /// how it ended and no figure, its criterion not met.
    #[test]
    fn a_refused_triangle_run_s_file_keeps_its_canaries_and_no_figure() {
        let canaries = || Record {
            found: vec![("canary.core".to_owned(), "heard 1".to_owned())],
            failures: Vec::new(),
            output: "canary entry\n".to_owned(),
        };
        let ran = client_ended(0, &format!("{DISCRETE}\n{OUTCOME}\n"));
        let own = triangle_run(Some(&part("RX 9060")), ran.clone(), false);
        let own = triangle_record(canaries(), own);
        assert_eq!(own.found[0], ("canary.core".to_owned(), "heard 1".to_owned()));
        assert!(own.found.iter().any(|(key, _)| key == "counts.drawn"), "{own:?}");
        assert_eq!(own.found.last().unwrap(), &("criterion".to_owned(), "met".to_owned()));
        assert!(own.output.starts_with("canary entry\n") && own.output.contains("Outcome {"));
        let refused = triangle_record(canaries(), triangle_run(Some(&part("(TM)")), ran, false));
        let keys: Vec<&str> = refused.found.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["canary.core", "run", "criterion"]);
        let (_, criterion) = refused.found.last().unwrap();
        assert!(criterion.starts_with("not met: the run: the client's device is"), "{criterion}");
        assert!(criterion.ends_with("(no figure of it is recorded)"), "{criterion}");
        assert!(refused.output.starts_with("canary entry\n"), "{}", refused.output);
        assert!(!refused.output.contains("Outcome {"), "{}", refused.output);
        assert_eq!(refused.failures.len(), 1, "{refused:?}");
    }

    #[test]
    fn each_frame_pace_run_passes_the_adapter_and_is_refused_on_another() {
        let shaders = Path::new("shaders");
        let dir = std::env::temp_dir().join(format!("measure-frame-pace-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for label in ["real", "floor"] {
            fs::write(dir.join(format!("{label}.stamps")), "info frame_worker_count 3\n").unwrap();
        }
        let named = part("RX 9060");
        let client = PaceClient { chosen: Some(&named), shaders, dir: &dir };
        // The real run, and the floor run at its scale.
        for (label, scale) in [("real", None), ("floor", Some(499))] {
            let args = client.args(label, 12, scale, false);
            let at = args.iter().position(|arg| arg == "--adapter").expect("passed on");
            assert_eq!(args[at + 1], "RX 9060", "{label}: {args:?}");
            assert_eq!(args.iter().any(|arg| arg == "--time-scale"), scale.is_some());
            assert!(args.last().unwrap().ends_with(&format!("{label}.stamps")), "{args:?}");
            // The binary's default is Metal on macOS: each run names Vulkan.
            let at = args.iter().position(|arg| arg == "--backend").expect("a backend");
            assert_eq!(args[at + 1], "vulkan", "{label}: {args:?}");
        }
        let own = client_ended(0, &format!("{DISCRETE}\n"));
        let stamps = client.stamps("real", &own, "log").expect("its stamps");
        assert_eq!(stamps, pace::Stamps::parse("info frame_worker_count 3\n").unwrap());
        // A run that failed, or ran on another adapter, is read for no stamps it left.
        let failed = client.stamps("floor", &client_ended(1, &format!("{DISCRETE}\n")), "log");
        assert!(failed.unwrap_err().starts_with("the floor run ended with exit status: 1"));
        let other = part("(TM)");
        let client = PaceClient { chosen: Some(&other), shaders, dir: &dir };
        let refused = client.stamps("floor", &own, "log").unwrap_err();
        assert!(refused.starts_with("the floor run is refused, and no file is written"));
        assert!(refused.contains("`AMD Radeon RX 9060 XT`"), "{refused}");
        let client = PaceClient { chosen: None, shaders, dir: &dir };
        let unnamed = client.args("real", 12, None, false);
        assert!(!unnamed.iter().any(|arg| arg == "--adapter"));
        let at = unnamed.iter().position(|arg| arg == "--backend").expect("a backend");
        assert_eq!(unnamed[at + 1], "vulkan");
        assert!(client.stamps("real", &own, "log").is_ok());
        assert!(client.stamps("missing", &own, "log").is_err(), "no stamps, no run");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_arguments_select_measurements() {
        let all = parse(&["--all", "--short"]).unwrap();
        assert_eq!(all.selected.len(), MEASUREMENTS.len());
        assert!(all.short);
        assert_eq!(all.out, PathBuf::from(RESULTS));
        assert_eq!(all.command(), "cargo xtask measure --all --short");
        let two = parse(&["tick-100k", "whisk", "tick-100k", "--out", "elsewhere"]).unwrap();
        let names: Vec<&str> = two.selected.iter().map(|m| m.name).collect();
        assert_eq!(names, ["tick-100k", "whisk"]);
        assert_eq!(two.out, PathBuf::from("elsewhere"));
        assert!(parse(&[]).is_err());
        assert!(parse(&["--all", "whisk"]).is_err());
        assert!(parse(&["nothing"]).is_err());
        assert!(parse(&["--out"]).is_err());
        assert!(parse(&["--all", "--out", "a", "--out", "b"]).is_err());
    }

    #[test]
    fn the_display_s_rate_is_the_main_mode_s_then_its_link_s() {
        let both = display_rate_of(
            "display 1 main mode_hz 60.000000 link_hz 59.999832 screen_fps 60\n\
             display 3 mode_hz 120.000000 screen_fps 120\n",
        );
        assert_eq!(both.hz, Some(60.0));
        assert!(both.source.contains("mode") && both.source.contains("second 60"), "{both:?}");
        assert!(both.source.contains("display 3 120.000000 Hz"), "{both:?}");
        let variable = display_rate_of("display 2 main mode_hz 0.000000 link_hz 120.000000\n");
        assert_eq!(variable.hz, Some(120.0));
        assert!(variable.source.contains("link") && variable.source.contains("unreported"));
        assert!(variable.source.ends_with("no other display"), "{variable:?}");
        assert_eq!(display_rate_of("display 1 main screen_fps 60\n").hz, None);
        assert_eq!(display_rate_of("display 1 mode_hz 60.0\n").hz, None);
    }

    /// The measure workflow's runners have no device: `--no-device` leaves those that need
    /// one out of `--all`, and refuses one named.
    #[test]
    fn the_arguments_select_the_device_and_leave_it_out() {
        let all = parse(&["--all", "--short", "--no-device"]).unwrap();
        let names: Vec<&str> = all.selected.iter().map(|m| m.name).collect();
        assert!(names.contains(&"record-stall") && names.contains(&"tick-100k"), "{names:?}");
        assert!(!names.contains(&"extract-50k") && !names.contains(&"remote-upload-5k"));
        assert!(!names.contains(&"gpu-cost") && !names.contains(&"triangle"), "{names:?}");
        assert!(!names.contains(&"frame-pace") && !names.contains(&"rhi-conformance"));
        assert!(!names.contains(&"scene-frame") && !names.contains(&"scene-500k"), "{names:?}");
        assert!(!names.contains(&"memory-m3"), "{names:?}");
        assert!(!names.contains(&"surface-dispatch"), "{names:?}");
        assert_eq!(all.selected.len() + 10, MEASUREMENTS.len());
        let error = parse(&["extract-50k", "--no-device"]).unwrap_err();
        assert!(error.contains("`extract-50k`"), "{error}");
        let named = parse(&["extract-50k", "--driver", "kosmickrisp", "--adapter", "Apple M1"]);
        let named = named.unwrap();
        assert_eq!(named.driver(), vulkan::Driver::KosmicKrisp);
        assert_eq!(named.adapter.as_deref(), Some("Apple M1"));
        let default = parse(&["remote-upload-5k"]).unwrap().driver();
        let host = if cfg!(target_os = "macos") {
            vulkan::Driver::MoltenVk
        } else {
            vulkan::Driver::System
        };
        assert_eq!(default, host);
        assert!(parse(&["extract-50k", "--driver", "metal"]).is_err());
        assert!(parse(&["extract-50k", "--driver"]).is_err());
        assert!(parse(&["extract-50k", "--driver", "system", "--driver", "system"]).is_err());
        assert!(parse(&["tick-100k", "--driver", "system"]).is_err());
        assert!(parse(&["--all", "--no-device", "--adapter", "Apple M1"]).is_err());
        // An empty name is a part of every adapter's; a second is refused as the binary's is.
        let empty = parse(&["gpu-cost", "--driver", "system", "--adapter", ""]).unwrap_err();
        assert!(empty.contains("not an empty one"), "{empty}");
        assert!(parse(&["gpu-cost", "--adapter", "a", "--adapter", "b"]).is_err());
        assert!(parse(&["gpu-cost", "--adapter"]).is_err());
    }

    /// `--backend metal` goes with no Vulkan flag, on a Mac, for a measurement with a run there,
    /// and each refusal says which.
    #[test]
    fn the_metal_backend_is_taken_on_a_mac_by_a_measurement_with_a_run_there() {
        let asked = parse_on(&["scene-frame", "--backend", "metal"], true).unwrap();
        assert_eq!(asked.backends(true), [Backend::Metal]);
        assert!(asked.command().ends_with("scene-frame --backend metal"), "{}", asked.command());
        let refused = |args: &[&str], mac| parse_on(args, mac).unwrap_err();
        let metal = ["scene-frame", "--backend", "metal"];
        assert_eq!(refused(&metal, false), "`--backend metal` runs on macOS alone");
        let with = |more: &[&str]| refused(&[&metal[..], more].concat(), true);
        for more in [["--driver", "moltenvk"], ["--adapter", "Apple M1"]] {
            assert!(with(&more).contains("give one or the other"), "{more:?}");
        }
        assert_eq!(with(&["--backend", "metal"]), "`--backend` is given once");
        assert_eq!(with(&["triangle"]), "`--backend metal`: no Metal run has `triangle`");
        assert!(with(&["--no-device"]).contains("`--no-device` leaves out `scene-frame`"));
        let all = refused(&["--all", "--backend", "metal"], true);
        assert!(all.contains("`tick-100k`") && !all.contains("`scene-frame`"), "{all}");
        let other = refused(&["scene-frame", "--backend", "vulkan"], true);
        assert!(other.contains("not `vulkan`; `--driver` names"), "{other}");
        assert!(refused(&["scene-frame", "--backend"], true).contains("takes a name, `metal`"));
        assert!(
            refused(&["scene-frame", "--driver", "metal"], true).contains("no driver is named")
        );
    }

    /// With no flag a Mac reads Metal first, then both Vulkan drivers, and another machine its
    /// system's; a driver or an adapter named is a Vulkan one.
    #[test]
    fn a_mac_reads_metal_first_and_then_its_two_vulkan_drivers() {
        let order = |args: &[&str], mac| {
            let options = parse_on(args, mac).unwrap();
            options.backends(mac).into_iter().map(Backend::name).collect::<Vec<_>>()
        };
        assert_eq!(order(&["scene-frame"], true), ["metal", "moltenvk", "kosmickrisp"]);
        assert_eq!(order(&["scene-frame"], false), ["system"]);
        assert_eq!(order(&["scene-frame", "--driver", "kosmickrisp"], true), ["kosmickrisp"]);
        let named = ["scene-frame", "--adapter", "Apple M1"];
        assert_eq!(order(&named, true), ["moltenvk", "kosmickrisp"]);
    }

    /// `vulkaninfo`'s text output under MoltenVK on the M1, cut to what the header reads, and
    /// a second device after it.
    const VULKANINFO: &str = "==========\nVULKANINFO\n==========\n\n\
        Vulkan Instance Version: 1.4.363\r\n\n\
        Presentable Surfaces:\n=====================\nGPU id : 0 (Apple M1) [VK_EXT_metal_surface]:\n\
        Device Properties and Extensions:\n=================================\nGPU0:\n\
        VkPhysicalDeviceProperties:\n---------------------------\n\
        \tapiVersion        = 1.4.357 (4211045)\n\tdriverVersion     = 0.2.2210 (10402)\n\
        \tvendorID          = 0x106b\n\tdeviceID          = 0x1b020207\n\
        \tdeviceType        = PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU\n\
        \tdeviceName        = Apple M1\n\
        VkPhysicalDeviceDriverProperties:\n\
        \tdriverID                                             = DRIVER_ID_MOLTENVK\n\
        \tdriverName                                           = MoltenVK\n\
        \tdriverInfo                                           = 1.4.2\n\
        VkPhysicalDeviceLayeredApiPropertiesListKHR:\n\t\tdeviceName = Metal\n\
        memoryTypes: count = 3\n\
        \tmemoryTypes[0]:\n\t\theapIndex     = 0\n\t\tpropertyFlags = 0x0001: count = 1\n\
        \t\t\tMEMORY_PROPERTY_DEVICE_LOCAL_BIT\n\
        \tmemoryTypes[1]:\n\t\theapIndex     = 0\n\t\tpropertyFlags = 0x000f: count = 4\n\
        \tmemoryTypes[2]:\n\t\theapIndex     = 0\n\t\tpropertyFlags = 0x0011: count = 2\n\
        GPU1:\n\tdeviceName = Other\n\t\tpropertyFlags = 0x0012: count = 2\n\
        \t\tpropertyFlags = 0x0002: count = 1\n";

    #[test]
    fn the_device_s_identity_is_read_from_vulkaninfo() {
        let info = vulkaninfo(VULKANINFO);
        assert_eq!(info.instance.as_deref(), Some("1.4.363"));
        assert_eq!(info.gpus.len(), 2, "the surfaces' `GPU id` line is no device");
        let m1 = &info.gpus[0];
        assert_eq!(m1.get("deviceName"), Some("Apple M1"), "the first of a key is kept");
        assert_eq!(m1.get("apiVersion"), Some("1.4.357"));
        assert_eq!(m1.get("driverVersion"), Some("0.2.2210"));
        assert_eq!(m1.get("driverInfo"), Some("1.4.2"));
        assert_eq!(m1.memory_types, [0x1, 0xf, 0x11]);
        assert_eq!(upload_type(&m1.memory_types), Some(1));
        assert_eq!(
            memory_flags(0xf),
            "DEVICE_LOCAL + HOST_VISIBLE + HOST_COHERENT + HOST_CACHED (0x000f)"
        );
        assert_eq!(memory_flags(0), "none (0x0000)");
        // A lazily allocated type is never chosen, and a coherent one before any other.
        assert_eq!(upload_type(&info.gpus[1].memory_types), Some(1));
        assert_eq!(upload_type(&[0x2, 0x6]), Some(1));
        assert_eq!(upload_type(&[0x1, 0x11]), None);
        assert_eq!(vulkaninfo("no output"), VulkanInfo::default());
    }

    #[test]
    fn a_device_s_header_names_it_and_no_directory_of_the_machine() {
        let sdk = std::env::temp_dir().join("VulkanSDK").join("macOS");
        let icd = sdk.join("share").join("vulkan").join("icd.d").join("MoltenVK_icd.json");
        let icd = icd.to_str().unwrap();
        assert_eq!(redacted(icd, Some(&sdk)), "<sdk>/share/vulkan/icd.d/MoltenVK_icd.json");
        let elsewhere = std::env::temp_dir().join("lvp_icd.json");
        assert_eq!(redacted(elsewhere.to_str().unwrap(), Some(&sdk)), ".../lvp_icd.json");
        assert_eq!(redacted("2", Some(&sdk)), "2");
        // The run's empty layer directory is the repository's, written relative to it.
        let root = std::env::temp_dir().join("repository");
        let no_layers = root.join("target").join("measure").join("no-layers");
        let no_layers = cut_path(no_layers.to_str().unwrap(), &root, Some(&sdk));
        assert_eq!(no_layers, "target/measure/no-layers");
        assert_eq!(cut_path(icd, &root, Some(&sdk)), "<sdk>/share/vulkan/icd.d/MoltenVK_icd.json");
        // An SDK inside the repository, as Linux's under the target directory, is `<sdk>`.
        let unpacked = root.join("target").join("vulkan-sdk");
        let inside = unpacked.join("lib").join("VulkanLoader");
        assert_eq!(
            cut_path(inside.to_str().unwrap(), &root, Some(&unpacked)),
            "<sdk>/lib/VulkanLoader"
        );
        let setting = DeviceSetting {
            driver: "moltenvk",
            sdk_version: Some("1.4.363.1".into()),
            environment: vec![("VK_DRIVER_FILES".into(), redacted(icd, Some(&sdk)))],
            info: vulkaninfo(VULKANINFO),
        };
        let notes = device_notes(&setting, Some("Apple M1"));
        let text: String =
            notes.iter().map(|(name, value)| format!("| {name} | {value} |\n")).collect();
        for expected in [
            "| Device | Apple M1, vendor 0x106b, device 0x1b020207 |",
            "| Driver | MoltenVK 1.4.2, driver version 0.2.2210, `--driver moltenvk` |",
            "| Vulkan | the device's API 1.4.357, the instance's 1.4.363 |",
            "| Loader | the Vulkan SDK 1.4.363.1's |",
            "| Ring memory | type 1 of 3, DEVICE_LOCAL + HOST_VISIBLE + HOST_COHERENT + HOST_CACHED (0x000f):",
            "| Environment | `VK_DRIVER_FILES=<sdk>/share/vulkan/icd.d/MoltenVK_icd.json` |",
            "| Validation | off: no layer loaded, as `vulkaninfo` under the same environment \
             lists none; the loader's implicit and explicit layer paths an empty directory \
             (`VK_IMPLICIT_LAYER_PATH`, `VK_LAYER_PATH`) and no loader settings file in reach; \
             no Metal API or shader validation |",
            "| Presentation | none:",
        ] {
            assert!(text.contains(expected), "{expected} in\n{text}");
        }
        let row = |setting: &DeviceSetting| {
            let notes = device_notes(setting, Some("Apple M1"));
            notes.into_iter().find(|(name, _)| name == "Loader").unwrap().1
        };
        // Review fix1, m2: the system's loader, as on Windows, is named with the instance
        // version `vulkaninfo` reports under the run's environment.
        let mut system = DeviceSetting { sdk_version: None, ..setting.clone() };
        assert_eq!(row(&system), "the system's, instance version 1.4.363");
        system.info = VulkanInfo::default();
        assert_eq!(row(&system), "the system's, instance version unreported");
        let unnamed = device_notes(&setting, Some("Apple M2"));
        assert!(unnamed[0].1.contains("lists no device named `Apple M2`"), "{unnamed:?}");
        assert!(!unnamed.iter().any(|(name, _)| name == "Ring memory"));
    }

    /// Review r1, M7: an absolute `--out` was written into the Command row as given, a
    /// path of the machine, and one outside the repository was taken.
    #[test]
    fn the_output_directory_is_inside_the_repository_and_written_relative_to_it() {
        let root = std::env::temp_dir().join("repository");
        let inside = root.join("target").join("results");
        let inside = inside.to_str().unwrap();
        let options = parse(&["--all", "--out", inside, "--short"]).unwrap();
        let resolved = options.resolved(&root).unwrap();
        assert_eq!(resolved.out, Path::new("target").join("results"));
        assert_eq!(resolved.command(), "cargo xtask measure --all --out target/results --short");
        let relative = parse(&["--all", "--out", "target/results"]).unwrap();
        assert_eq!(relative.resolved(&root).unwrap().out, PathBuf::from("target/results"));
        let default = parse(&["--all"]).unwrap().resolved(&root).unwrap();
        assert_eq!(default.out, PathBuf::from(RESULTS));
        let elsewhere = std::env::temp_dir().join("elsewhere");
        for out in [elsewhere.to_str().unwrap(), "../elsewhere", "target/../../elsewhere"] {
            let error = parse(&["--all", "--out", out]).unwrap().resolved(&root).unwrap_err();
            assert!(error.contains("outside the repository"), "{out}: {error}");
        }
    }

    /// A gate's report as `cargo xtask gpu` writes it under MoltenVK on the M1, cut to one of
    /// each kind of entry, its paths under `root` and `sdk`: a canary heard, a case passed and
    /// one skipped, a case that failed on a message with its tail, a retry, and a listed
    /// canary no binary holds.
    fn gate_text(root: &Path, sdk: &Path) -> String {
        let (root, sdk) = (root.display(), sdk.display());
        format!(
            "driver: moltenvk\n\
             shaders: Slang 2026.20\n\
             layer: VK_LAYER_KHRONOS_validation 1.4.363 of the Vulkan SDK 1.4.363.1, library \
             {sdk}/lib/libVkLayer_khronos_validation.dylib\n\
             inherited and cleared: VK_LOADER_DEBUG\n\
             environment:\n\
             \x20 DYLD_FALLBACK_LIBRARY_PATH={sdk}/lib\n\
             \x20 VK_DRIVER_FILES={sdk}/share/vulkan/icd.d/MoltenVK_icd.json\n\
             \x20 VK_IMPLICIT_LAYER_PATH={root}/target/gpu/layers\n\
             \x20 VK_LAYER_PATH={root}/target/gpu/no-layers\n\
             \x20 VK_KHRONOS_VALIDATION_VALIDATE_CORE=true\n\
             \x20 MTL_DEBUG_LAYER=1\n\
             \x20 VK_QUEUE_THREAD_DEFAULT_TIMEOUT=60\n\
             \x20 MVK_CONFIG_LOG_LEVEL=2\n\
             \x20 LACTOSE_GPU_SHADERS={root}/target/gpu/shaders\n\
             canaries: device::canary_core_validation_reports_a_wrong_layout heard 1\n\
             failed: 2\n\
             lactose-rhi-vulkan device::canary_core_validation_reports_a_wrong_layout: passed\n\
             \x20 message: Message {{ source: Validation, severity: Error, id: \
             \"VUID-vkCmdDraw-None-09600\", text: \"expects VkImage 0x14 in {sdk}/x\" }}\n\
             lactose-rhi-vulkan conformance::address_is_read_in_a_shader: passed\n\
             \x20 set for it alone, VK_KHRONOS_VALIDATION_GPUAV_POST_PROCESS_DESCRIPTOR_INDEXING=false\n\
             \x20 skipped in part, a read past 4 GiB\n\
             \x20 conformance::address_is_read_in_a_shader: Lag at 2 rounds: retrying\n\
             \x20 a lag's rounds timed from 65536: 1048576 rounds in 31ms\n\
             DeviceInfo {{ backend: \"vulkan\", adapter: \"Apple M1\", driver: \"MoltenVK 1.4.2\" }}\n\
             Capabilities {{ multi_draw_indirect: true, queues: QueueLayout {{ compute: Own, \
             present: Shared }}, compute_groups: [1, 2, 3] }}\n\
             lactose-rhi-vulkan device::device_reports_its_driver_and_sends_nothing_when_clean: passed\n\
             lactose-rhi-vulkan conformance::acquire_without_a_release_is_refused: skipped, a case \
             of a check the null backend alone makes\n\
             lactose-renderer device::a_case: FAILED, 2 message(s)\n\
             \x20 message: Message {{ source: Validation, severity: Error, id: \"VUID-x\", text: \"t\" }}\n\
             \x20 message: Message {{ source: Driver, severity: Warning, id: \"\", text: \"t\" }}\n\
             \x20 [mvk-warn] a line of the driver's\n\
             \x20 ended with exit status: 0\n\
             \x20 standard output, its last 1 of 1 line(s):\n\
             \x20   message: Message {{ source: Validation, severity: Error, id: \"VUID-x\", text: \"t\" }}\n\
             \x20 standard error: nothing\n\
             device::canary_gpu_assisted_validation_reports_a_read_past_a_buffer: FAILED, a \
             listed canary no test binary holds\n"
        )
    }

    /// The gate's report reads: its fields, its environment, the device's lines, and each
    /// entry with what it heard, a retry's line, a lag's rate and a failed test's tail left
    /// out.
    #[test]
    fn the_gate_s_report_reads_as_its_entries() {
        let root = std::env::temp_dir().join("repository");
        let sdk = std::env::temp_dir().join("VulkanSDK").join("macOS");
        let report = gate_report(&gate_text(&root, &sdk)).unwrap();
        assert_eq!(report.field("driver"), Some("moltenvk"));
        assert_eq!(report.field("failed"), Some("2"));
        assert_eq!(report.environment.len(), 9);
        assert_eq!(report.environment[7], ("MVK_CONFIG_LOG_LEVEL".to_owned(), "2".to_owned()));
        assert!(report.device.as_deref().unwrap().contains("\"Apple M1\""));
        let tests: Vec<&str> = report.entries.iter().map(|entry| entry.test.as_str()).collect();
        assert_eq!(tests.len(), 6, "{tests:?}");
        assert_eq!(report.entries[1].heard, Vec::<String>::new());
        assert_eq!(report.entries[1].parts, ["a read past 4 GiB"]);
        let own = "VK_KHRONOS_VALIDATION_GPUAV_POST_PROCESS_DESCRIPTOR_INDEXING=false";
        assert_eq!(report.entries[1].own, [own]);
        assert!(report.entries.iter().skip(2).all(|entry| entry.own.is_empty()));
        let failed = &report.entries[4];
        assert_eq!(failed.package.as_deref(), Some("lactose-renderer"));
        assert_eq!(failed.word, "FAILED, 2 message(s)");
        let sources: Vec<&str> = failed.heard.iter().map(|line| source_of(line)).collect();
        assert_eq!(sources, ["Validation", "Driver", "log"]);
        assert_eq!(report.entries[5].package, None);
        let fields = debug_fields(report.capabilities.as_deref().unwrap()).unwrap();
        assert_eq!(
            fields[1],
            ("queues".into(), "QueueLayout { compute: Own, present: Shared }".into())
        );
        assert_eq!(fields[2], ("compute_groups".into(), "[1, 2, 3]".into()));
        assert_eq!(debug_fields("no fields"), None);
        assert!(gate_report("driver: moltenvk\nlayer: x\n").unwrap_err().contains("`failed`"));
        let stray = format!("{}a line of nothing\n", gate_text(&root, &sdk));
        assert!(gate_report(&stray).unwrap_err().contains("no entry"));
    }

    /// Section 4's four contents under the file's own header, and no directory of the
    /// machine in it: the SDK's is `<sdk>`, the repository's relative, the home's `~`.
    #[test]
    fn a_conformance_file_has_section_4_s_contents_and_no_path_of_the_machine() {
        let home = std::env::temp_dir().join("home-of-someone");
        let root = home.join("repository");
        let sdk = home.join("VulkanSDK").join("1.4.363.1").join("macOS");
        let report = gate_report(&gate_text(&root, &sdk)).unwrap();
        let cut =
            Cut { root: root.clone(), sdk: Some(sdk), home: Some(home.clone()), ..Cut::default() };
        let header = ConformanceHeader {
            variant: "moltenvk".into(),
            machine: "apple-m1".into(),
            date: "2026-11-26".into(),
            cpu: "Apple M1".into(),
            os: "macos 27.2.1".into(),
            arch: "aarch64",
            commit: "0123456789ab".into(),
            command: "cargo xtask measure rhi-conformance".into(),
            ran: "cargo xtask gpu --driver moltenvk --only vulkan".into(),
            load: Load::Averages { before: "1.0".into(), after: "2.0".into() },
            adapter: None,
            device: vec![
                ("Device".into(), "Apple M1, vendor 0x106b, device 0x1b020207".into()),
                (
                    "Driver".into(),
                    "MoltenVK 1.4.2, driver version 0.2.2210, `--driver moltenvk`".into(),
                ),
                ("Vulkan".into(), "the device's API 1.4.357, the instance's 1.4.363".into()),
                ("Loader".into(), "the Vulkan SDK 1.4.363.1's".into()),
            ],
        };
        let m = find("rhi-conformance").unwrap();
        let text = conformance_markdown(m, &header, &report, &cut);
        assert!(text.starts_with("# rhi-conformance under moltenvk, apple-m1, 2026-11-26\n"));
        for expected in [
            "| Adapter | Apple M1, the loader's first device (no `--adapter`) |",
            "| Device | Apple M1, vendor 0x106b, device 0x1b020207 |",
            "| Driver | MoltenVK 1.4.2, driver version 0.2.2210, `--driver moltenvk` |",
            "| Vulkan | the device's API 1.4.357, the instance's 1.4.363 |",
            "| Loader | the Vulkan SDK 1.4.363.1's |",
            "| Device info | `DeviceInfo { backend: \"vulkan\", adapter: \"Apple M1\", driver: \"MoltenVK 1.4.2\" }` |",
            "| Validation | VK_LAYER_KHRONOS_validation 1.4.363 of the Vulkan SDK 1.4.363.1, library \
             `<sdk>/lib/libVkLayer_khronos_validation.dylib`, loaded from the implicit layer path \
             alone, no loader or layer settings file in reach: \
             `VK_KHRONOS_VALIDATION_VALIDATE_CORE=true`, `MTL_DEBUG_LAYER=1`, \
             `VK_QUEUE_THREAD_DEFAULT_TIMEOUT=60` |",
            "`VK_IMPLICIT_LAYER_PATH=target/gpu/layers`",
            "`VK_DRIVER_FILES=<sdk>/share/vulkan/icd.d/MoltenVK_icd.json`",
            "| Load average | 1.0 before, 2.0 after |",
            "## Cases run\n\n6 entries, the gate's `failed: 2`: 3 passed; 1 skipped, a case of a \
             check the null backend alone makes; 2 FAILED.",
            "| `lactose-renderer` | `device::a_case` | FAILED, 2 message(s) |",
            "| `lactose-rhi-vulkan` | `conformance::address_is_read_in_a_shader` | passed; set for \
             it alone, `VK_KHRONOS_VALIDATION_GPUAV_POST_PROCESS_DESCRIPTOR_INDEXING=false`; \
             skipped in part, a read past 4 GiB |",
            "| `queues` | `QueueLayout { compute: Own, present: Shared }` |",
            "- `device::canary_core_validation_reports_a_wrong_layout`: passed\n  - `message: \
             Message { source: Validation, severity: Error, id: \"VUID-vkCmdDraw-None-09600\", \
             text: \"expects VkImage 0x14 in <sdk>/x\" }`",
            "- `device::canary_gpu_assisted_validation_reports_a_read_past_a_buffer`: FAILED",
            "| `Validation`: the layer's, through the debug messenger | 1 |",
            "| `Driver`: the driver's, through the debug messenger | 1 |",
            "| The driver's or Metal's own log, on standard error | 1 |",
        ] {
            assert!(text.contains(expected), "{expected}\nin\n{text}");
        }
        assert!(!text.contains(&*home.to_string_lossy()), "{text}");
        assert!(!text.contains("retrying") && !text.contains("ended with"), "{text}");
        assert!(!text.contains("| Driver | `--driver"), "{text}");
        let other = ConformanceHeader { adapter: Some(part("M2")), ..header.clone() };
        let text = conformance_markdown(m, &other, &report, &cut);
        let row = "| Adapter | Apple M1, whose name does not contain `M2`: not the device \
                   `--adapter M2` chose |";
        assert!(text.contains(row), "{text}");
        let given = ConformanceHeader { adapter: Some(whole("Apple M1")), ..header };
        let text = conformance_markdown(m, &given, &report, &cut);
        assert!(text.contains("| Adapter | Apple M1, chosen by `--adapter Apple M1` |"));
        let bare = ConformanceHeader { device: Vec::new(), ..given };
        let text = conformance_markdown(m, &bare, &report, &cut);
        assert!(text.contains("| Driver | `--driver moltenvk` |"), "{text}");
        // Outside every named directory, an absolute path in a message is left as the layer
        // wrote it: the message is the record. A value is cut to its file name.
        let other = std::env::temp_dir().join("elsewhere").join("icd.json");
        assert_eq!(cut.value(&other.to_string_lossy()), ".../icd.json");
    }

    /// `--all` runs `rhi-conformance` last, and it is a measurement on a device.
    #[test]
    fn rhi_conformance_runs_last_and_on_a_device() {
        let all = parse(&["--all"]).unwrap();
        assert_eq!(all.selected.last().map(|m| m.name), Some("rhi-conformance"));
        assert!(find("rhi-conformance").unwrap().run.on_device());
        assert!(!find("rhi-conformance").unwrap().run.cut_by_short());
        assert!(parse(&["rhi-conformance", "--no-device"]).is_err());
    }

    pub(super) fn sample_header() -> Header {
        Header {
            measurement: find("tick-100k").unwrap(),
            part: None,
            variant: None,
            label: None,
            machine: "apple-m1".into(),
            date: "2026-11-15".into(),
            short: true,
            cpu: "Apple M1".into(),
            os: "macos 14.6".into(),
            arch: "aarch64",
            topology: Some((4, 4)),
            workers: "1 and 4".into(),
            commit: "0123456789ab-dirty".into(),
            profile: "release",
            command: "cargo xtask measure tick-100k --short".into(),
            ran: "LACTOSE_MEASURE_SHORT=1 cargo nextest run".into(),
            load: Load::Averages { before: "1.0 2.0 3.0".into(), after: "2.0 2.0 3.0".into() },
            notes: Vec::new(),
            cut: Cut::default(),
        }
    }

    #[test]
    fn a_result_file_opens_with_the_header() {
        let header = sample_header();
        let figures = vec![("t1_us".to_owned(), "1.5".to_owned())];
        let text = markdown(&header, &figures, "measure: t1_us 1.5\n");
        for expected in [
            "# tick-100k, apple-m1, 2026-11-15, short run",
            "| CPU | Apple M1 (macos 14.6, aarch64) |",
            "| Topology | 4 performance + 4 efficiency cores, as the executor detected them |",
            "| Workers | 1 and 4 |",
            "| Commit | `0123456789ab-dirty` |",
            "| Profile | release |",
            "| Load average | 1.0 2.0 3.0 before, 2.0 2.0 3.0 after |",
            "| `t1_us` | 1.5 |",
        ] {
            assert!(text.contains(expected), "{expected} in\n{text}");
        }
        let value: serde_json::Value = serde_json::from_str(&json(&header, &figures)).unwrap();
        assert_eq!(value["figures"]["t1_us"], serde_json::json!(1.5));
        assert_eq!(value["topology"]["performance"], serde_json::json!(4));
        assert_eq!(value["short"], serde_json::json!(true));
        let windows = Header { load: Load::Idle(Ok(93.25)), ..header.clone() };
        assert!(markdown(&windows, &[], "").contains("| Processor idle | 93.2% over the run |"));
        let value: serde_json::Value = serde_json::from_str(&json(&windows, &figures)).unwrap();
        assert_eq!(value["load"]["processor_idle_percent"], serde_json::json!(93.25));
        let why = idle_share("97\r\n", 1.64).unwrap_err();
        let short = Header { load: Load::Idle(Err(why)), ..header };
        assert!(markdown(&short, &[], "").contains(
            "| Processor idle | unavailable: the run took 1.6 s, and the sampler printed only its \
             first sample, which is dropped, in it |"
        ));
        let value: serde_json::Value = serde_json::from_str(&json(&short, &figures)).unwrap();
        assert_eq!(value["load"]["processor_idle_percent"], serde_json::Value::Null);
    }

    /// A label is in the first line and under a key of its own; a file without one has neither,
    /// so that the measurements that had none write what they wrote.
    #[test]
    fn a_labelled_file_says_so_in_its_first_line_and_another_is_as_it_was() {
        let bare = sample_header();
        let figures = [("a".to_owned(), "1".to_owned())];
        let first =
            |header: &Header| markdown(header, &figures, "").lines().next().map(str::to_owned);
        assert_eq!(first(&bare).as_deref(), Some("# tick-100k, apple-m1, 2026-11-15, short run"));
        assert!(!json(&bare, &figures).contains("label"));
        let labelled = Header { label: Some("a part".into()), variant: Some("metal"), ..bare };
        assert_eq!(
            first(&labelled).as_deref(),
            Some("# tick-100k under metal, apple-m1, 2026-11-15, short run (a part)")
        );
        let value: serde_json::Value = serde_json::from_str(&json(&labelled, &figures)).unwrap();
        assert_eq!(value["label"], serde_json::json!("a part"));
    }

    #[test]
    fn a_shell_line_quotes_what_needs_it() {
        let args: Vec<String> =
            ["nextest", "-E", "test(=a::b)"].iter().map(|a| (*a).to_owned()).collect();
        assert_eq!(
            shell_line(&[(SHORT_VAR, "1".to_owned())], "cargo", &args),
            "LACTOSE_MEASURE_SHORT=1 cargo nextest -E 'test(=a::b)'"
        );
    }

    /// Review r1 of layer-windows, N3: a home of `/` cut every slash of a message, and a
    /// directory that begins a sibling's name cut that name in two.
    #[test]
    fn a_directory_is_cut_where_it_starts_a_path_alone() {
        let cut =
            Cut { root: PathBuf::from("/r"), home: Some(PathBuf::from("/")), ..Cut::default() };
        assert_eq!(cut.text("expects VkImage in a/b/c"), "expects VkImage in a/b/c");
        let cut = Cut {
            root: PathBuf::from("/h/repo"),
            sdk: Some(PathBuf::from("/h/sdk")),
            home: Some(PathBuf::from("/h")),
            ..Cut::default()
        };
        assert_eq!(
            cut.text("`/h/repo/target`, `/h/repository`, `/h/sdk/lib`, /h, /x/h/repo, (/h/a)"),
            "`./target`, `~/repository`, `<sdk>/lib`, ~, /x/h/repo, (~/a)"
        );
        // The end of a sentence, an address, and a name that goes on with a dot.
        assert_eq!(
            cut.text("in /h. In /h/repo.\nfile:///h/a, /h.old/a, /h/repo.git, x//h"),
            "in ~. In ..\nfile://~/a, /h.old/a, ~/repo.git, x//h"
        );
        // macOS's two names of a directory, each as a run is given it.
        for given in ["/tmp/x", "/private/tmp/x"] {
            let cut = Cut { given: vec![PathBuf::from(given)], ..Cut::default() };
            assert_eq!(
                cut.text("/tmp/x/a, /private/tmp/x/a, file:///private/tmp/x/a, /y/tmp/x"),
                ".../x/a, .../x/a, file://.../x/a, /y/tmp/x"
            );
        }
        let cut = Cut { given: vec![PathBuf::from("/private/other")], ..Cut::default() };
        assert_eq!(cut.text("/other, /private/other"), "/other, .../other");
    }

    /// A run's output directory and its build's target directory are cut from every line of
    /// both files, wherever each is: milestone 3's record had both cut by hand. The places a
    /// checkout has stay relative to the repository.
    #[test]
    fn the_output_and_the_target_directory_are_cut_from_every_line_of_a_file() {
        let machine = std::env::temp_dir().join(format!("xtask-cut-{}", std::process::id()));
        let root = machine.join("someone").join("repository");
        let files = |out: PathBuf, target_dir: PathBuf| {
            let workspace = Workspace { cargo: "cargo".into(), root: root.clone(), target_dir };
            let inside = out.strip_prefix(&root).unwrap_or(&out).display().to_string();
            let target = workspace.target_dir.display().to_string();
            let mut header = sample_header();
            header.command = format!("cargo xtask measure tick-100k --out {inside}");
            header.ran = format!("LACTOSE_GPU_SHADERS={target}/measure/shaders cargo nextest");
            header.notes = vec![("Environment".to_owned(), format!("`VK_LAYER_PATH={target}`"))];
            header.cut = Cut::new(&workspace, &out, Some(machine.join("someone")));
            let figures = [("pack".to_owned(), format!("{target}/tmp/content.pack"))];
            let output =
                format!("panicked at {}/a.rs, wrote {}/b.md\n", root.display(), out.display());
            fs::create_dir_all(&out).unwrap();
            let written = write(&out, &header, &figures, &output).unwrap();
            written.iter().map(|file| fs::read_to_string(file).unwrap()).collect::<Vec<_>>()
        };
        let named = |text: &str, whole: &[&str], left: &[&str]| {
            // What follows a directory that is cut stays as the host writes it.
            let text = text.replace('\\', "/");
            for expected in whole {
                assert!(text.contains(expected), "{expected} in\n{text}");
            }
            for path in left {
                assert!(!text.contains(path), "{path} in\n{text}");
            }
        };
        let own = std::process::id().to_string();

        // Both outside the repository, one in the other.
        let elsewhere = machine.join("elsewhere");
        let cut = files(elsewhere.join("build").join("files"), elsewhere.join("build"));
        let left = [own.as_str(), "elsewhere", "someone"];
        named(
            &cut[0],
            &[
                "--out .../files",
                "LACTOSE_GPU_SHADERS=.../build/measure/shaders",
                "VK_LAYER_PATH=.../build`",
                "| `pack` | .../build/tmp/content.pack |",
                "panicked at ./a.rs, wrote .../files/b.md",
            ],
            &left,
        );
        named(&cut[1], &[".../build/tmp/content.pack", ".../files"], &left);

        // Both inside it, where the command names the output's relative to it.
        let trees = root.join(".trees").join("one");
        let cut = files(root.join("drafts").join("run").join("files"), trees.join("target"));
        let left = [own.as_str(), "someone", ".trees", "drafts"];
        named(&cut[0], &["--out .../files", "VK_LAYER_PATH=.../target`", ".../files/b.md"], &left);
        named(&cut[1], &[".../target/tmp/content.pack", ".../files"], &left);

        // A checkout's own.
        let cut = files(root.join(RESULTS), root.join("target"));
        let left = [own.as_str(), "someone", "..."];
        named(&cut[0], &["VK_LAYER_PATH=./target`", "wrote ./docs/results/b.md"], &left);
        fs::remove_dir_all(&machine).unwrap();
    }

    /// Review r1 of layer-windows, N4: a driver's line it wrote indented failed the case and
    /// was left out of the file's count of other messages by source.
    #[test]
    fn an_indented_driver_line_is_counted_under_the_driver_s_log() {
        let ended = vulkan::Ended {
            succeeded: true,
            status: "exit status: 0".into(),
            stdout: "running 1 test\ntest conformance::a_case ... a_case: passed\nok\n".into(),
            stderr: "  [mvk-warn] an indented warning\n".into(),
            killed_at: None,
        };
        let verdict = vulkan::judge_ended("conformance::a_case", &ended, None, false);
        let entry =
            vulkan::entry("lactose-rhi-vulkan", "conformance::a_case", &[], &verdict, &ended);
        let text = format!(
            "driver: moltenvk\nshaders: s\nlayer: l\ninherited and cleared: none\n\
             environment:\ncanaries: none heard\nfailed: 1\n{entry}"
        );
        let report = gate_report(&text).unwrap();
        assert!(report.entries[0].word.starts_with("FAILED, 1 line(s)"), "{entry}");
        assert_eq!(report.entries[0].heard, ["  [mvk-warn] an indented warning"]);
        assert_eq!(source_of(&report.entries[0].heard[0]), "log");
    }

    /// Review fix1, n2: a `vulkaninfo` that did not run, ran past its deadline or failed
    /// refuses the run, as one that lists a layer or prints no list does; only a clean list
    /// is read.
    #[test]
    fn a_run_is_refused_where_vulkaninfo_does_not_show_its_layers() {
        let ended = |succeeded: bool, stdout: &str, killed: bool| {
            Ok(vulkan::Ended {
                succeeded,
                status: if succeeded { "exit status: 0" } else { "exit status: 1" }.to_owned(),
                stdout: stdout.to_owned(),
                stderr: String::new(),
                killed_at: killed.then_some(VULKANINFO_DEADLINE),
            })
        };
        // No layer listed, then the device the fixture reports.
        let clean = format!("Layers:\n=======\n{VULKANINFO}");
        let clean = clean.as_str();
        let missing = std::io::Error::new(std::io::ErrorKind::NotFound, "not found");
        let refused = |result: Result<VulkanInfo, String>| result.unwrap_err();
        assert!(refused(listed_info(Err(missing))).starts_with("`vulkaninfo` did not run"));
        assert!(refused(listed_info(ended(true, clean, true))).contains("ran past"));
        assert_eq!(
            refused(listed_info(ended(false, clean, false))),
            "`vulkaninfo` ended with exit status: 1"
        );
        let listed = "Layers: count = 1\n=================\nVK_LAYER_KHRONOS_validation \
                      (Khronos Validation Layer) Vulkan version 1.4.363, layer version 1:\n";
        assert!(refused(listed_info(ended(true, listed, false))).contains("VK_LAYER_KHRONOS"));
        assert!(refused(listed_info(ended(true, "no list", false))).contains("no list"));
        let info = listed_info(ended(true, clean, false)).unwrap();
        assert_eq!(info, vulkaninfo(VULKANINFO));
        let notes =
            DeviceSetting { driver: "moltenvk", sdk_version: None, environment: Vec::new(), info };
        let validation =
            device_notes(&notes, None).into_iter().find(|(name, _)| name == "Validation");
        let validation = validation.unwrap().1;
        assert!(validation.contains("`vulkaninfo` under the same environment lists none"));
        assert!(validation.contains("no loader settings file in reach"));
    }

    /// The instance layers of `vulkaninfo`'s full output and of `--summary`, cut from the
    /// SDK 1.4.363.1's `vulkaninfo` under MoltenVK on the M1: none under the measured
    /// environment, and the SDK's explicit layers with `VK_LAYER_PATH` at them.
    #[test]
    fn vulkaninfo_s_instance_layers_read_from_either_output() {
        let none = "\tVK_MVK_macos_surface                   : extension revision 3\n\n\
                    Layers:\n=======\nPresentable Surfaces:\n=====================\n\
                    GPU id : 0 (Apple M1) [VK_EXT_metal_surface]:\n";
        assert_eq!(instance_layers(none), Some(Vec::new()));
        let some = "Layers: count = 2\n=================\n\
                    VK_LAYER_KHRONOS_profiles (Khronos Profiles layer) Vulkan version 1.4.363, \
                    layer version 1:\n\tLayer Extensions: count = 1\n\
                    \t\tVK_EXT_layer_settings : extension revision 2\n\tDevices: count = 1\n\
                    \t\tGPU id = 0 (Apple M1)\n\n\
                    VK_LAYER_KHRONOS_validation (Khronos Validation Layer) Vulkan version \
                    1.4.363, layer version 1:\n\tLayer Extensions: count = 0\n\n\
                    Presentable Surfaces:\n=====================\n";
        let names = ["VK_LAYER_KHRONOS_profiles", "VK_LAYER_KHRONOS_validation"];
        assert_eq!(instance_layers(some), Some(names.map(str::to_owned).to_vec()));
        let summary = "Instance Layers: count = 1\n--------------------------\n\
                       VK_LAYER_KHRONOS_validation Khronos Validation Layer 1.4.363  version 1\n\n\
                       Devices:\n========\n";
        assert_eq!(instance_layers(summary), Some(vec![names[1].to_owned()]));
        let empty = "Instance Layers:\n----------------\n\nDevices:\n========\n";
        assert_eq!(instance_layers(empty), Some(Vec::new()));
        // A count the lines do not hold, or no section, is no list this reads.
        assert_eq!(instance_layers(&some.replace("count = 2", "count = 3")), None);
        assert_eq!(instance_layers("Devices:\n========\n"), None);
    }
}
