//! `cargo xtask`: the command line over the checks in the library.
//!
//! Findings go to standard output, one `path: message` line each, and nothing else does, so
//! the output can be fed to a problem matcher. Progress and summaries go to standard error.
//! The exit status is 0 for no findings, 1 for findings and 2 when a check could not run;
//! `gpu --client` exits 3 where the screen is locked: before it builds anything, having run
//! nothing, or before a client run, having run nothing more, where the runs the lock kept from
//! running are its only failures.
//! `heavy` is not a check: it prints only progress to standard error, and exits with the
//! status of the program it runs, or 2 when it could not run it. `group` is not a check
//! either: it prints one line of cargo arguments to standard output, and exits with 2,
//! printing nothing there, when the groups do not divide the workspace.
//!
//! Every cargo command this binary runs is `--locked`, as is the `cargo xtask` alias itself:
//! a check never rewrites `Cargo.lock`, and fails if it is out of date. The one exception is
//! the online step of `vendor`, which resolves the lock of a manifest it writes under the
//! target directory, never the workspace's.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::io;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::{self, Command, ExitCode, Stdio};
use std::time::Instant;

use lactose_xtask::harness::{self, Dirs, stand_in};
use lactose_xtask::heavy;
use lactose_xtask::measure;
use lactose_xtask::policy::Policy;
use lactose_xtask::repo::Files;
use lactose_xtask::scene;
use lactose_xtask::slang;
use lactose_xtask::tiers::TierFile;
use lactose_xtask::vendor::{self, Repository};
use lactose_xtask::vulkan;
use lactose_xtask::workspace::{Workspace, cargo_metadata, load_metadata};
use lactose_xtask::{
    Finding, POLICY_FILE, TIER_FILE, boundary, check_groups, features, miri, test_targets, tiers,
};

const USAGE: &str = "\
cargo xtask <command>

  tiers                      check every crate dependency against crate-tiers.toml
  boundary                   check the boundary lint files and everything that could switch
                             them off, the unsafe policy, READMEs, the boundary dependency
                             allowlist, the x86-64-v3 pin, that the nightly Miri
                             entries of each split package run its tests once each, that
                             each package builds its integration tests as one binary and
                             is in one check group, and that ci.yml's check job runs
                             every group
  group <name>               print the cargo arguments (`-p <package>` each) that select the
                             packages of a CI check job's group, once the groups divide the
                             workspace
  features [--package <p>]…  require agreeing boundary feature trees, per CI platform, across
                             the shipped binaries and the harness packages (or across the
                             named packages): identical across shipped binaries, the same
                             features for every package a harness package shares with them
  vendor [--offline]         prove each crate built from vendor/ is its patch applied to its
                             record, the patch within the rule of section 8.2, the record
                             the crates.io archive's, and the upstream versions free of
                             advisories
  sour matrix                print the SOUR mode matrix
  sour run <selection> [--emit <file>] [--release]
                             run simulation tests under SOUR and compare world hashes;
                             <selection> is --pr, --nightly or --mode <name>…;
                             --emit writes the baseline hashes for `sour compare`;
                             --release builds the tests with the release profile and
                             writes to target/sour-release
  sour compare <ref> <file>  compare two emitted hash files (architecture mode)
  sour self-test             prove the SOUR runner on its stand-in simulations
  heavy [--slots <n>] -- <program> [<arg>…]
                             run the program once it holds one of <n> machine-wide slots
                             (default 2, the same for every caller on the machine), and
                             exit with its status
  measure (--all | <name>…) [--short] [--no-device] [--driver <name>] [--adapter <name>]
          [--out <dir>]
                             run the milestone measurements and write each one's result
                             files to docs/results (or <dir>); --short cuts repetitions
                             and marks the files as short; --no-device leaves out those
                             on a Vulkan device, which run with no layer under --driver
                             (moltenvk on macOS, system elsewhere) on --adapter (the
                             loader's first); the names are in docs/results/README.md
  slang                      install the pinned Slang release under the target directory,
                             from tools/cook/slang.toml, and print its slangc's path
  scene <name> <dir>         write the sources of the test scene <name> under <dir>, by
                             running lactose-scene-gen's binary (tools/scene-gen/README.md)
  gpu [--driver <name>] [--adapter <name>] [--only <metal|vulkan>] [--gpu-assisted]
      [--cooked <dir>] [--client]
                             cook the engine shaders, or with --cooked take the code
                             `ricotta --code` wrote to <dir> (Metal step alone); on macOS
                             make a Metal pipeline state from each under Metal's
                             validation; then run every device test under the pinned
                             Vulkan validation layer and the named driver (lavapipe,
                             moltenvk, kosmickrisp or system, whose device --adapter
                             names), with GPU-assisted validation for --gpu-assisted;
                             with no --driver, on macOS, under moltenvk then kosmickrisp,
                             or kosmickrisp alone with --gpu-assisted; with --client,
                             then the release client on a window under each driver's
                             environment, as shipped, with each present lagged,
                             given an adapter no device has, and over two cooked
                             scenes whose last frames it holds to the reference, the
                             second the walk's, exiting 3 where the screen locked and
                             nothing else failed
  help                       print this text

Findings are printed as `path: message`. Exit status: 0 clean, 1 findings, 2 could not run,
3 the screen locked for `gpu --client`.";

/// The package that holds the stand-in tests of `sour self-test`: this one.
const STAND_IN_PACKAGE: &str = env!("CARGO_PKG_NAME");
/// The integration test target that holds them.
const STAND_IN_TARGET: &str = "harness_stand_in";
/// The target directory of the self-test's nested build, inside the workspace's own. The
/// nested build compiles this package again, and must not write over the binary that is
/// running it (Windows refuses, and elsewhere it races).
const SELF_TEST_TARGET_DIR: &str = "xtask-self-test";

/// What a command produced: findings, or the reason it could not run.
type Checked = Result<Vec<Finding>, String>;

/// Everything a command reads, gathered once.
struct Context {
    cargo: String,
    root: PathBuf,
    target_dir: PathBuf,
    workspace: Workspace,
    tiers: TierFile,
    policy: Policy,
}

impl Context {
    /// Loads the workspace that contains the working directory and makes its root the
    /// working directory, so every relative path below is relative to the repository.
    fn load() -> Result<Self, String> {
        // Cargo sets `CARGO` for the binaries it runs.
        let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
        let metadata = load_metadata(&cargo, Path::new("."))?;
        let root = PathBuf::from(&metadata.root);
        env::set_current_dir(&root).map_err(|e| format!("{}: {e}", root.display()))?;
        Ok(Self {
            cargo,
            target_dir: PathBuf::from(metadata.target_dir),
            workspace: metadata.workspace,
            tiers: TierFile::parse(&read(TIER_FILE)?)?,
            policy: Policy::parse(&read(POLICY_FILE)?)?,
            root,
        })
    }

    fn harness_dirs(&self) -> Dirs {
        Dirs { root: self.root.clone(), out: self.target_dir.join("sour") }
    }

    /// Runs `cargo nextest run` over `packages` with `vars` set. Its output goes to standard
    /// error, which keeps standard output for findings.
    fn nextest(
        &self,
        packages: &[String],
        extra: &[&str],
        vars: &[(&'static str, String)],
    ) -> Result<(), String> {
        let mut command = Command::new(&self.cargo);
        command.args(["nextest", "run", "--locked", "--no-tests=fail"]);
        for package in packages {
            command.args(["--package", package]);
        }
        let status = command
            .args(extra)
            .envs(vars.iter().map(|(name, value)| (name, value)))
            .stdout(Stdio::from(io::stderr()))
            .status()
            .map_err(|e| format!("cannot run `cargo nextest run`: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("`cargo nextest run` ended with {status}"))
        }
    }

    /// The finding for a simulation that no harness package covers, and whether the harness
    /// has nothing to run. With nothing to run and nothing to report, says so.
    fn harness_coverage(&self) -> (Vec<Finding>, bool) {
        let packages = &self.policy.harness_packages;
        let findings = harness::unlisted_simulation(&self.workspace, packages);
        if packages.is_empty() && findings.is_empty() {
            eprintln!(
                "sour: no harness packages are listed under [harness] in {POLICY_FILE} (no \
                 simulation exists yet), so there is nothing to run or compare; \
                 `cargo xtask sour self-test` proves the runner"
            );
        }
        (findings, packages.is_empty())
    }
}

fn read(path: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (name, checked) = match args[..] {
        [] | ["help" | "--help" | "-h"] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        ["tiers"] => ("tiers", check_tiers()),
        ["boundary"] => ("boundary", check_boundary()),
        ["features", ref rest @ ..] => ("features", check_features(rest)),
        ["vendor", ref rest @ ..] => ("vendor", check_vendor(rest)),
        ["sour", "matrix"] => {
            print_matrix();
            return ExitCode::SUCCESS;
        }
        ["sour", "run", ref rest @ ..] => ("sour", harness_run(rest)),
        ["sour", "compare", reference, file] => ("sour", harness_compare(reference, file)),
        ["sour", "self-test"] => ("sour", harness_self_test()),
        ["heavy", ref rest @ ..] => match heavy(rest) {
            // The program's own status, which on Windows may not fit an `ExitCode`.
            Ok(code) => process::exit(code),
            Err(message) => ("heavy", Err(message)),
        },
        ["measure", ref rest @ ..] => ("measure", run_measurements(rest)),
        ["slang"] => match install_slang() {
            Ok(slangc) => {
                println!("{}", slangc.display());
                return ExitCode::SUCCESS;
            }
            Err(message) => ("slang", Err(message)),
        },
        ["gpu", ref rest @ ..] => ("gpu", run_gpu(rest)),
        ["scene", scene, dir] => ("scene", write_scene(scene, dir).map(|()| Vec::new())),
        ["group", name] => match group_arguments(name) {
            Ok(arguments) => {
                println!("{arguments}");
                return ExitCode::SUCCESS;
            }
            Err(message) => ("group", Err(message)),
        },
        _ => ("xtask", Err(format!("unrecognised arguments `{}`\n\n{USAGE}", args.join(" ")))),
    };
    match checked {
        Ok(findings) if findings.is_empty() => {
            eprintln!("{name}: ok");
            ExitCode::SUCCESS
        }
        Ok(findings) => {
            for finding in &findings {
                println!("{finding}");
            }
            eprintln!("{name}: {} finding(s)", findings.len());
            ExitCode::from(1)
        }
        Err(message) => {
            eprintln!("{name}: {message}");
            ExitCode::from(2)
        }
    }
}

/// Runs the measurements; writes files, never findings. Not a check: a failed measurement
/// is reported once the others have run.
fn run_measurements(args: &[&str]) -> Checked {
    let options = measure::parse(args)?;
    let context = Context::load()?;
    let workspace = measure::Workspace {
        cargo: context.cargo,
        root: context.root,
        target_dir: context.target_dir,
    };
    let written = measure::run(&workspace, &options)?;
    eprintln!("measure: {} file(s) written", written.len());
    Ok(Vec::new())
}

fn check_tiers() -> Checked {
    let context = Context::load()?;
    Ok(tiers::check(&context.tiers, &context.workspace))
}

fn check_boundary() -> Checked {
    let context = Context::load()?;
    let files = Files::load(&context.root)?;
    let mut findings = boundary::check(&context.tiers, &context.policy, &context.workspace, &files);
    findings.extend(miri::check(&context.policy, &context.workspace, &files));
    findings.extend(test_targets::check(&context.policy, &context.workspace, &files));
    findings.extend(check_groups::check(&context.policy, &context.workspace));
    findings.extend(check_groups::check_workflow(&context.policy, &files));
    Ok(findings)
}

/// Writes the sources of the test scene `scene` under `dir`, taken against the working
/// directory before the context makes the workspace's root the working directory.
fn write_scene(scene: &str, dir: &str) -> Result<(), String> {
    let dir = std::path::absolute(dir).map_err(|e| format!("{dir}: {e}"))?;
    let context = Context::load()?;
    scene::write(&context.cargo, &context.root, scene, &dir)
}

/// Installs the pinned Slang release under the target directory and returns its `slangc`.
fn install_slang() -> Result<PathBuf, String> {
    let context = Context::load()?;
    let pin = slang::Pin::parse(&read(slang::PIN_FILE)?)?;
    slang::install(&pin, &context.target_dir)
}

/// The engine's Slang sources, which `gpu` cooks.
const SHADERS: &str = "shaders";
/// The device tests the Vulkan step runs: each package, its test target (`None` for its
/// library's unit tests) and the prefix of the names taken, whose ignored tests are the ones
/// that need a device. The library's are its `canary` module's, the thread-safety canary,
/// whose unlocked driver call no safe call can make, and its `swapchain` module's, which
/// inject what no safe call makes (an acquire semaphore's reuse, a present fence that never
/// signals, a failed `resize`, a present the driver refuses) or watch what none reports (a
/// present's walk left undecided, a driver swapchain kept for a submit an encoder dropped
/// while unwinding left pending). The render graph's and the renderer's are their `device`
/// modules'. The client's are the measurements on a device that `cargo xtask measure` runs
/// with no layer, here run short under the validators, their figures discarded, and its
/// `recovery::vulkan::` module, the recovery's cases on a Vulkan device. The terrain's are its
/// `device` module's, the drawn terrain against its reference and the draw's time, run short.
const DEVICE_TESTS: [(&str, Option<&str>, &str); 10] = [
    ("lactose-rhi-vulkan", None, "canary::"),
    ("lactose-rhi-vulkan", None, "swapchain::"),
    ("lactose-rhi-vulkan", Some("integration"), ""),
    ("lactose-render-graph", Some("integration"), "device::"),
    ("lactose-renderer", Some("integration"), "device::"),
    ("lactose-app-client", Some("integration"), "extract::"),
    ("lactose-app-client", Some("integration"), "upload::"),
    ("lactose-app-client", Some("integration"), "gpu::"),
    ("lactose-app-client", Some("integration"), "recovery::vulkan::"),
    ("lactose-terrain", Some("integration"), "device::"),
];

/// The device tests the Metal step runs, each package with its test target and the prefix of
/// the names taken, as [`DEVICE_TESTS`]: every ignored test of `lactose-rhi-metal`'s one
/// integration binary (D150), which holds the canaries, then of its library, whose tests read
/// the device's own objects; then the render graph's and the renderer's `device` modules,
/// which run on native Metal where [`METAL_BACKEND`] says so; then the client's
/// `recovery::metal::` module, whose losses are the GPU watchdog's; then the terrain's `device`
/// module, which runs on native Metal as the renderer's does. Each needs a Metal device of the
/// required set.
const METAL_TESTS: [(&str, Option<&str>, &str); 6] = [
    ("lactose-rhi-metal", Some("integration"), ""),
    ("lactose-rhi-metal", None, ""),
    ("lactose-render-graph", Some("integration"), "device::"),
    ("lactose-renderer", Some("integration"), "device::"),
    ("lactose-app-client", Some("integration"), "recovery::metal::"),
    ("lactose-terrain", Some("integration"), "device::"),
];

/// The variable and value by which the Metal step's processes ask the device tests of a crate
/// that runs on more than one backend for native Metal; the Vulkan step clears the variable
/// (`vulkan::CLEARED`).
const METAL_BACKEND: (&str, &str) = ("LACTOSE_GPU_BACKEND", "metal");

/// The device tests that the Metal step runs a second time, under API validation alone, after
/// their binary's pass under both validators, each with the index in [`METAL_TESTS`] of its
/// binary: shader validation serialises the GPU's work, which hides a hazard a missing fence
/// or wait leaves, and slows what a test times. Of `lactose-rhi-metal`'s integration binary:
/// the lagging writers whose readers a fence, a refusal or the queue's order hold back
/// (decision 5.18 of the milestone 3 plan), a point signalled after lagging work (verification
/// row 184), the GPU time of work of a known length, and that of a frame another queue's work
/// overlapped, which shader validation runs after it. Of the renderer's: the cull at each
/// station, whose workgroup memory a compiler that moves a read past a barrier races, a race
/// shader validation hides (`crates/renderer/README.md`, "The scene's shader interface"), and
/// the band's loop on Metal, in which no filler may overlap a frame, an overlap shader
/// validation's serialising cannot show (decision 5.17 of the milestone 3 plan), and a held
/// frame's skinning, which reads its own region's palettes while the host writes the next
/// region's, a slot rewritten while a pending frame reads it. Of the terrain's: the held frame,
/// whose copy reads a staging slot the host would write again if the slot were freed before the
/// frame's point (`crates/terrain/README.md`, "No frame in flight reads a write"). And, since
/// `lactose-rhi-metal` neither opens nor writes a binary archive under shader validation, every
/// test that has something to show of one: the suite's cases of the pipeline cache, that
/// crate's own of the archive and of the files it goes through, and the renderer's pipelines
/// made cold and warm (`crates/rhi-metal/README.md`, "The pipeline cache").
const METAL_API_ALONE: &[(usize, &str)] = &[
    (0, "conformance::declared_reader_follows_a_lagging_writer"),
    (0, "conformance::indirect_draw_reads_indices_and_arguments_a_lagging_dispatch_wrote"),
    (0, "conformance::indirect_draw_reads_indices_and_arguments_a_dispatch_of_its_submit_wrote"),
    (0, "device::aliases_of_one_block_follow_a_lagging_writer"),
    (0, "device::a_pending_frame_samples_its_slot_as_recorded"),
    (0, "device::a_point_is_reached_only_after_the_lagging_work_before_it"),
    (0, "device::gpu_time_reads_work_of_a_known_length"),
    (0, "device::gpu_time_reads_none_for_a_frame_the_other_queue_overlapped"),
    (0, "conformance::sealed_cache_round_trips"),
    (0, "conformance::cache_corrupt_truncated_or_foreign_starts_empty"),
    (0, "conformance::warm_cache_hits_every_stage"),
    (0, "archive::a_second_process_finds_every_pipeline_of_a_good_archive"),
    (0, "archive::a_draw_that_shares_a_stage_is_written_with_the_archive_it_was_added_to"),
    (
        0,
        "archive::a_damaged_foreign_or_truncated_cache_leaves_the_pipelines_built_from_the_metallib",
    ),
    (0, "archive::an_archive_metal_refuses_starts_the_cache_empty"),
    (0, "archive::threads_make_pipelines_while_another_serialises_the_archive"),
    (1, "archive::tests::the_copy_is_made_new_and_removed_once_the_archive_is_made"),
    (1, "archive::tests::a_descriptor_is_used_under_the_lock_and_names_no_archive_after"),
    (1, "archive::tests::a_write_that_fails_leaves_the_next_one_every_pipeline"),
    (
        1,
        "archive::tests::an_archive_metal_fails_to_write_does_not_take_the_place_of_the_one_looked_in",
    ),
    (1, "archive::tests::an_archives_errors_name_no_path"),
    (1, "archive::tests::bytes_that_fail_a_check_and_a_directory_others_can_reach_make_no_copy"),
    (3, "device::cull::each_station_draws_the_references_triangles"),
    (3, "device::cull::no_filler_overlaps_a_frame_of_the_filled_loop"),
    (3, "device::skin::a_held_frame_skins_its_own_region_s_palettes"),
    (3, "device::lighting::the_pipelines_are_made_at_load_cold_and_warm"),
    (5, "device::a_pending_frame_copies_its_staging_slot_as_staged"),
];

/// The client binary `gpu --client` runs.
const CLIENT: &str = "lactose-app-client";

/// How long each of `gpu --client`'s runs of the client presents, in seconds, from its
/// first frame.
const CLIENT_SECONDS: u32 = 5;

/// The passes each present adds in `gpu --client`'s lagged run under `driver`
/// (`--extra-present-passes`), set on the M1 under each driver's validators so that calls
/// begin with their oldest read pending (`README.md`, "GPU runs"). The other drivers take
/// KosmicKrisp's, the heavier: no runner of theirs presents to a window.
fn client_lag(driver: vulkan::Driver) -> u32 {
    match driver {
        vulkan::Driver::MoltenVk => 100,
        vulkan::Driver::KosmicKrisp | vulkan::Driver::Lavapipe | vulkan::Driver::System => 200,
    }
}

/// The passes each present adds in `gpu --client`'s lagged run in the Metal step, on the
/// Metal backend under both of Metal's validators, set on the M1 as [`client_lag`]'s are: more
/// passes make fewer calls and do not raise the count of those that find a read pending.
const METAL_CLIENT_LAG: u32 = 100;

/// The scene `gpu --client`'s run over cooked packs draws, of `tools/scene-gen`: criterion
/// 1(c)'s of the milestone 3 plan.
const CLIENT_SCENE: &str = "reduced";

/// The ID of [`CLIENT_SCENE`]'s one region, which the client is told to join, and how many
/// instances the region places, each of which the run must show (`tools/scene-gen/README.md`).
const CLIENT_REGION: (&str, usize) = ("12845299639868734099", 64);

/// The scene `gpu --client`'s run of the walk draws, of `tools/scene-gen`: criterion 5(b) of the
/// milestone 3 plan.
const WALK_SCENE: &str = "walkers";

/// The ID of [`WALK_SCENE`]'s region the crowd is in, which the client is told to join, and how
/// many walkers its last frame must be held to.
const WALK_REGION: (&str, usize) = ("17464060706807557751", 256);

/// The status `gpu --client` exits with where the screen is locked: before it builds anything,
/// having run nothing, or before a client run, having run nothing more, where the client runs
/// the lock kept from running are the run's only failures ([`locked_alone`]). No window
/// presents then, so a run would show nothing of the present side.
const SCREEN_LOCKED: i32 = 3;

/// A failed step of `gpu`: what failed, and whether all of it is client runs a locked screen
/// kept from running.
#[derive(Debug)]
struct Failed {
    text: String,
    locked: bool,
}

impl From<String> for Failed {
    fn from(text: String) -> Self {
        Self { text, locked: false }
    }
}

/// Whether `failures`, the failed steps of a `gpu` run, are all client runs a locked screen
/// kept from running, so that the run exits [`SCREEN_LOCKED`] rather than as failed.
fn locked_alone(failures: &[Failed]) -> bool {
    !failures.is_empty() && failures.iter().all(|failed| failed.locked)
}

/// What `gpu` was asked to run.
struct GpuArgs<'a> {
    /// The drivers of the Vulkan step, one after the other; the Metal step's report is named
    /// for the first.
    drivers: Vec<vulkan::Driver>,
    adapter: Option<&'a str>,
    cooked: Option<&'a str>,
    metal: bool,
    vulkan: bool,
    validators: vulkan::Validators,
    /// Whether each step runs the release client on a window after its device tests: the
    /// Metal step on the Metal backend, the Vulkan step on the Vulkan backend under its driver.
    client: bool,
}

impl<'a> GpuArgs<'a> {
    fn parse(args: &[&'a str]) -> Result<Self, String> {
        let usage = || {
            "expected `[--driver <lavapipe|moltenvk|kosmickrisp|system>] [--adapter <name>] \
             [--only <metal|vulkan>] [--gpu-assisted] [--cooked <dir>] [--client]`"
                .to_owned()
        };
        let mut parsed = Self {
            drivers: Vec::new(),
            adapter: None,
            cooked: None,
            metal: cfg!(target_os = "macos"),
            vulkan: true,
            validators: vulkan::Validators::Plain,
            client: false,
        };
        let mut rest = args;
        while let [flag, ref tail @ ..] = *rest {
            rest = match (flag, tail) {
                ("--driver", [name, tail @ ..]) if parsed.drivers.is_empty() => {
                    parsed.drivers.push(vulkan::Driver::of(name).ok_or_else(usage)?);
                    tail
                }
                ("--adapter", [name, tail @ ..]) => {
                    // An empty name is a part of every adapter's, so it would choose none.
                    if name.is_empty() || parsed.adapter.replace(name).is_some() {
                        return Err("`--adapter` takes one name, given once, and not an empty \
                                    one"
                        .to_owned());
                    }
                    tail
                }
                ("--cooked", [dir, tail @ ..]) => {
                    parsed.cooked = Some(dir);
                    tail
                }
                ("--only", ["metal", tail @ ..]) => {
                    parsed.vulkan = false;
                    tail
                }
                ("--only", ["vulkan", tail @ ..]) => {
                    parsed.metal = false;
                    tail
                }
                ("--gpu-assisted", tail) => {
                    parsed.validators = vulkan::Validators::GpuAssisted;
                    tail
                }
                ("--client", tail) if !parsed.client => {
                    parsed.client = true;
                    tail
                }
                _ => return Err(usage()),
            };
        }
        if parsed.drivers.is_empty() {
            // The M1's gate: both drivers, MoltenVK's run under Metal's validation and
            // KosmicKrisp's without. GPU-assisted validation fails in MoltenVK's SPIRV-Cross,
            // so its form runs under KosmicKrisp alone.
            if !cfg!(target_os = "macos") {
                return Err(format!("{}: on this host, name the driver", usage()));
            }
            parsed.drivers = match parsed.validators {
                vulkan::Validators::Plain => vulkan::MACOS_GATE.to_vec(),
                vulkan::Validators::GpuAssisted => vulkan::MACOS_GATE
                    .into_iter()
                    .filter(|driver| driver.takes_gpu_assisted())
                    .collect(),
            };
        }
        if parsed.adapter.is_some() && parsed.drivers != [vulkan::Driver::System] {
            return Err("`--adapter` selects a device under `--driver system` alone".to_owned());
        }
        if parsed.cooked.is_some() && parsed.vulkan {
            // The code another runner cooked is MSL and metallibs; the Vulkan step takes the
            // whole cooked shaders this host's cook writes.
            return Err("`--cooked` takes the Metal step alone: add `--only metal`".to_owned());
        }
        if parsed.metal && !cfg!(target_os = "macos") {
            return Err("the Metal step runs on macOS".to_owned());
        }
        if !parsed.metal && !parsed.vulkan {
            return Err("no step to run".to_owned());
        }
        if parsed.client && parsed.cooked.is_some() {
            // The client reads the whole cooked shaders this host's cook writes.
            return Err(
                "`--client` runs on the shaders this host cooks: drop `--cooked`".to_owned()
            );
        }
        Ok(parsed)
    }
}

/// `gpu [--driver <name>] [--adapter <name>] [--only <metal|vulkan>] [--gpu-assisted]
/// [--cooked <dir>] [--client]`: cooks the engine's shaders with the pinned Slang, or takes
/// the code another runner cooked to `<dir>`, then runs the Metal step on macOS and the
/// Vulkan step under the named driver, or under each of the M1's gate with none, the client's
/// runs in each step for `--client` (`README.md`, "GPU runs"). Each step writes its report to
/// `target/gpu/` and to standard error, and every step runs before a failure of any fails
/// the run; where the client runs a locked screen kept from running are its only failures, it
/// exits [`SCREEN_LOCKED`].
fn run_gpu(args: &[&str]) -> Checked {
    let args = GpuArgs::parse(args)?;
    if args.client {
        exit_if_locked()?;
    }
    let context = Context::load()?;
    let pin = slang::Pin::parse(&read(slang::PIN_FILE)?)?;
    let out = context.target_dir.join("gpu");
    fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let chosen = chosen_adapters(&args, |driver| {
        let pin = vulkan::Pin::parse(&read(vulkan::PIN_FILE)?)?;
        let sdk = vulkan::sdk(&pin, &context.target_dir)?;
        measure::listing(driver, &sdk, &vulkan::no_layer_dir(&out)?)
    })?;
    let (code, cooked_by) = match args.cooked {
        Some(dir) => (PathBuf::from(dir), format!("cooked elsewhere, in {dir}")),
        None => (cook_engine_shaders(&context, &pin, &out)?, format!("Slang {}", pin.version)),
    };
    let client = if args.client {
        cook_client_scenes(&context, &out)?;
        Some(build_client(&context)?)
    } else {
        None
    };
    let mut failures = Vec::new();
    if args.metal {
        failures.extend(
            run_metal(
                &context,
                args.drivers[0].name(),
                [&code, &out],
                &cooked_by,
                args.cooked.is_none(),
                client.as_deref(),
            )
            .err(),
        );
    }
    if args.vulkan {
        for &driver in &args.drivers {
            let client = client.as_deref();
            failures.extend(
                run_vulkan(&context, &args, driver, &chosen, client, &cooked_by, &out).err().map(
                    |failed| Failed {
                        text: format!("under {}: {}", driver.name(), failed.text),
                        ..failed
                    },
                ),
            );
        }
    }
    if failures.is_empty() {
        return Ok(Vec::new());
    }
    let text: Vec<&str> = failures.iter().map(|failed| failed.text.as_str()).collect();
    if locked_alone(&failures) {
        eprintln!("gpu: {}", text.join("\n"));
        process::exit(SCREEN_LOCKED);
    }
    Err(text.join("\n"))
}

/// The device `--adapter` chooses under each driver `gpu`'s Vulkan step runs, before
/// anything runs: of those `listing` lists under it, `vulkaninfo`'s with no layer
/// ([`measure::listed_choice`]). None where no adapter is named or the Vulkan step does not
/// run.
fn chosen_adapters(
    args: &GpuArgs<'_>,
    mut listing: impl FnMut(vulkan::Driver) -> Result<vulkan::Ended, String>,
) -> Result<Vec<(vulkan::Driver, measure::Chosen)>, String> {
    let Some(asked) = args.adapter.filter(|_| args.vulkan) else {
        return Ok(Vec::new());
    };
    // A name two devices' names contain chooses the loader's first, which no run's
    // `DeviceInfo` line could tell from the one meant.
    args.drivers
        .iter()
        .map(|&driver| {
            let chosen = listing(driver).and_then(|listed| measure::listed_choice(&listed, asked));
            chosen
                .map(|chosen| (driver, chosen))
                .map_err(|why| format!("under {}: {why}", driver.name()))
        })
        .collect()
}

/// The device of `chosen`, [`chosen_adapters`]'s, that the Vulkan step under `driver` is held
/// to, where `--adapter` names one ([`measure::held`]).
///
/// # Errors
///
/// `--adapter` names an adapter and none was chosen under `driver`.
fn driver_choice<'c>(
    chosen: &'c [(vulkan::Driver, measure::Chosen)],
    driver: vulkan::Driver,
    args: &GpuArgs<'_>,
) -> Result<Option<&'c measure::Chosen>, String> {
    let found = chosen.iter().find(|(by, _)| *by == driver).map(|(_, chosen)| chosen);
    measure::held(args.adapter, found)
}

/// The Metal step: makes a Metal pipeline state from each cooked MSL and metallib, through
/// the Swift script run by the command line tools' `swift`, its canaries first; then runs the
/// device tests of `lactose-rhi-metal` ([`run_metal_tests`]) where the step cooked the
/// shaders itself (`cooked_here`) and the script's device is of the backend's required set
/// ([`metal_tests_skipped`]); then, given the release `client`, where the tests ran, its runs
/// on a window on the Metal backend ([`run_client_arms`]): plain, lagged, given an adapter no
/// device has, over the cooked scene and walking over another. The driver selects nothing here;
/// it is recorded. Its report is
/// `<out>/<driver>-metal.txt`, and a failure of the script fails the step before its tests
/// run; failed client runs that a locked screen kept from running alone make the step's
/// failure [`Failed::locked`].
fn run_metal(
    context: &Context,
    driver: &str,
    [code, out]: [&Path; 2],
    cooked_by: &str,
    cooked_here: bool,
    client: Option<&Path>,
) -> Result<(), Failed> {
    let root = &context.root;
    eprintln!("gpu: the Metal step, under driver {driver}, with Metal's validation on");
    // The canaries first, each in a process of its own: a layer that did not load reports
    // nothing. API validation's aborts the process; shader validation's lets it complete.
    // What each said, as it wrote it, is recorded: the wording differs between Xcodes.
    let mut heard = Vec::with_capacity(vulkan::METAL_CANARIES.len());
    for (canary, phrasings, aborts) in vulkan::METAL_CANARIES {
        let run = vulkan::metal_step(root, &["--canary", canary])?;
        match vulkan::said(phrasings, &run.stderr) {
            Some(says) if run.status.success() != aborts => {
                heard.push(format!("{canary} `{says}`"));
            }
            _ => {
                return Err(format!(
                    "Metal {canary} validation's canary yielded none of `{}`, so the layer is \
                     not listening: it ended with {}:\n{}",
                    phrasings.join("`, `"),
                    run.status,
                    run.stderr
                )
                .into());
            }
        }
    }
    let step = vulkan::metal_step(root, &[&code.to_string_lossy()])?;
    eprint!("{}", step.stdout);
    // Every line on standard error counts (decision 5.10), but the layers' own two.
    let counted: Vec<&str> = step
        .stderr
        .lines()
        .filter(|line| !vulkan::METAL_BANNERS.iter().any(|on| line.ends_with(on)))
        .collect();
    let file = out.join(format!("{driver}-metal.txt"));
    let mut written = format!(
        "driver: {driver}\ncode: {cooked_by}\nvalidation: api and shader, canaries {}\n{}messages: \
         {}\n{}",
        heard.join(", "),
        step.stdout,
        counted.len(),
        counted.iter().map(|line| format!("{line}\n")).collect::<String>()
    );
    let write =
        |written: &str| fs::write(&file, written).map_err(|e| format!("{}: {e}", file.display()));
    if !step.status.success() || !counted.is_empty() {
        write(&written)?;
        return Err(format!(
            "the Metal step ended with {} and {} message(s) on standard error:\n{}",
            step.status,
            counted.len(),
            counted.join("\n")
        )
        .into());
    }
    let skipped = if cooked_here {
        metal_tests_skipped(&step.stdout)?
    } else {
        Some(
            "the code was cooked on another runner, and the step holds no cooked shaders"
                .to_owned(),
        )
    };
    if let Some(why) = skipped {
        written.push_str(&format!("tests: {}, not run: {why}\n", metal_packages()));
        if client.is_some() {
            written.push_str(&format!("{CLIENT}: not run: {why}\n"));
        }
        write(&written)?;
        eprintln!("gpu: the Metal step's device tests are not run: {why}");
        eprintln!("gpu: the report is {}", file.display());
        return Ok(());
    }
    let shaders = root.join(out).join("shaders");
    let (mut lines, mut failed) = run_metal_tests(context, &shaders)?;
    let mut locked = 0;
    if let Some(binary) = client {
        let dir = root.join(out).join("client");
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let arms = client_arms(METAL_CLIENT_LAG);
        let dirs = [shaders.as_path(), dir.as_path()];
        locked =
            run_client_arms(binary, ClientUnder::Metal, dirs, None, arms, &mut lines, &mut failed)?;
    }
    written.push_str(&format!(
        "tests: {}\nfailed: {}\n{}",
        metal_packages(),
        failed.len(),
        lines.concat()
    ));
    write(&written)?;
    eprintln!("gpu: the report is {}", file.display());
    if failed.is_empty() {
        return Ok(());
    }
    Err(Failed {
        text: format!(
            "{} device test(s) or client run(s) of the Metal step failed: {}",
            failed.len(),
            failed.join(", ")
        ),
        locked: locked == failed.len(),
    })
}

/// Why the Metal step runs no device test, read from the `device:` line of the script's
/// `stdout`, or `None` where it runs them: a device without argument buffers tier 2, the
/// Metal 3 family or an Apple GPU family is one `MetalDevice::new` refuses, as the hosted
/// runners' paravirtual device is (verification row 188), and the step records that it ran
/// none. The script's device is the first `MTLCopyAllDevices` lists and the tests' the
/// system's default, one device on a Mac of one GPU.
///
/// # Errors
/// The script printed no `device:` line of the form its `--device` prints.
fn metal_tests_skipped(stdout: &str) -> Result<Option<String>, String> {
    let facts = stdout
        .lines()
        .find_map(|line| line.strip_prefix("device: "))
        .ok_or("the Metal script printed no `device:` line")?;
    let field = |name: &str| {
        facts
            .rsplit(", ")
            .find_map(|part| part.strip_prefix(name))
            .ok_or(format!("the Metal script's device line `{facts}` has no `{name}`"))
    };
    let lacks: Vec<&str> = [
        (field("argument buffers tier ")? != "2", "argument buffers tier 2"),
        (field("Apple family ")? == "none", "an Apple GPU family"),
        (field("Metal 3 ")? != "yes", "the Metal 3 family"),
    ]
    .into_iter()
    .filter_map(|(lacking, what)| lacking.then_some(what))
    .collect();
    if lacks.is_empty() {
        return Ok(None);
    }
    Ok(Some(format!(
        "the device ({facts}) lacks {}, which lactose-rhi-metal requires",
        lacks.join(" and ")
    )))
}

/// The packages of [`METAL_TESTS`], each once, for the report.
fn metal_packages() -> String {
    let mut packages: Vec<&str> = METAL_TESTS.iter().map(|(package, ..)| *package).collect();
    packages.dedup();
    packages.join(", ")
}

/// The device tests of the Metal step: every ignored test of each binary of [`METAL_TESTS`]
/// that its prefix takes, in a process of its own, on the system's default Metal device,
/// under both validators, the first binary's canaries first ([`vulkan::METAL_API_CANARY`],
/// [`vulkan::METAL_CANARY`]) and each of [`METAL_API_ALONE`] again after its binary's pass,
/// under API validation alone ([`metal_test_command`]). Each reads the suite's cooked
/// `shaders` and is judged by decision 5.10's rule ([`vulkan::judge_metal`]). Returns the
/// report's entries and the tests that failed; a canary or a test of [`METAL_API_ALONE`] its
/// binary does not hold is one.
fn run_metal_tests(
    context: &Context,
    shaders: &Path,
) -> Result<(Vec<String>, Vec<String>), String> {
    let bin = context.target_dir.join("gpu").join("bin");
    let mut lines = Vec::new();
    let mut failed = Vec::new();
    for (at, (package, target, prefix)) in METAL_TESTS.into_iter().enumerate() {
        let binary = vulkan::test_binary(&context.cargo, &context.root, &bin, package, target)?;
        let tests = match taken(vulkan::ignored_tests(&binary)?, (package, target, prefix)) {
            Ok(tests) => tests,
            Err(why) => {
                eprintln!("gpu: {why}");
                lines.push(format!("{package}: FAILED, {why}\n"));
                failed.push(why);
                continue;
            }
        };
        let order = metal_order(at, &tests);
        let ran = Ran { package, binary: &binary, tests: &tests, shaders };
        run_metal_binary(&ran, order, &mut lines, &mut failed)?;
    }
    Ok((lines, failed))
}

/// The tests of `held`, a binary's ignored tests, that an entry of [`DEVICE_TESTS`] or
/// [`METAL_TESTS`] takes by its prefix; or, where it takes none, the failure that names the
/// entry: a module renamed or a binary emptied would otherwise pass its step with nothing run.
fn taken(
    held: Vec<String>,
    (package, target, prefix): (&str, Option<&str>, &str),
) -> Result<Vec<String>, String> {
    let tests: Vec<String> = held.into_iter().filter(|test| test.starts_with(prefix)).collect();
    if tests.is_empty() {
        let target = target.map_or_else(|| "library".to_owned(), |target| format!("`{target}`"));
        return Err(format!(
            "{package}'s {target} test binary holds no ignored test named from `{prefix}`, and its \
             entry of the step would run nothing"
        ));
    }
    Ok(tests)
}

/// A test binary of the Metal step: its package, its path, the tests of it the step takes, and
/// the cooked shaders they read.
struct Ran<'a> {
    package: &'a str,
    binary: &'a Path,
    tests: &'a [String],
    shaders: &'a Path,
}

/// Runs `order`'s tests of `ran`'s binary, adding each one's entry to `lines` and each that
/// failed to `failed`.
fn run_metal_binary(
    ran: &Ran<'_>,
    order: Vec<(vulkan::MetalValidators, &str)>,
    lines: &mut Vec<String>,
    failed: &mut Vec<String>,
) -> Result<(), String> {
    let Ran { package, binary, tests, shaders } = *ran;
    for (validators, test) in order {
        if !tests.iter().any(|held| held == test) {
            let why = format!("a test the Metal step names {package}'s binary does not hold");
            lines.push(format!("{test}: FAILED, {why}\n"));
            eprintln!("gpu: {test}: {why}");
            failed.push(test.to_owned());
            continue;
        }
        let mut command = metal_test_command(binary, test, validators, shaders);
        let ended = vulkan::run_bounded(&mut command, vulkan::DEADLINE)
            .map_err(|e| format!("cannot run {}: {e}", binary.display()))?;
        let verdict = vulkan::judge_metal(test, &ended, validators);
        let under = match validators {
            vulkan::MetalValidators::Both => package.to_owned(),
            vulkan::MetalValidators::ApiAlone => format!("{package}, API validation alone,"),
        };
        let entry = vulkan::entry(&under, test, &[], &verdict, &ended);
        if verdict.failure.is_some() {
            eprint!("gpu: {entry}{}", vulkan::output(test, &ended));
            failed.push(test.to_owned());
        }
        lines.push(entry);
    }
    Ok(())
}

/// The order the Metal step runs the `tests` of the binary at `index` in [`METAL_TESTS`] in,
/// each with its validators: the first binary's API validation canary, then its shader
/// validation canary, then every other test, under both; then each of [`METAL_API_ALONE`]
/// of that binary, under API validation alone. Each canary and each of [`METAL_API_ALONE`] is
/// named whether `tests` holds it or not, so that a run without it fails.
fn metal_order(index: usize, tests: &[String]) -> Vec<(vulkan::MetalValidators, &str)> {
    let canaries: &[&str] =
        if index == 0 { &[vulkan::METAL_API_CANARY.0, vulkan::METAL_CANARY.0] } else { &[] };
    let both = canaries
        .iter()
        .copied()
        .chain(tests.iter().map(String::as_str).filter(|test| !canaries.contains(test)))
        .map(|test| (vulkan::MetalValidators::Both, test));
    let alone = METAL_API_ALONE
        .iter()
        .filter(|(at, _)| *at == index)
        .map(|(_, test)| (vulkan::MetalValidators::ApiAlone, *test));
    both.chain(alone).collect()
}

/// The process of the Metal step's device test `test` of `binary`, under `validators`, with the
/// cooked `shaders`, on the system's default device: an inherited adapter's name is cleared, and
/// each variable that would turn on a validator it runs without.
fn metal_test_command(
    binary: &Path,
    test: &str,
    validators: vulkan::MetalValidators,
    shaders: &Path,
) -> Command {
    let mut command = Command::new(binary);
    validators
        .apply(&mut command)
        .env_remove("LACTOSE_GPU_ADAPTER")
        .env("LACTOSE_GPU_SHADERS", shaders)
        .env(METAL_BACKEND.0, METAL_BACKEND.1)
        .args(["--exact", test, "--ignored", "--nocapture", "--test-threads", "1"])
        .stdin(Stdio::null());
    command
}

/// The Vulkan step: every device test of [`DEVICE_TESTS`] in a process of its own, under the
/// pinned layer and `driver`, on the device of `chosen`, [`chosen_adapters`]'s, it is held to
/// ([`driver_choice`]) by [`DEVICE_INFO_TEST`]'s `DeviceInfo` line ([`kept_device`]), each
/// with the settings of its own the validators give it (`Validators::test_settings`) and
/// judged by decision 5.10's rule; the run's validators' canaries first; then, given the
/// release `client`, its runs on a window ([`run_client`]): plain, lagged, given an adapter no
/// device has, over the cooked scene and walking over another ([`ClientArm`]).
/// Its report is `<out>/<driver>-vulkan[-gpu-assisted].txt`, and a failed test or run fails
/// the run, a client run among them that a locked screen kept from running, the lock read
/// before each and again after it: such runs alone make the step's failure
/// [`Failed::locked`].
fn run_vulkan(
    context: &Context,
    args: &GpuArgs<'_>,
    driver: vulkan::Driver,
    chosen: &[(vulkan::Driver, measure::Chosen)],
    client: Option<&Path>,
    cooked_by: &str,
    out: &Path,
) -> Result<(), Failed> {
    let chosen = driver_choice(chosen, driver, args)?;
    let pin = vulkan::Pin::parse(&read(vulkan::PIN_FILE)?)?;
    let sdk = vulkan::sdk(&pin, &context.target_dir)?;
    let [layers, no_layers] = vulkan::layer_dirs(&sdk, &context.root.join(out))?;
    let shaders = context.root.join(out).join("shaders");
    let run = vulkan::Run::environment(
        driver,
        &sdk,
        [&layers, &no_layers, &shaders],
        args.validators,
        chosen.map(|chosen| chosen.asked.as_str()),
    )?;
    // The device tests run in the repository's root, the working directory.
    run.refuse_overrides(&context.root)?;
    let form = match args.validators {
        vulkan::Validators::Plain => "",
        vulkan::Validators::GpuAssisted => "-gpu-assisted",
    };
    eprintln!(
        "gpu: the Vulkan step, under driver {}{form}, with the layer {}{}",
        driver.name(),
        pin.version,
        if run.metal { " and Metal's validation" } else { "" }
    );
    let mut lines = Vec::new();
    let mut failed = Vec::new();
    let mut heard = Vec::new();
    let mut answered = Vec::new();
    let mut held = Vec::new();
    let mut locked = 0;
    let mut reported = false;
    let bin = context.target_dir.join("gpu").join("bin");
    for (package, target, prefix) in DEVICE_TESTS {
        let binary = vulkan::test_binary(&context.cargo, &context.root, &bin, package, target)?;
        let tests = match taken(vulkan::ignored_tests(&binary)?, (package, target, prefix)) {
            Ok(tests) => tests,
            Err(why) => {
                eprintln!("gpu: {why}");
                lines.push(format!("{package}: FAILED, {why}\n"));
                failed.push(why);
                continue;
            }
        };
        held.extend(tests.iter().cloned());
        // The run's canaries first: a layer that did not load reports nothing, and every
        // verdict after would pass for clean.
        let canaries = &run.canaries;
        let order = canaries
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| tests.iter().any(|test| test == name))
            .chain(tests.iter().map(String::as_str).filter(|test| !vulkan::is_canary(test)));
        for test in order {
            let expected = canaries.iter().find(|(name, _)| *name == test).map(|(_, ids)| *ids);
            let mut command = test_command(&run, args.validators, &binary, test);
            let ended = vulkan::run_bounded(&mut command, vulkan::DEADLINE)
                .map_err(|e| format!("cannot run {}: {e}", binary.display()))?;
            let text = ended.text();
            let verdict = vulkan::judge_ended(test, &ended, expected, run.metal);
            if let Some((kept, refused)) = kept_device(test, &text, chosen) {
                lines.extend(kept);
                reported = true;
                if let Some(why) = refused {
                    eprintln!("gpu: {test}: {why}");
                    lines.push(format!("{test}: FAILED, {why}\n"));
                    failed.push(format!("{test} (not the adapter's device)"));
                }
            }
            if expected.is_some() && verdict.failure.is_none() {
                answered.push(test.to_owned());
                heard.push(match &verdict.said {
                    Some(said) if said.starts_with("skipped, ") => format!("{test} {said}"),
                    _ => format!("{test} heard {}", verdict.messages.len() + verdict.reports.len()),
                });
            }
            let entry = test_entry(package, test, &command, &verdict, &ended);
            if verdict.failure.is_some() {
                eprint!("gpu: {entry}{}", vulkan::output(test, &ended));
                failed.push(test.to_owned());
            }
            lines.push(entry);
        }
    }
    if let (Some(chosen), false) = (chosen, reported) {
        let why = format!(
            "no test binary holds {DEVICE_INFO_TEST}, by which the step is held to \
                           the adapter `--adapter {}` names",
            chosen.asked
        );
        eprintln!("gpu: {why}");
        lines.push(format!("{DEVICE_INFO_TEST}: FAILED, {why}\n"));
        failed.push(format!("{DEVICE_INFO_TEST} (not run)"));
    }
    // Decision 5.10's "one case for each validator" holds of the run, not of the test
    // binary: a listed canary the binaries do not hold, or that ran and was not heard, fails.
    for (canary, _) in &run.canaries {
        if !answered.iter().any(|test| test == canary) && !failed.iter().any(|test| test == canary)
        {
            lines.push(format!("{canary}: FAILED, a listed canary no test binary holds\n"));
            eprintln!("gpu: {canary}: a listed canary no test binary holds");
            failed.push((*canary).to_owned());
        }
    }
    // A test given settings of its own that no binary holds was renamed or moved, and its
    // settings would reach no process.
    for test in unheld_alone(args.validators, &held) {
        lines.push(format!(
            "{test}: FAILED, a test given settings of its own no test binary holds\n"
        ));
        eprintln!("gpu: {test}: a test given settings of its own no test binary holds");
        failed.push(test.to_owned());
    }
    if let Some(binary) = client {
        let dir = context.root.join(out).join("client");
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        run.refuse_overrides(&dir)?;
        let arms = client_arms(client_lag(driver));
        let under = ClientUnder::Vulkan(&run, driver);
        locked += run_client_arms(
            binary,
            under,
            [&shaders, &dir],
            chosen,
            arms,
            &mut lines,
            &mut failed,
        )?;
    }
    let file = out.join(format!("{}-vulkan{form}.txt", driver.name()));
    let settings: String =
        run.set.iter().map(|(name, value)| format!("  {name}={value}\n")).collect();
    let cleared = if run.cleared.is_empty() { "none".to_owned() } else { run.cleared.join(", ") };
    let written = format!(
        "driver: {}\nshaders: {cooked_by}\nlayer: {} {} of the Vulkan SDK {}, library {}\n\
         inherited and cleared: {cleared}\nenvironment:\n{settings}canaries: {}\nfailed: {}\n{}",
        driver.name(),
        "VK_LAYER_KHRONOS_validation",
        pin.api_version,
        pin.version,
        sdk.library.display(),
        if heard.is_empty() { "none heard".to_owned() } else { heard.join(", ") },
        failed.len(),
        lines.concat()
    );
    fs::write(&file, written).map_err(|e| format!("{}: {e}", file.display()))?;
    eprintln!("gpu: the report is {}", file.display());
    vulkan_verdict(&failed, locked)
}

/// The process of the device test `test` of `binary` under `run`, with the settings the run's
/// `validators` give it beyond the run's ([`vulkan::Validators::test_settings`]).
fn test_command(
    run: &vulkan::Run,
    validators: vulkan::Validators,
    binary: &Path,
    test: &str,
) -> Command {
    let own = validators.test_settings(test);
    let mut command = Command::new(binary);
    // A measurement among them runs short: its figures under the validators mean nothing, and
    // the full run's repetitions would only cost time.
    run.apply(&mut command)
        .envs(own.iter().copied())
        .env(measure::SHORT_VAR, "1")
        .args(["--exact", test, "--ignored", "--nocapture", "--test-threads", "1"])
        .stdin(Stdio::null());
    command
}

/// The report's entry of the device test `test` of `package` that ran as `command`
/// ([`vulkan::entry`]), whose settings of its own are read from `command`
/// ([`vulkan::set_alone`]), so that it states what the process was given.
fn test_entry(
    package: &str,
    test: &str,
    command: &Command,
    verdict: &vulkan::Verdict,
    ended: &vulkan::Ended,
) -> String {
    let own = vulkan::set_alone(command);
    vulkan::entry(package, test, &own, verdict, ended)
}

/// Each test that `validators` give settings of their own and that is not among the tests
/// `held` the step's binaries list.
fn unheld_alone(validators: vulkan::Validators, held: &[String]) -> Vec<&'static str> {
    validators.tests_set_alone().filter(|test| !held.iter().any(|held| held == test)).collect()
}

/// The device test whose `DeviceInfo` and `Capabilities` lines the Vulkan step's report keeps.
const DEVICE_INFO_TEST: &str = "device_reports_its_driver_and_sends_nothing_when_clean";

/// What the Vulkan step keeps of the device test `test` that printed `text`, where it is
/// [`DEVICE_INFO_TEST`]: its `DeviceInfo` and `Capabilities` lines for the report and, where
/// `--adapter` chose the device `chosen`, why the test ran on another or logged none
/// ([`measure::logged_refusal`]). Every device test runs in a process of its own under the
/// step's one environment, so this test's device is each one's, and the step fails on it.
fn kept_device(
    test: &str,
    text: &str,
    chosen: Option<&measure::Chosen>,
) -> Option<(Vec<String>, Option<String>)> {
    if !test.ends_with(DEVICE_INFO_TEST) {
        return None;
    }
    let kept = text
        .lines()
        .filter(|line| line.starts_with("DeviceInfo") || line.starts_with("Capabilities"))
        .map(|line| format!("{line}\n"))
        .collect();
    Some((kept, chosen.and_then(|chosen| measure::logged_refusal(text, chosen))))
}

/// The Vulkan step's verdict on `failed`, its failed tests and runs, the last `locked` of
/// which are client runs a locked screen kept from running.
fn vulkan_verdict(failed: &[String], locked: usize) -> Result<(), Failed> {
    if failed.is_empty() {
        return Ok(());
    }
    Err(Failed {
        text: format!(
            "{} device test(s) or client run(s) failed decision 5.10's rule: {}",
            failed.len(),
            failed.join(", ")
        ),
        locked: locked == failed.len(),
    })
}

/// Exits with [`SCREEN_LOCKED`], having printed why, where the screen is locked: `gpu
/// --client`'s check before it builds anything.
///
/// # Errors
///
/// The screen's state cannot be read.
fn exit_if_locked() -> Result<(), String> {
    if screen_locked()? {
        eprintln!("gpu: the screen is locked, so no window presents: no client run");
        process::exit(SCREEN_LOCKED);
    }
    Ok(())
}

/// Whether the console session's screen is locked: on macOS as [`locked_in`] reads the
/// registry's root; elsewhere never.
fn screen_locked() -> Result<bool, String> {
    if !cfg!(target_os = "macos") {
        return Ok(false);
    }
    let output = Command::new("ioreg")
        .args(["-n", "Root", "-d1", "-a"])
        .output()
        .map_err(|e| format!("cannot run ioreg: {e}"))?;
    if !output.status.success() {
        return Err(format!("ioreg ended with {}", output.status));
    }
    Ok(locked_in(&String::from_utf8_lossy(&output.stdout)))
}

/// Whether the property list `ioreg -n Root -d1 -a` printed says the console's screen is
/// locked: the `CGSSessionScreenIsLocked` of the session of `IOConsoleUsers` whose
/// `kCGSSessionOnConsoleKey` is true, a key absent while it is not locked. Another session's,
/// one switched away from, is not read. Where no session is on the console, the list absent or
/// empty or every session's key false, as at the login window, no window of the run's
/// presents either, and the screen counts as locked.
fn locked_in(plist: &str) -> bool {
    const USERS: &str = "<key>IOConsoleUsers</key>";
    let users = plist.find(USERS).map_or("", |at| &plist[at + USERS.len()..]).trim_start();
    // The array's sessions hold no container of their own, so each ends at a `</dict>`.
    let sessions = users
        .strip_prefix("<array>")
        .map_or("", |rest| rest.split_once("</array>").map_or(rest, |(sessions, _)| sessions));
    sessions
        .split("</dict>")
        .find(|session| flag(session, "kCGSSessionOnConsoleKey") == Some(true))
        .is_none_or(|session| flag(session, "CGSSessionScreenIsLocked") == Some(true))
}

/// The boolean that `key` holds in the property list `dict`, where it holds one.
fn flag(dict: &str, key: &str) -> Option<bool> {
    let key = format!("<key>{key}</key>");
    let value = dict[dict.find(&key)? + key.len()..].trim_start();
    if value.starts_with("<true/>") {
        Some(true)
    } else if value.starts_with("<false/>") {
        Some(false)
    } else {
        None
    }
}

/// Builds the release client and returns its path.
fn build_client(context: &Context) -> Result<PathBuf, String> {
    eprintln!("gpu: building the release {CLIENT}");
    let status = Command::new(&context.cargo)
        .args(["build", "--locked", "--release", "-p", CLIENT, "--bin", CLIENT])
        .status()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    if !status.success() {
        return Err(format!("the build of {CLIENT} ended with {status}"));
    }
    Ok(context.target_dir.join("release").join(format!("{CLIENT}{}", env::consts::EXE_SUFFIX)))
}

/// Writes the sources of [`CLIENT_SCENE`] and of [`WALK_SCENE`] and cooks each into a pack of
/// its own directory, [`client_packs`]`(<out>/client)` and [`walk_packs`]`(<out>/client)`, each
/// emptied first, the second with the pack of the scene's assets no source holds beside it: what
/// the client's runs over cooked packs mount, under every driver.
fn cook_client_scenes(context: &Context, out: &Path) -> Result<(), String> {
    let dir = context.root.join(out).join("client");
    let sources = dir.join("sources");
    cook_scene(context, CLIENT_SCENE, [&sources, &client_packs(&dir)])?;
    let packs = walk_packs(&dir);
    cook_scene(context, WALK_SCENE, [&dir.join("walk").join("sources"), &packs])?;
    let pack = packs.join(format!("{WALK_SCENE}-sim.pack"));
    scene::pack(&context.cargo, &context.root, WALK_SCENE, &pack)
}

/// Writes the sources of `scene` into the first of `dirs` and cooks them into the one pack of
/// the second, both emptied first.
fn cook_scene(context: &Context, scene: &str, [sources, packs]: [&Path; 2]) -> Result<(), String> {
    for dir in [sources, packs] {
        match fs::remove_dir_all(dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{}: {e}", dir.display()));
            }
            _ => fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?,
        }
    }
    eprintln!("gpu: cooking the scene `{scene}`");
    scene::write(&context.cargo, &context.root, scene, sources)?;
    let pack = packs.join(format!("{scene}.pack"));
    scene::cook(&context.cargo, &context.root, sources, &pack)
}

/// The directory of packs the client's run over them mounts, of its runs' directory `dir`.
fn client_packs(dir: &Path) -> PathBuf {
    dir.join("packs")
}

/// The directory of packs the client's run of the walk mounts, of its runs' directory `dir`.
fn walk_packs(dir: &Path) -> PathBuf {
    dir.join("walk").join("packs")
}

/// The figure the client's present side logs at its close.
#[derive(Debug, PartialEq, Eq)]
struct PresentFigure {
    /// The calls it took.
    calls: u64,
    /// Those of them that began with their oldest encoder's read pending.
    pending: u64,
    /// The resets the device refused of encoders the side had read as reached: each a reset
    /// made before the device had seen its submit complete.
    refused: u64,
}

/// The figure of the last close line of the client's present side in `stderr`.
fn present_figure(stderr: &str) -> Option<PresentFigure> {
    const AT: &str = "the present side's close: ";
    let line = stderr.lines().rev().find_map(|line| Some(&line[line.find(AT)? + AT.len()..]))?;
    let (calls, rest) = line.split_once(" calls, ")?;
    let (pending, rest) = rest.split_once(" of them began with their oldest read pending, ")?;
    let (refused, _) = rest.split_once(" resets of a reached encoder refused")?;
    Some(PresentFigure {
        calls: calls.parse().ok()?,
        pending: pending.parse().ok()?,
        refused: refused.parse().ok()?,
    })
}

/// The adapter `gpu --client`'s [`ClientArm::Unnamed`] run names: a part of no device's name.
const NO_ADAPTER: &str = "no device is named this";

/// One of `gpu --client`'s runs of the client under a driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClientArm {
    /// On the adapter `--adapter` names, or the loader's first, each present adding this many
    /// passes (`--extra-present-passes`): as shipped for none, lagged otherwise.
    Paced(u32),
    /// Given [`NO_ADAPTER`], which the binary must refuse with the backend's `NotFound` and
    /// exit 1, before its first frame.
    Unnamed,
    /// Over the pack [`cook_client_scenes`] cooked of [`CLIENT_SCENE`], in the fixed-frame mode,
    /// which holds the last frame to the reference: criterion 1(c) of the milestone 3 plan.
    Streamed,
    /// The walk (`--walk`) over the packs of [`WALK_SCENE`], in the fixed-frame mode, which
    /// holds the last frame's skinned vertices and its lit pixels to the host's: criterion 5(b).
    Walk,
}

/// The client's runs of a step whose lagged one adds `lag` passes a present.
fn client_arms(lag: u32) -> [ClientArm; 5] {
    [
        ClientArm::Paced(0),
        ClientArm::Paced(lag),
        ClientArm::Unnamed,
        ClientArm::Streamed,
        ClientArm::Walk,
    ]
}

impl ClientArm {
    /// The run's name in the report.
    fn name(self) -> String {
        match self {
            Self::Paced(0) => "plain".to_owned(),
            Self::Paced(passes) => format!("lagged by {passes} passes"),
            Self::Unnamed => "given an adapter no device has".to_owned(),
            Self::Streamed => format!("over the cooked scene `{CLIENT_SCENE}`"),
            Self::Walk => format!("walking over the cooked scene `{WALK_SCENE}`"),
        }
    }

    /// The run's own name in those of the files it writes.
    fn file(self) -> String {
        match self {
            Self::Paced(passes) => passes.to_string(),
            Self::Unnamed => "unnamed".to_owned(),
            Self::Streamed => "streamed".to_owned(),
            Self::Walk => "walk".to_owned(),
        }
    }

    /// The run's arguments on `backend`'s device `chosen`, where `--adapter` chose one, with
    /// the shaders in the first of `dirs` and in the second, the client's runs' own, the packs
    /// ([`client_packs`], [`walk_packs`]) and its files, its pipeline cache among them, named
    /// from `under`: the adapter given is the name the run is held to ([`judge`](Self::judge)),
    /// so that neither is without the other.
    fn args(
        self,
        backend: measure::ClientBackend,
        chosen: Option<&measure::Chosen>,
        [shaders, dir]: [&Path; 2],
        under: &str,
    ) -> Vec<String> {
        let adapter = match self {
            Self::Unnamed => Some(NO_ADAPTER),
            _ => chosen.map(|chosen| chosen.asked.as_str()),
        };
        let cache = dir.join(format!("{under}-{}.cache", self.file()));
        let mut list = measure::client_args(shaders, &cache, backend, adapter);
        let own = match self {
            Self::Streamed | Self::Walk => {
                let dump = dir.join(format!("{under}-{}.dump", self.file()));
                let path = |path: &Path| path.to_string_lossy().into_owned();
                let (packs, region, walk) = match self {
                    Self::Walk => (walk_packs(dir), WALK_REGION.0, Some("--walk".to_owned())),
                    _ => (client_packs(dir), CLIENT_REGION.0, None),
                };
                let packs = ["--packs".to_owned(), path(&packs)];
                let region = ["--region".to_owned(), region.to_owned()];
                let fixed = ["--fixed".to_owned(), self.frames().to_owned(), path(&dump)];
                packs.into_iter().chain(region).chain(walk).chain(fixed).collect()
            }
            Self::Paced(_) | Self::Unnamed => {
                vec!["--seconds".to_owned(), CLIENT_SECONDS.to_string()]
            }
        };
        list.extend(own);
        if let Self::Paced(passes) = self {
            list.extend(["--extra-present-passes".to_owned(), passes.to_string()]);
        }
        list
    }

    /// The frames a run in the fixed-frame mode is asked for.
    fn frames(self) -> &'static str {
        if self == Self::Walk { measure::WALK_FRAMES } else { measure::TRIANGLE_FRAMES }
    }

    /// How long the run presents, for the log.
    fn length(self) -> String {
        match self {
            Self::Paced(_) | Self::Unnamed => format!("{CLIENT_SECONDS} s"),
            Self::Streamed | Self::Walk => format!("{} frames", self.frames()),
        }
    }

    /// Judges the run that `ended` on `backend`, on the device `chosen` where `--adapter` chose
    /// one, `metal` where Metal's validation was on: its verdict, the figure the report shows,
    /// and the run as the report records it.
    ///
    /// A paced run passes by decision 5.10's rule as a device test does, the binary exiting 1
    /// on any validator's message, with its device the adapter named where one is
    /// ([`measure::adapter_refusal`]), its present side's figure logged and no reset of a
    /// reached encoder refused; a lagged run only where a call began with its oldest read
    /// pending, which shows the lag reached the case it is for. A run on another adapter is
    /// recorded with its refusal's lines alone, and no figure of it. The unnamed run passes
    /// where the binary ended with 1 on the backend's `NotFound` for [`NO_ADAPTER`]
    /// ([`unnamed_refusal`]), and no validator or driver said anything. The run over the cooked
    /// scene passes as a paced run does but for its present side's figure, which is not read,
    /// where it mounted a pack and ran the frames asked for, and its last frame was held to the
    /// reference with a pixel surely of each instance ([`measure::streamed_failures`]); the
    /// binary ends with 1 on a pixel that differs. The walk's passes so too, where it mounted
    /// both packs and its last frame was held to the whole crowd ([`measure::walk_failures`]).
    fn judge(
        self,
        backend: measure::ClientBackend,
        chosen: Option<&measure::Chosen>,
        ended: &vulkan::Ended,
        metal: bool,
    ) -> (vulkan::Verdict, String, vulkan::Ended) {
        if self == Self::Unnamed {
            return unnamed_judged(backend, ended, metal);
        }
        if let Some(refusal) = chosen.and_then(|chosen| measure::adapter_refusal(ended, chosen)) {
            let kept = refusal.kept(ended);
            let mut verdict = vulkan::judge_ended(CLIENT, &kept, None, metal);
            verdict.failure = Some(refusal.why);
            let shown = "no figure recorded: the run is not the adapter's".to_owned();
            return (verdict, shown, kept);
        }
        let mut verdict = vulkan::judge_ended(CLIENT, ended, None, metal);
        let Self::Paced(passes) = self else {
            let failures = match self {
                Self::Walk => measure::walk_failures(&ended.text(), WALK_REGION.1),
                _ => measure::streamed_failures(&ended.text(), CLIENT_REGION.1),
            };
            if verdict.failure.is_none() && !failures.is_empty() {
                verdict.failure = Some(failures.join("; "));
            }
            let outcome = ended.stdout.lines().find(|line| line.starts_with("Outcome { "));
            return (verdict, outcome.unwrap_or("no outcome").to_owned(), ended.clone());
        };
        let figure = present_figure(&ended.stderr);
        if verdict.failure.is_none() {
            verdict.failure = match &figure {
                None => Some("its present side logged no figure at its close".to_owned()),
                Some(PresentFigure { calls: 0, .. }) => {
                    Some("its present side took no call".to_owned())
                }
                Some(PresentFigure { refused: 1.., .. }) => Some(
                    "the device refused a reset of an encoder its present side read as reached"
                        .to_owned(),
                ),
                Some(PresentFigure { pending: 0, .. }) if passes > 0 => Some(
                    "no call began with its oldest read pending: the lag is too light here"
                        .to_owned(),
                ),
                Some(_) => None,
            };
        }
        let shown = figure.map_or_else(
            || "no figure".to_owned(),
            |PresentFigure { calls, pending, refused }| {
                format!(
                    "{pending} of {calls} calls began with their oldest read pending, {refused} \
                     resets of a reached encoder refused"
                )
            },
        );
        (verdict, shown, ended.clone())
    }
}

/// The refusal of [`NO_ADAPTER`] the client prints on `backend`: the backend's `NotFound`.
fn unnamed_refusal(backend: measure::ClientBackend) -> String {
    match backend {
        measure::ClientBackend::Metal => {
            format!("NotFound: no Metal device's name contains `{NO_ADAPTER}`")
        }
        measure::ClientBackend::Vulkan => format!("NotFound: no adapter named like `{NO_ADAPTER}`"),
    }
}

/// [`ClientArm::judge`] of the unnamed run on `backend`.
fn unnamed_judged(
    backend: measure::ClientBackend,
    ended: &vulkan::Ended,
    metal: bool,
) -> (vulkan::Verdict, String, vulkan::Ended) {
    let refused = unnamed_refusal(backend);
    // Its exit of 1 is the case's; what the validators and the driver said is judged as of a
    // run that ended well.
    let mut verdict = vulkan::judge(CLIENT, true, &ended.text(), None, metal);
    let failure = if let Some(deadline) = ended.killed_at {
        Some(format!("past its deadline of {} s", deadline.as_secs_f64()))
    } else if !ended.stderr.contains(&refused) {
        Some(format!("it did not end on the backend's `{refused}`"))
    } else if !ended.status.ends_with(": 1") {
        Some(format!("it ended with {}, where the binary exits 1 on an error", ended.status))
    } else {
        verdict.failure.take()
    };
    let shown = if failure.is_none() {
        format!("refused, as asked: `{refused}`, {}", ended.status)
    } else {
        "not refused as asked".to_owned()
    };
    verdict.failure = failure;
    (verdict, shown, ended.clone())
}

/// Where `gpu --client` runs the client: in the Vulkan step under its run's environment and
/// driver, on the Vulkan backend, or in the Metal step on the Metal backend.
#[derive(Clone, Copy)]
enum ClientUnder<'a> {
    /// The Vulkan step's run under its driver.
    Vulkan(&'a vulkan::Run, vulkan::Driver),
    /// The Metal step's: both of Metal's validators, as its device tests run.
    Metal,
}

impl ClientUnder<'_> {
    /// The name the report and the pipeline caches give it: the driver's, or `metal`.
    fn name(self) -> &'static str {
        match self {
            Self::Vulkan(_, driver) => driver.name(),
            Self::Metal => "metal",
        }
    }

    /// The backend the client is asked for.
    fn backend(self) -> measure::ClientBackend {
        match self {
            Self::Vulkan(..) => measure::ClientBackend::Vulkan,
            Self::Metal => measure::ClientBackend::Metal,
        }
    }

    /// Whether Metal's validation is on: always on the Metal backend.
    fn metal(self) -> bool {
        match self {
            Self::Vulkan(run, _) => run.metal,
            Self::Metal => true,
        }
    }

    /// The process's environment: the run's, or both of Metal's validators set, as the Metal
    /// step's device tests have them ([`metal_test_command`]), and an inherited adapter's name
    /// cleared.
    fn apply(self, command: &mut Command) -> &mut Command {
        match self {
            Self::Vulkan(run, _) => run.apply(command),
            Self::Metal => {
                vulkan::MetalValidators::Both.apply(command).env_remove("LACTOSE_GPU_ADAPTER")
            }
        }
    }
}

/// `gpu --client`'s `arms` under `under`, each in turn ([`run_client`]), their entries pushed
/// to `lines` and the failed ones' names to `failed`. A run is not made where the screen is
/// locked, and fails for that; one locked at its end is named so beside its verdict, which
/// stands. Returns how many the lock kept from running.
fn run_client_arms(
    binary: &Path,
    under: ClientUnder<'_>,
    dirs: [&Path; 2],
    chosen: Option<&measure::Chosen>,
    arms: [ClientArm; 5],
    lines: &mut Vec<String>,
    failed: &mut Vec<String>,
) -> Result<usize, String> {
    let mut locked = 0;
    for client_arm in arms {
        let arm = client_arm.name();
        if screen_locked()? {
            eprintln!(
                "gpu: {CLIENT} under {}, {arm}: the screen is locked, so no window presents: not \
                 run",
                under.name()
            );
            lines.push(format!("{CLIENT} {arm}: FAILED, not run: the screen is locked\n"));
            failed.push(format!("client, {arm} (not run: the screen is locked)"));
            locked += 1;
            continue;
        }
        let (mut entry, failure) = run_client(binary, under, dirs, chosen, client_arm)?;
        // A lock during the run's seconds stops its presents: it is named beside the run's
        // verdict, which stands.
        let locked_after = screen_locked()?;
        if locked_after {
            entry.push_str("  the screen was locked at its end\n");
        }
        if let Some(failure) = failure {
            failed.push(if locked_after {
                format!("{failure} (the screen was locked at its end)")
            } else {
                failure
            });
        }
        lines.push(entry);
    }
    Ok(locked)
}

/// One run of the release client `binary` on a window, in a process of its own, under
/// `under`'s environment and on its backend, for [`ClientArm::length`], as `arm` asks, given and
/// judged by [`ClientArm::judge`] against the device `chosen` where `--adapter` chose one.
/// Returns its entry in the report, and its name where it failed.
fn run_client(
    binary: &Path,
    under: ClientUnder<'_>,
    dirs: [&Path; 2],
    chosen: Option<&measure::Chosen>,
    arm: ClientArm,
) -> Result<(String, Option<String>), String> {
    let arm_name = arm.name();
    let name = format!("client, {arm_name}");
    let backend = under.backend();
    let mut command = Command::new(binary);
    under
        .apply(&mut command)
        .args(arm.args(backend, chosen, dirs, under.name()))
        .current_dir(dirs[1])
        .stdin(Stdio::null());
    eprintln!("gpu: {CLIENT} under {}, {arm_name}, {}", under.name(), arm.length());
    let deadline = std::time::Duration::from_secs(CLIENT_SECONDS.into()) + vulkan::DEADLINE;
    let ended = vulkan::run_bounded(&mut command, deadline)
        .map_err(|e| format!("cannot run {}: {e}", binary.display()))?;
    let (verdict, shown, recorded) = arm.judge(backend, chosen, &ended, under.metal());
    eprintln!("gpu: {CLIENT} under {}, {arm_name}: {shown}", under.name());
    let mut entry = vulkan::entry(CLIENT, &arm_name, &[], &verdict, &recorded);
    entry.push_str(&format!("  {shown}\n"));
    let failed = verdict.failure.is_some().then(|| {
        eprint!("gpu: {entry}{}", vulkan::output(&name, &ended));
        name
    });
    Ok((entry, failed))
}

/// Cooks the engine's shaders with the pinned Slang: the code into `<out>/code` and each
/// whole cooked shader into `<out>/shaders`, both emptied first. Returns the code's
/// directory.
fn cook_engine_shaders(context: &Context, pin: &slang::Pin, out: &Path) -> Result<PathBuf, String> {
    let slangc = slang::install(pin, &context.target_dir)?;
    eprintln!("gpu: cooking {SHADERS} with Slang {}", pin.version);
    slang::cook(&context.cargo, &context.root, &slangc, Path::new(SHADERS), out)
}

/// The cargo arguments that select a check group's packages, for CI's check jobs.
fn group_arguments(name: &str) -> Result<String, String> {
    let context = Context::load()?;
    check_groups::arguments(&context.policy, &context.workspace, name)
}

fn check_vendor(args: &[&str]) -> Checked {
    let offline = match args {
        [] => false,
        ["--offline"] => true,
        _ => {
            return Err(format!(
                "unexpected `{}`; expected `--offline` or nothing",
                args.join(" ")
            ));
        }
    };
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    // The members without the graph: cargo refuses to resolve a `[patch]` path that does not
    // exist, which is a finding of step 2 rather than a reason not to run.
    let layout = cargo_metadata(&cargo, Path::new("."), &["--no-deps"])?;
    let root = PathBuf::from(&layout.root);
    env::set_current_dir(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let scratch = PathBuf::from(&layout.target_dir).join("vendor");
    let members = layout.workspace.packages.iter();
    let members = members.map(|p| p.manifest().trim_start_matches('/').to_owned()).collect();
    let repo = Repository::load(&root, &scratch, members)?;
    // Every feature: a second version of a patched crate behind a member's feature is still
    // a version some build compiles.
    let extra: &[&str] =
        if offline { &["--all-features", "--offline"] } else { &["--all-features"] };
    let graph = cargo_metadata(&cargo, &root, extra);
    if repo.copies.is_empty() {
        eprintln!("vendor: nothing is vendored");
    }
    let mut findings = vendor::check(&repo, graph.as_ref().ok().map(|m| &m.workspace));
    for dir in &repo.copies {
        findings.extend(vendor::reverse(&root, &scratch, &repo, dir)?);
    }
    findings.extend(vendor::prose(&repo));
    if let Err(error) = graph {
        if findings.is_empty() {
            return Err(error);
        }
        eprintln!(
            "vendor: the resolved graph is unavailable, so the parts of steps 2 and 4 that read \
             it did not run: {error}"
        );
        return Ok(findings);
    }
    if repo.copies.is_empty() {
        return Ok(findings);
    }
    if !findings.is_empty() {
        eprintln!("vendor: the online step did not run, since the offline steps found something");
        return Ok(findings);
    }
    let online = vendor::online(&cargo, &root, &scratch, &repo, offline)?;
    eprintln!(
        "vendor: {} record(s) re-derived from the crates.io archives{}",
        online.records,
        if offline { " in the cache" } else { "" }
    );
    match &online.advisories_skipped {
        Some(why) => eprintln!(
            "vendor: the advisory check of the upstream versions was skipped (--offline): {why}"
        ),
        None => eprintln!("vendor: the advisory check ran over the upstream versions"),
    }
    Ok(online.findings)
}

fn check_features(args: &[&str]) -> Checked {
    let context = Context::load()?;
    let mut named: Vec<String> = Vec::new();
    let mut rest = args;
    while let [first, ..] = rest {
        let ["--package", package, tail @ ..] = rest else {
            return Err(format!("unexpected `{first}`; expected `--package <name>`"));
        };
        named.push((*package).to_owned());
        rest = tail;
    }
    let policy = &context.policy;
    let mut findings = features::loom_users(&context.workspace);
    let roots = if named.is_empty() {
        // The shipped binaries and the harness packages, each once.
        findings.extend(features::unlisted_binaries(&context.workspace, &policy.feature_roots));
        let mut roots = policy.feature_roots.clone();
        let fresh = |p: &&String| !policy.feature_roots.contains(p);
        roots.extend(policy.harness_packages.iter().filter(fresh).cloned());
        roots
    } else {
        named
    };
    if roots.is_empty() {
        if findings.is_empty() {
            eprintln!(
                "features: no packages are listed under [feature_roots] or [harness] in \
                 {POLICY_FILE} (no shipped binary or harness package exists yet), so there is \
                 nothing to compare"
            );
        }
        return Ok(findings);
    }
    // Every boundary package any root compiles, for the check `fold_defaults` relies on.
    let mut compiled = std::collections::BTreeSet::new();
    for triple in features::TRIPLES {
        let mut trees = Vec::new();
        for root in &roots {
            let package = context
                .workspace
                .package(root)
                .ok_or_else(|| format!("`{root}` is not a workspace package"))?;
            // A harness package is built as tests, which compiles its dev-dependencies.
            let dev = policy.harness_packages.contains(root);
            let dump = features::dump(&context.cargo, &context.root, root, triple, dev)?;
            let tree = features::boundary_tree(&dump, &|name| context.tiers.in_boundary(name))?;
            compiled.extend(tree.keys().map(|(package, _)| package.clone()));
            let tree = features::fold_defaults(tree, &context.workspace.defaults);
            // A shipped binary is compared in full; a harness package that is not one, on
            // the packages it shares with each other root.
            let full = !dev || policy.feature_roots.contains(root);
            trees.push(features::Root { path: package.manifest(), tree, full });
        }
        let packages = trees.first().map_or(0, |root| root.tree.len());
        eprintln!(
            "features: {triple}: compared {} roots; the first has {packages} package(s) in its \
             boundary tree",
            roots.len()
        );
        findings.extend(features::compare(triple, &trees));
        findings.extend(trees.iter().flat_map(|root| features::missing_required(triple, root)));
    }
    findings.extend(features::default_readers(&context.root, &compiled, &context.workspace.dirs)?);
    Ok(findings)
}

fn print_matrix() {
    for mode in harness::matrix() {
        println!("{}: {}", mode.name, mode.varies);
        for variant in &mode.variants {
            let vars: Vec<String> = variant
                .config
                .to_vars()
                .iter()
                .skip(1)
                .map(|(name, value)| format!("{name}={value}"))
                .collect();
            let when = if variant.pull_request { "pull request" } else { "nightly" };
            println!("  {:<12} {:<13} {}", variant.label, when, vars.join(" "));
        }
    }
}

fn harness_run(args: &[&str]) -> Checked {
    let harness::RunArgs { selection, emit, profile } = harness::run_args(args)?;
    // Resolved now: loading the context moves the working directory to the repository root.
    let emit = match emit {
        Some(file) => Some(std::path::absolute(file).map_err(|e| format!("{file}: {e}"))?),
        None => None,
    };
    let matrix = harness::matrix();
    let plans = harness::plan(&matrix, &selection)?;

    let context = Context::load()?;
    let (mut findings, nothing_to_run) = context.harness_coverage();
    let mut baseline = harness::Hashes::new();
    if !nothing_to_run {
        let packages = &context.policy.harness_packages;
        let mut launch = |vars: &[(&'static str, String)]| {
            context.nextest(packages, profile.nextest_args(), vars)
        };
        let dirs =
            Dirs { out: context.target_dir.join(profile.out_dir()), ..context.harness_dirs() };
        let outcome = harness::run(&plans, &dirs, &mut launch);
        eprintln!("sour: {} mode(s), {} test run(s)", plans.len(), outcome.launches);
        findings.extend(outcome.findings);
        baseline = outcome.baseline.unwrap_or_default();
        findings.extend(harness::recording_tests(&baseline, &context.policy.harness_tests));
    }
    if let Some(file) = emit {
        fs::write(&file, harness::emit(&baseline))
            .map_err(|e| format!("{}: {e}", file.display()))?;
        eprintln!("sour: wrote {} baseline hash(es) to {}", baseline.len(), file.display());
    }
    Ok(findings)
}

fn harness_compare(reference: &str, file: &str) -> Checked {
    // Read before the context moves the working directory. A platform whose file is
    // missing fails here, whatever the files would have held.
    let (reference_text, text) = (read(reference)?, read(file)?);
    let context = Context::load()?;
    let (mut findings, nothing_to_run) = context.harness_coverage();
    if nothing_to_run {
        // The files are still required to be hash files.
        harness::compare_files(reference, &reference_text, file, &text)?;
        return Ok(findings);
    }
    findings.extend(harness::compare_files(reference, &reference_text, file, &text)?);
    eprintln!("sour: compared {file} against {reference}");
    Ok(findings)
}

fn harness_self_test() -> Checked {
    let context = Context::load()?;
    let packages = [STAND_IN_PACKAGE.to_owned()];
    let target_dir = context.target_dir.join(SELF_TEST_TARGET_DIR);
    let target_dir = target_dir.to_string_lossy();
    let mut launches = 0;
    let mut launch = |test: &str, vars: &[(&'static str, String)]| {
        launches += 1;
        let filter = format!("test(={test})");
        let extra = ["--target-dir", &*target_dir, "--test", STAND_IN_TARGET, "-E", &filter];
        context.nextest(&packages, &extra, vars)
    };
    let findings = harness::self_test(&context.harness_dirs(), &mut launch);
    if findings.is_empty() {
        eprintln!(
            "sour: over {launches} nextest runs the runner passed the sound stand-in in every \
             mode and reported each of the {} flawed ones in the mode that exists to catch it",
            stand_in::STAND_INS.len() - 1
        );
    }
    Ok(findings)
}

/// Runs `cargo xtask heavy`: the program once it holds a slot, with this process's standard
/// streams and working directory. The slot is released when the program ends or when this
/// process dies, whichever is first; the program is not killed with it.
fn heavy(args: &[&str]) -> Result<i32, String> {
    let (slots, command) = match args {
        ["--slots", count, "--", command @ ..] => {
            let count = count.parse::<NonZeroUsize>().map_err(|e| {
                format!("`--slots {count}`: {e}; expected a whole number of at least 1")
            })?;
            (count, command)
        }
        ["--", command @ ..] => (heavy::DEFAULT_SLOTS, command),
        _ => {
            return Err(format!(
                "unexpected `{}`; expected `[--slots <n>] -- <program> [<arg>…]`",
                args.join(" ")
            ));
        }
    };
    let [program, args @ ..] = command else {
        return Err("give the program to run after `--`".to_owned());
    };
    let mut command = Command::new(program);
    command.args(args);
    let run = |command: &mut Command| {
        let status = command.status().map_err(|e| format!("cannot run `{program}`: {e}"))?;
        Ok(heavy::exit_code(status))
    };
    let dir = heavy::dir();
    if let Some(held) = env::var_os(heavy::HELD_VAR) {
        let inside = heavy::is_held(&dir, &held);
        let held = held.to_string_lossy();
        if inside {
            eprintln!("heavy: inside slot {held} already");
            return run(&mut command);
        }
        eprintln!("heavy: {}={held} names no slot held for it", heavy::HELD_VAR);
    }
    let start = Instant::now();
    let slot = heavy::acquire(&dir, slots, heavy::RETRY, || {
        let pids: Vec<String> =
            heavy::holders(&dir, slots).iter().map(ToString::to_string).collect();
        let by = if pids.is_empty() {
            String::new()
        } else {
            format!(", held by pid {}", pids.join(", "))
        };
        eprintln!("heavy: waiting for one of {slots} slots{by}");
    })?;
    eprintln!("heavy: slot {} after {}s", slot.index(), start.elapsed().as_secs());
    let code = run(command.env(heavy::HELD_VAR, slot.held_value()));
    drop(slot);
    code
}

#[cfg(test)]
mod tests {
    use super::{
        CLIENT_REGION, ClientArm, ClientUnder, DEVICE_INFO_TEST, DEVICE_TESTS, Failed, GpuArgs,
        METAL_API_ALONE, METAL_BACKEND, METAL_CLIENT_LAG, METAL_TESTS, NO_ADAPTER, PresentFigure,
        WALK_REGION, client_arms, kept_device, locked_alone, locked_in, measure, metal_order,
        metal_test_command, metal_tests_skipped, present_figure, taken, test_command, test_entry,
        unheld_alone, unnamed_refusal, vulkan, vulkan_verdict,
    };
    use lactose_xtask::vulkan::{METAL_CANARIES, said};
    use std::path::Path;
    use std::process::Command;

    /// The Metal step runs API validation's canary, then shader validation's, first, each
    /// named whether the binary holds it or not, then every other test once under both
    /// validators, then the binary's API-alone pass; then each later binary's tests once under
    /// both, and its own API-alone pass. Each binary is named its own tests alone.
    #[test]
    fn the_metal_step_runs_its_canaries_first_and_each_test_once_under_both() {
        let (api, shader) = (vulkan::METAL_API_CANARY.0, vulkan::METAL_CANARY.0);
        let tests = ["conformance::a_case", shader, api, "device::a_test"].map(str::to_owned);
        let both = vulkan::MetalValidators::Both;
        let api_alone = vulkan::MetalValidators::ApiAlone;
        let alone = |index: usize| {
            let of = METAL_API_ALONE.iter().filter(move |(at, _)| *at == index);
            of.map(move |(_, test)| (api_alone, *test))
        };
        let expected: Vec<_> =
            [(both, api), (both, shader), (both, "conformance::a_case"), (both, "device::a_test")]
                .into_iter()
                .chain(alone(0))
                .collect();
        assert_eq!(metal_order(0, &tests), expected);
        let without = ["device::a_test".to_owned()];
        let expected: Vec<_> = [(both, api), (both, shader), (both, "device::a_test")]
            .into_iter()
            .chain(alone(0))
            .collect();
        assert_eq!(metal_order(0, &without), expected);
        assert_eq!(alone(0).count(), 16, "the rhi-metal binary's");
        // That crate's library: no canary, its tests, then the archive's files alone again.
        let library = ["device::tests::a_test".to_owned()];
        let expected: Vec<_> =
            std::iter::once((both, "device::tests::a_test")).chain(alone(1)).collect();
        assert_eq!(metal_order(1, &library), expected);
        assert_eq!(alone(1).count(), 6, "the rhi-metal library's");
        // The renderer's binary: no canary, its tests, then its station test, the filled
        // loop's check, the held frame's skinning and the pipelines' cache alone again.
        let station = "device::cull::each_station_draws_the_references_triangles";
        let filled = "device::cull::no_filler_overlaps_a_frame_of_the_filled_loop";
        let skin = "device::skin::a_held_frame_skins_its_own_region_s_palettes";
        let warm = "device::lighting::the_pipelines_are_made_at_load_cold_and_warm";
        let renderer = ["device::a_test", station, filled, skin, warm].map(str::to_owned);
        assert_eq!(
            metal_order(3, &renderer),
            [
                (both, "device::a_test"),
                (both, station),
                (both, filled),
                (both, skin),
                (both, warm),
                (api_alone, station),
                (api_alone, filled),
                (api_alone, skin),
                (api_alone, warm)
            ]
        );
        assert_eq!(METAL_TESTS[3], ("lactose-renderer", Some("integration"), "device::"));
        assert!(METAL_API_ALONE.iter().all(|(at, _)| *at < METAL_TESTS.len()));
        assert_eq!(
            METAL_TESTS[..2],
            [("lactose-rhi-metal", Some("integration"), ""), ("lactose-rhi-metal", None, "")]
        );
        // The render crates' device tests run on both steps; the client's recovery runs its
        // module of each backend's, `recovery::metal::` here and `recovery::vulkan::` there.
        for (package, target, prefix) in &METAL_TESTS[2..4] {
            assert!(DEVICE_TESTS.contains(&(package, *target, prefix)), "{package}");
        }
        let client = ("lactose-app-client", Some("integration"), "recovery::");
        assert_eq!(METAL_TESTS[4], (client.0, client.1, "recovery::metal::"));
        assert!(DEVICE_TESTS.contains(&(client.0, client.1, "recovery::vulkan::")));
        // The terrain's binary: its `device` module on both steps, and its held frame alone
        // again after its pass under both.
        let terrain = ("lactose-terrain", Some("integration"), "device::");
        assert_eq!(METAL_TESTS[5], terrain);
        assert!(DEVICE_TESTS.contains(&terrain));
        let held = "device::a_pending_frame_copies_its_staging_slot_as_staged";
        let tests = ["device::a_test", held].map(str::to_owned);
        assert_eq!(
            metal_order(5, &tests),
            [(both, "device::a_test"), (both, held), (api_alone, held)]
        );
    }

    /// An entry of either step's device tests takes the binary's tests its prefix names, and
    /// one that takes none fails, naming the entry, rather than pass with nothing run.
    #[test]
    fn an_entry_of_the_device_tests_that_takes_no_test_fails() {
        let held = || ["device::a_test", "conformance::a_case"].map(str::to_owned).to_vec();
        let entry = ("lactose-render-graph", Some("integration"), "device::");
        assert_eq!(taken(held(), entry), Ok(vec!["device::a_test".to_owned()]));
        assert_eq!(taken(held(), ("lactose-rhi-metal", None, "")), Ok(held()));
        let renamed = taken(held(), ("lactose-renderer", Some("integration"), "devices::"));
        let why = renamed.expect_err("an entry that takes no test");
        assert!(why.contains("lactose-renderer") && why.contains("`devices::`"), "{why}");
        let empty = taken(Vec::new(), ("lactose-rhi-metal", None, ""));
        assert!(empty.is_err_and(|why| why.contains("library")));
    }

    /// The Metal step runs its device tests on the M1's device and none on the hosted runners'
    /// paravirtual one, naming what it lacks; a script that printed no device line fails it.
    #[test]
    fn the_metal_step_runs_its_tests_on_a_device_of_the_required_set_alone() {
        let m1 = "device: Apple M1, argument buffers tier 2, Apple family 7, Metal 3 yes\n";
        assert_eq!(metal_tests_skipped(m1), Ok(None));
        let runner = "device: Apple Paravirtual device, argument buffers tier 2, Apple family 5, Metal 3 no\n";
        let why = metal_tests_skipped(runner).expect("a device line").expect("skipped");
        assert!(
            why.ends_with("lacks the Metal 3 family, which lactose-rhi-metal requires"),
            "{why}"
        );
        let none = "device: Some GPU, argument buffers tier 1, Apple family none, Metal 3 no\n";
        let why = metal_tests_skipped(none).expect("a device line").expect("skipped");
        assert!(
            why.contains("lacks argument buffers tier 2 and an Apple GPU family and the Metal 3"),
            "{why}"
        );
        assert!(metal_tests_skipped("msl conformance/copy cs_main ok\n").is_err());
        assert!(metal_tests_skipped("device: Apple M1, Metal 3 yes\n").is_err());
    }

    /// A test of the API-alone pass runs with API validation's two settings, shader
    /// validation's cleared from what it inherits, and is judged clean without shader
    /// validation's banner, which a run under both must print; shader validation's banner
    /// there is a line of the log, which fails it.
    #[test]
    fn the_api_alone_pass_clears_shader_validation_and_does_not_ask_its_banner() {
        let shaders = Path::new("shaders");
        let alone = vulkan::MetalValidators::ApiAlone;
        let command =
            metal_test_command(Path::new("integration"), "device::a_test", alone, shaders);
        let envs: Vec<(String, Option<String>)> = command
            .get_envs()
            .map(|(name, value)| {
                let text = |text: &std::ffi::OsStr| text.to_string_lossy().into_owned();
                (text(name), value.map(text))
            })
            .collect();
        let set = |name: &str| envs.iter().find(|(set, _)| set == name).map(|(_, v)| v.clone());
        assert_eq!(set("MTL_DEBUG_LAYER"), Some(Some("1".to_owned())));
        assert_eq!(set("MTL_DEBUG_LAYER_WARNING_MODE"), Some(Some("nslog".to_owned())));
        assert_eq!(set("MTL_SHADER_VALIDATION"), Some(None));
        assert_eq!(set("MTL_SHADER_VALIDATION_REPORT_TO_STDERR"), Some(None));
        assert_eq!(set(vulkan::METAL_WRAPPER), Some(None));
        assert_eq!(set("LACTOSE_GPU_ADAPTER"), Some(None));
        assert_eq!(set("LACTOSE_GPU_SHADERS"), Some(Some("shaders".to_owned())));
        assert_eq!(set(METAL_BACKEND.0), Some(Some(METAL_BACKEND.1.to_owned())));
        let both = metal_test_command(
            Path::new("integration"),
            "device::a_test",
            vulkan::MetalValidators::Both,
            shaders,
        );
        let shader_set = both.get_envs().any(|(name, value)| {
            name == "MTL_SHADER_VALIDATION" && value.is_some_and(|v| v == "1")
        });
        assert!(shader_set);
        let cleared = |command: &Command| {
            command.get_envs().any(|(name, value)| name == vulkan::METAL_WRAPPER && value.is_none())
        };
        assert!(cleared(&both));
        let log = |words: &str| format!("2026-12-09 09:00:00.000 integration[1:2] {words}\n");
        let api = log(vulkan::METAL_BANNERS[0]);
        let gpu = log(vulkan::METAL_BANNERS[1]);
        let ended = |stderr: String| vulkan::Ended {
            succeeded: true,
            status: "exit status: 0".to_owned(),
            stdout: "a_test: passed\n".to_owned(),
            stderr,
            killed_at: None,
        };
        let api_only = ended(api.clone());
        assert_eq!(vulkan::judge_metal("device::a_test", &api_only, alone).failure, None);
        // A test is run there again to run: one that skips fails, as it does not under both.
        let mut skips = ended(format!("{api}{gpu}"));
        skips.stdout = "a_test: skipped, for a reason\n".to_owned();
        let both_ran = vulkan::judge_metal("device::a_test", &skips, vulkan::MetalValidators::Both);
        assert_eq!(both_ran.failure, None);
        skips.stderr = api.clone();
        let skipped = vulkan::judge_metal("device::a_test", &skips, alone);
        assert!(skipped.failure.is_some_and(|why| why.contains("skipped")));
        assert!(
            vulkan::judge_metal("device::a_test", &api_only, vulkan::MetalValidators::Both)
                .failure
                .is_some()
        );
        let with_gpu = ended(format!("{api}{gpu}"));
        assert!(vulkan::judge_metal("device::a_test", &with_gpu, alone).failure.is_some());
        assert_eq!(
            vulkan::judge_metal("device::a_test", &with_gpu, vulkan::MetalValidators::Both).failure,
            None
        );
    }

    /// The racing test of rhi-vulkan's conformance tests, and the setting a GPU-assisted run
    /// gives it alone (D165).
    const RACING: &str = "conformance::submits_racing_on_one_queue_keep_their_order";
    const POST: &str = "VK_KHRONOS_VALIDATION_GPUAV_POST_PROCESS_DESCRIPTOR_INDEXING";

    /// The Vulkan step gives the racing test's process its setting under GPU-assisted
    /// validation alone, over an inherited value the run clears, and no canary's process any;
    /// the test's entry states the setting as its process's command holds it.
    #[test]
    fn a_test_s_own_settings_reach_its_process_and_its_entry_alone() {
        use vulkan::Validators::{GpuAssisted, Plain};
        let binary = Path::new("integration");
        // The command's value of the setting: `None` where the run clears it.
        let given = |command: &Command| -> Vec<Option<String>> {
            command
                .get_envs()
                .filter(|(name, _)| *name == POST)
                .map(|(_, value)| value.map(|value| value.to_str().unwrap().to_owned()))
                .collect()
        };
        let passed = vulkan::Ended {
            succeeded: true,
            status: "exit status: 0".to_owned(),
            stdout: String::new(),
            stderr: String::new(),
            killed_at: None,
        };
        let verdict = vulkan::judge_ended(RACING, &passed, None, false);
        let head = format!("lactose-rhi-vulkan {RACING}: passed\n");
        for validators in [Plain, GpuAssisted] {
            let run = vulkan::Run {
                set: validators
                    .settings()
                    .iter()
                    .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
                    .collect(),
                cleared: vec![POST.to_owned()],
                metal: false,
                canaries: validators.canaries().to_vec(),
            };
            let command = |test| test_command(&run, validators, binary, test);
            let entry = |command: &Command| {
                test_entry("lactose-rhi-vulkan", RACING, command, &verdict, &passed)
            };
            let racing = command(RACING);
            if validators == GpuAssisted {
                assert_eq!(given(&racing), [Some("false".to_owned())]);
                assert_eq!(entry(&racing), format!("{head}  set for it alone, {POST}=false\n"));
            } else {
                assert_eq!(given(&racing), [None]);
                assert_eq!(entry(&racing), head);
            }
            assert!(!run.canaries.is_empty());
            for (canary, _) in &run.canaries {
                assert_eq!(given(&command(canary)), [None], "{validators:?} {canary}");
                assert_eq!(entry(&command(canary)), head, "{validators:?} {canary}");
            }
            // The entry reads the command, not the table: a process not given the setting is
            // not said to have it.
            assert_eq!(entry(&test_command(&run, Plain, binary, RACING)), head);
        }
    }

    /// The step fails on a test given settings of its own that no binary lists under its
    /// name, as one moved into a module of its own would be.
    #[test]
    fn a_test_given_settings_of_its_own_no_binary_holds_fails_the_step() {
        use vulkan::Validators::{GpuAssisted, Plain};
        let other = "conformance::a_case".to_owned();
        let moved = "conformance::racing::submits_racing_on_one_queue_keep_their_order".to_owned();
        assert_eq!(unheld_alone(GpuAssisted, &[other.clone(), RACING.to_owned()]), [] as [&str; 0]);
        assert_eq!(unheld_alone(GpuAssisted, &[other.clone(), moved]), [RACING]);
        assert_eq!(unheld_alone(GpuAssisted, &[]), [RACING]);
        assert_eq!(unheld_alone(Plain, &[other]), [] as [&str; 0]);
    }

    #[test]
    fn with_no_driver_the_mac_gates_on_both_and_gpu_assisted_on_kosmickrisp() {
        use vulkan::Driver::{KosmicKrisp, MoltenVk, System};
        let drivers = |args: &[&str]| GpuArgs::parse(args).map(|parsed| parsed.drivers);
        if cfg!(target_os = "macos") {
            assert_eq!(drivers(&[]).unwrap(), [MoltenVk, KosmicKrisp]);
            assert_eq!(drivers(&["--only", "vulkan"]).unwrap(), [MoltenVk, KosmicKrisp]);
            assert_eq!(drivers(&["--gpu-assisted"]).unwrap(), [KosmicKrisp]);
        } else {
            assert!(drivers(&["--only", "vulkan"]).unwrap_err().contains("name the driver"));
        }
        let only = ["--only", "vulkan"];
        assert_eq!(drivers(&[&["--driver", "moltenvk"], &only[..]].concat()).unwrap(), [MoltenVk]);
        assert_eq!(
            drivers(&["--only", "vulkan", "--driver", "system", "--adapter", "M1"]).unwrap(),
            [System]
        );
        assert!(drivers(&["--driver", "moltenvk", "--driver", "kosmickrisp"]).is_err());
        assert!(drivers(&["--driver", "metal"]).is_err());
        let adapter = drivers(&["--only", "vulkan", "--adapter", "M1"]);
        if cfg!(target_os = "macos") {
            assert!(adapter.unwrap_err().contains("--driver system"));
        }
    }

    #[test]
    fn the_client_step_is_asked_once_and_runs_in_the_vulkan_step() {
        let client = |args: &[&str]| GpuArgs::parse(args).map(|parsed| parsed.client);
        let driver = ["--driver", "moltenvk"];
        assert!(!client(&driver).unwrap());
        assert!(client(&[&driver[..], &["--client"]].concat()).unwrap());
        assert!(client(&[&driver[..], &["--only", "vulkan", "--client"]].concat()).unwrap());
        assert!(client(&[&driver[..], &["--client", "--client"]].concat()).is_err());
        if cfg!(target_os = "macos") {
            // The Metal step runs the client too, on the Metal backend.
            let metal = client(&[&driver[..], &["--only", "metal", "--client"]].concat());
            assert!(metal.unwrap());
            // It reads the shaders this host cooks, which code cooked elsewhere is not.
            let cooked = ["--only", "metal", "--cooked", "code", "--client"];
            let cooked = client(&[&driver[..], &cooked[..]].concat());
            assert!(cooked.unwrap_err().contains("drop `--cooked`"));
        }
    }

    #[test]
    fn an_adapter_is_one_name_given_once() {
        let system = ["--only", "vulkan", "--driver", "system"];
        let with = |more: &[&'static str]| {
            GpuArgs::parse(&[&system[..], more].concat()).map(|parsed| parsed.adapter)
        };
        assert_eq!(with(&["--adapter", "RX 9060"]).unwrap(), Some("RX 9060"));
        assert_eq!(with(&[]).unwrap(), None);
        // An empty name is a part of every adapter's, so it would choose none.
        assert!(with(&["--adapter", ""]).unwrap_err().contains("not an empty one"));
        assert!(with(&["--adapter", "a", "--adapter", "b"]).unwrap_err().contains("given once"));
        assert!(with(&["--adapter"]).is_err());
    }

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

    #[test]
    fn each_client_run_passes_its_adapter_and_is_held_to_it() {
        let chosen = measure::Chosen { asked: "(TM)".to_owned(), whole: false };
        let named = Some(&chosen);
        let dirs = [Path::new("shaders"), Path::new("client")];
        let adapter = |args: &[String]| {
            let at = args.iter().position(|arg| arg == "--adapter")?;
            args.get(at + 1).cloned()
        };
        let on = measure::ClientBackend::Vulkan;
        for arm in
            [ClientArm::Paced(0), ClientArm::Paced(200), ClientArm::Streamed, ClientArm::Walk]
        {
            let args = arm.args(on, named, dirs, "system");
            assert_eq!(adapter(&args).as_deref(), Some("(TM)"));
            assert_eq!(adapter(&arm.args(on, None, dirs, "system")), None);
        }
        for chosen in [named, None] {
            let unnamed = ClientArm::Unnamed.args(on, chosen, dirs, "system");
            assert_eq!(adapter(&unnamed).as_deref(), Some(NO_ADAPTER));
        }
        let close = "2026-12-01T08:50:00.000000Z  INFO lactose_app_client: the present side's \
                     close: 312 calls, 7 of them began with their oldest read pending, 0 resets \
                     of a reached encoder refused";
        let line = |adapter: &str| {
            format!(
                "2026-12-01T08:50:00.000000Z  INFO lactose_app_client: DeviceInfo {{ backend: \
                 \"vulkan\", adapter: \"{adapter}\", driver: \"d\" }}"
            )
        };
        // On the adapter named: its figure.
        let own = client_ended(0, &format!("{}\n{close}\n", line("AMD Radeon(TM) Graphics")));
        let (verdict, shown, recorded) = ClientArm::Paced(200).judge(on, named, &own, false);
        assert_eq!(verdict.failure, None);
        assert!(shown.starts_with("7 of 312 calls"), "{shown}");
        assert_eq!(recorded, own);
        // On another: refused, and neither the report's figure nor its close line recorded.
        let discrete = line("AMD Radeon RX 9060 XT");
        let other = client_ended(0, &format!("{discrete}\n{close}\n"));
        let (verdict, shown, recorded) = ClientArm::Paced(0).judge(on, named, &other, false);
        assert!(verdict.failure.unwrap().contains("`AMD Radeon RX 9060 XT`"));
        assert_eq!(shown, "no figure recorded: the run is not the adapter's");
        assert_eq!(recorded.text(), format!("{discrete}\n"));
        // With none named, the same run is the loader's first's, and its figure stands.
        let (verdict, ..) = ClientArm::Paced(0).judge(on, None, &other, false);
        assert_eq!(verdict.failure, None);
        // A whole name is held whole: a device whose name contains it is another.
        let whole = measure::Chosen { asked: "AMD Radeon RX 9060".to_owned(), whole: true };
        let (verdict, ..) = ClientArm::Paced(0).judge(on, Some(&whole), &other, false);
        assert!(verdict.failure.unwrap().contains("whose name is not `AMD Radeon RX 9060`"));
    }

    /// `vulkaninfo`'s listing of `names`, as it ended.
    fn listing(names: &[&str]) -> vulkan::Ended {
        let gpus: String = names
            .iter()
            .enumerate()
            .map(|(n, name)| format!("GPU{n}:\n\tdeviceName = {name}\n"))
            .collect();
        vulkan::Ended { stdout: gpus, ..client_ended(0, "") }
    }

    /// `gpu`'s refusal of an `--adapter` before anything runs: under each driver, of the
    /// devices listed under it, and nothing listed where none is named or no Vulkan step runs.
    /// Off macOS, where no Metal step runs, `--only metal` leaves no step and is refused.
    #[test]
    fn gpu_chooses_its_adapter_of_the_listed_devices_before_anything_runs() {
        let parsed =
            |more: &[&'static str]| GpuArgs::parse(&[&["--driver", "system"][..], more].concat());
        let args = |more: &[&'static str]| parsed(more).unwrap();
        let unlisted = |_| -> Result<vulkan::Ended, String> { panic!("nothing is listed") };
        assert_eq!(super::chosen_adapters(&args(&[]), unlisted), Ok(Vec::new()));
        let metal = parsed(&["--only", "metal", "--adapter", "M1"]);
        if cfg!(target_os = "macos") {
            let metal = metal.unwrap();
            assert_eq!(super::chosen_adapters(&metal, unlisted), Ok(Vec::new()));
        } else {
            assert_eq!(metal.err().as_deref(), Some("no step to run"));
        }
        let desktop = |_| Ok(listing(&["AMD Radeon RX 9060 XT", "AMD Radeon(TM) Graphics"]));
        let chosen = super::chosen_adapters(&args(&["--adapter", "(TM)"]), desktop).unwrap();
        let tm = measure::Chosen { asked: "(TM)".to_owned(), whole: false };
        assert_eq!(chosen, [(vulkan::Driver::System, tm.clone())]);
        let two = super::chosen_adapters(&args(&["--adapter", "Radeon"]), desktop).unwrap_err();
        assert!(two.starts_with("under system: `--adapter Radeon` is a part of 2"), "{two}");
        let m1 = |_| Ok(listing(&["Apple M1", "Apple M1"]));
        assert!(super::chosen_adapters(&args(&["--adapter", "Apple M1"]), m1).is_err());
        let failed = |_| Err("`vulkaninfo` did not run".to_owned());
        let failed = super::chosen_adapters(&args(&["--adapter", "(TM)"]), failed).unwrap_err();
        assert_eq!(failed, "under system: `vulkaninfo` did not run");
        // Each driver's step is held to its own choice, and one given `--adapter` that no
        // choice reached fails rather than run unheld.
        let named = args(&["--adapter", "(TM)"]);
        let both = [
            (vulkan::Driver::MoltenVk, measure::Chosen { asked: "(TM)".to_owned(), whole: true }),
            (vulkan::Driver::System, tm.clone()),
        ];
        assert_eq!(super::driver_choice(&both, vulkan::Driver::System, &named), Ok(Some(&tm)));
        assert_eq!(super::driver_choice(&[], vulkan::Driver::System, &args(&[])), Ok(None));
        let lost = super::driver_choice(&both[..1], vulkan::Driver::System, &named).unwrap_err();
        assert!(lost.starts_with("`--adapter (TM)` reached a run with no"), "{lost}");
        let unasked = super::driver_choice(&both, vulkan::Driver::System, &args(&[]));
        assert!(unasked.unwrap_err().contains("reached a run given no `--adapter`"));
    }

    /// The Vulkan step held to the device chosen by the one device test that logs its
    /// `DeviceInfo`: its device's twin, a device a part name does not name, and no line fail it.
    #[test]
    fn the_vulkan_step_is_held_to_the_adapter_chosen_by_its_device_test() {
        let test = format!("device::{DEVICE_INFO_TEST}");
        let native = "NVIDIA GeForce RTX 4070 Laptop GPU";
        let info = |adapter: &str| {
            format!(
                "DeviceInfo {{ backend: \"vulkan\", adapter: \"{adapter}\", driver: \"d\" }}\n\
                 Capabilities {{ multi_draw_indirect: true }}\ntest ... ok\n"
            )
        };
        let whole = measure::Chosen { asked: native.to_owned(), whole: true };
        let (kept, refused) = kept_device(&test, &info(native), Some(&whole)).unwrap();
        assert_eq!((kept.len(), refused), (2, None));
        let twin = format!("Microsoft Direct3D12 ({native})");
        let (kept, refused) = kept_device(&test, &info(&twin), Some(&whole)).unwrap();
        assert!(kept[0].contains(&twin));
        let refused = refused.expect("the twin");
        assert!(refused.contains(&format!("whose name is not `{native}`")), "{refused}");
        let part = measure::Chosen { asked: "(TM)".to_owned(), whole: false };
        let refused = kept_device(&test, &info(native), Some(&part)).unwrap().1.unwrap();
        assert!(refused.contains("does not contain `(TM)`"), "{refused}");
        let silent = kept_device(&test, "test ... ok\n", Some(&whole)).unwrap().1.unwrap();
        assert!(silent.contains("logged no `DeviceInfo` line"), "{silent}");
        // With none chosen, the line is kept and holds nothing; another test keeps nothing.
        assert_eq!(kept_device(&test, &info(&twin), None).unwrap().1, None);
        assert_eq!(kept_device("device::another", &info(&twin), Some(&whole)), None);
    }

    /// Each step's runs name their backend: the binary's default is Metal on macOS, which a
    /// run under a Vulkan driver must not take. The Metal step's run under both of Metal's
    /// validators, an inherited adapter's name cleared, and judged as under them.
    #[test]
    fn each_client_run_names_its_step_s_backend() {
        let dirs = [Path::new("shaders"), Path::new("client")];
        let backend = |args: &[String]| {
            let at = args.iter().position(|arg| arg == "--backend")?;
            assert_eq!(args.iter().filter(|arg| *arg == "--backend").count(), 1, "{args:?}");
            args.get(at + 1).cloned()
        };
        for arm in client_arms(METAL_CLIENT_LAG) {
            for (asked, named) in [
                (measure::ClientBackend::Vulkan, "vulkan"),
                (measure::ClientBackend::Metal, "metal"),
            ] {
                let args = arm.args(asked, None, dirs, named);
                assert_eq!(backend(&args).as_deref(), Some(named), "{arm:?}");
            }
        }
        let run =
            vulkan::Run { set: Vec::new(), cleared: Vec::new(), metal: true, canaries: vec![] };
        for driver in [vulkan::Driver::MoltenVk, vulkan::Driver::KosmicKrisp] {
            assert_eq!(ClientUnder::Vulkan(&run, driver).backend(), measure::ClientBackend::Vulkan);
        }
        let metal = ClientUnder::Metal;
        assert_eq!(metal.backend(), measure::ClientBackend::Metal);
        assert!(metal.metal());
        let mut command = Command::new("client");
        metal.apply(&mut command);
        let envs: Vec<(String, Option<String>)> = command
            .get_envs()
            .map(|(name, value)| {
                let text = |s: &std::ffi::OsStr| s.to_string_lossy().into_owned();
                (text(name), value.map(text))
            })
            .collect();
        for (name, value) in vulkan::METAL_VALIDATION {
            assert!(envs.contains(&(name.to_owned(), Some(value.to_owned()))), "{envs:?}");
        }
        for cleared in ["LACTOSE_GPU_ADAPTER", vulkan::METAL_WRAPPER] {
            assert!(envs.contains(&(cleared.to_owned(), None)), "{envs:?}");
        }
    }

    /// The run over the cooked scene names its packs, its region and the fixed-frame mode, whose
    /// dump and cache are its own beside the other runs'; and passes on its outcome alone: a pack
    /// mounted, the frames run, presented or not, and one of them compared, with a pixel surely
    /// of each of the scene's instances.
    #[test]
    fn the_run_over_the_cooked_scene_passes_on_every_instance_held_to_the_reference() {
        const DROPPED: &str = "drew: 0, held: 0, shed: 0, dropped: 606";
        let on = measure::ClientBackend::Metal;
        let dirs = [Path::new("shaders"), Path::new("client")];
        let args = ClientArm::Streamed.args(on, None, dirs, "metal");
        let packs = Path::new("client").join("packs").to_string_lossy().into_owned();
        let at = args.iter().position(|arg| *arg == "--packs").expect("the packs");
        assert_eq!(args[at + 1..at + 6], [&packs, "--region", CLIENT_REGION.0, "--fixed", "600"]);
        assert!(args.iter().any(|arg| arg.contains("metal-streamed.cache")), "{args:?}");
        assert!(args.last().is_some_and(|dump| dump.contains("metal-streamed.dump")), "{args:?}");
        assert!(!args.iter().any(|arg| arg == "--seconds"), "{args:?}");

        let outcome = |instances: usize| {
            let surely = vec!["108"; instances].join(", ");
            vulkan::Ended {
                stdout: format!(
                    "Outcome {{ packs: 1, frames: 606, drew: 600, held: 0, shed: 0, dropped: 0, \
                     busy: 0, counts: Some(Counts {{ drawn: 12803, clear: 181215, margin: 2590 \
                     }}), surely: Some([{surely}]), messages: 0, recoveries: 0 }}\n"
                ),
                ..client_ended(0, "")
            }
        };
        let judged = |ended: &vulkan::Ended| ClientArm::Streamed.judge(on, None, ended, false);
        let (verdict, shown, _) = judged(&outcome(CLIENT_REGION.1));
        assert_eq!(verdict.failure, None, "{shown}");
        assert!(shown.starts_with("Outcome { packs: 1, "), "{shown}");
        let failure = |ended: &vulkan::Ended| judged(ended).0.failure.unwrap_or_default();
        let short = failure(&outcome(CLIENT_REGION.1 - 1));
        assert!(short.contains("63 instances were drawn, where the scene has 64"), "{short}");
        let altered = |old: &str, new: &str| {
            let mut ended = outcome(CLIENT_REGION.1);
            assert!(ended.stdout.contains(old), "{old}");
            ended.stdout = ended.stdout.replace(old, new);
            ended
        };
        let few = failure(&altered("frames: 606, drew: 600", "frames: 6, drew: 0"));
        assert_eq!(few, "6 frames ran, where 600 were asked for");
        assert_eq!(failure(&altered("packs: 1", "packs: 0")), "the run mounted no pack");
        let dropped = altered("drew: 600, held: 0, shed: 0, dropped: 0", DROPPED);
        assert_eq!(judged(&dropped).0.failure, None, "a window dropped every present");
        assert!(failure(&client_ended(0, "")).contains("no `Outcome` line"));
        let differs = "lactose-app-client: InvalidData: pixel (3, 4) differs\n";
        assert_eq!(failure(&client_ended(1, differs)), "the test failed");
        let mut warned = outcome(CLIENT_REGION.1);
        "2026-12-22T08:50:00.000000Z  WARN lactose_app_client: x\n".clone_into(&mut warned.stderr);
        assert!(failure(&warned).contains("at warn or above"));
    }

    /// The walk's run names its own packs, its region and its game, its dump and cache beside
    /// the other runs'; and passes on its outcome alone, as the run over the cooked scene does,
    /// where its frame was held to the whole crowd.
    #[test]
    fn the_walk_s_run_passes_on_its_whole_crowd_held_to_the_host_s() {
        let on = measure::ClientBackend::Metal;
        let dirs = [Path::new("shaders"), Path::new("client")];
        let args = ClientArm::Walk.args(on, None, dirs, "metal");
        let packs = Path::new("client").join("walk").join("packs").to_string_lossy().into_owned();
        let at = args.iter().position(|arg| *arg == "--packs").expect("the packs");
        let own = [&packs, "--region", WALK_REGION.0, "--walk", "--fixed", measure::WALK_FRAMES];
        assert_eq!(args[at + 1..at + 7], own);
        assert!(args.iter().any(|arg| arg.contains("metal-walk.cache")), "{args:?}");
        assert!(args.last().is_some_and(|dump| dump.contains("metal-walk.dump")), "{args:?}");

        let ran = |frames: u32, characters: usize| vulkan::Ended {
            stdout: format!(
                "Outcome {{ packs: 2, frames: {frames}, drew: 140, held: 0, shed: 0, dropped: 0, \
                 busy: 0, joined: Some(60), counts: Some(Counts {{ drawn: 5, clear: 6, margin: 7 \
                 }}), surely: None, walk: Some(Walk {{ skinned: Skinned {{ characters: {characters}, vertices: \
                 1245184 }} }}), messages: 0, recoveries: 0 }}\n"
            ),
            ..client_ended(0, "")
        };
        let outcome = |characters| ran(210, characters);
        let judged = |ended: &vulkan::Ended| ClientArm::Walk.judge(on, None, ended, false);
        let (verdict, shown, _) = judged(&outcome(WALK_REGION.1));
        assert_eq!(verdict.failure, None, "{shown}");
        assert!(shown.starts_with("Outcome { packs: 2, "), "{shown}");
        assert!(shown.contains("joined: Some(60)"), "which picture the run compared: {shown}");
        let failure = |ended: &vulkan::Ended| judged(ended).0.failure.unwrap_or_default();
        let short = failure(&outcome(WALK_REGION.1 - 1));
        assert!(short.contains("255 characters were held"), "{short}");
        let early = failure(&ran(209, WALK_REGION.1));
        assert!(early.contains("209 frames ran, where 150 from the join"), "{early}");
        let differs = "lactose-app-client: InvalidData: character 3, vertex 4: ...\n";
        assert_eq!(failure(&client_ended(1, differs)), "the test failed");
    }

    /// On the Metal backend the unnamed run passes on Metal's own `NotFound`, and not on
    /// Vulkan's.
    #[test]
    fn the_unnamed_run_on_metal_passes_on_metal_s_not_found() {
        let metal = measure::ClientBackend::Metal;
        let refused = format!(
            "lactose-app-client: NotFound: no Metal device's name contains `{NO_ADAPTER}`: Apple \
             M1\n"
        );
        let judged = |ended: &vulkan::Ended| ClientArm::Unnamed.judge(metal, None, ended, false);
        let (verdict, shown, _) = judged(&client_ended(1, &refused));
        assert_eq!(verdict.failure, None, "{shown}");
        let other = unnamed_refusal(measure::ClientBackend::Vulkan);
        let other = format!("lactose-app-client: {other}\n");
        let failure = judged(&client_ended(1, &other)).0.failure.unwrap_or_default();
        assert!(failure.contains("did not end on the backend's"), "{failure}");
    }

    #[test]
    fn the_unnamed_run_passes_on_the_backend_s_not_found_and_exit_1_alone() {
        let on = measure::ClientBackend::Vulkan;
        let judged = |ended: &vulkan::Ended| ClientArm::Unnamed.judge(on, None, ended, false);
        let refused = format!(
            "lactose-app-client: NotFound: no adapter named like `{NO_ADAPTER}`; the loader offers \
             [\"Apple M1\"]\n"
        );
        let (verdict, shown, _) = judged(&client_ended(1, &refused));
        assert_eq!(verdict.failure, None, "{shown}");
        assert!(shown.starts_with("refused, as asked"), "{shown}");
        let failure = |ended: &vulkan::Ended| judged(ended).0.failure.unwrap_or_default();
        assert!(failure(&client_ended(0, "ran")).contains("did not end on the backend's"));
        assert!(failure(&client_ended(101, &refused)).contains("exit status: 101"));
        let other = refused.replace(NO_ADAPTER, "Apple");
        assert!(failure(&client_ended(1, &other)).contains("did not end on the backend's"));
        let message = format!("message: Message {{ id: \"VUID-x\" }}\n{refused}");
        assert!(failure(&client_ended(1, &message)).contains("message"));
        let killed = vulkan::Ended {
            killed_at: Some(std::time::Duration::from_secs(125)),
            ..client_ended(1, &refused)
        };
        assert!(failure(&killed).contains("past its deadline"));
    }

    /// Each count is read, the refused resets' among them, and a close line without the
    /// refused resets, an older client's, gives no figure, so that its run fails.
    #[test]
    fn the_present_sides_figure_is_read_from_its_close() {
        let close = |refused: &str| {
            format!(
                "2026-11-26T10:00:00.000000Z  INFO lactose_app_client: the present side's \
                 close: 312 calls, 7 of them began with their oldest read pending{refused}\n\
                 Outcome {{ frames: 300 }}\n"
            )
        };
        let figure = |calls, pending, refused| Some(PresentFigure { calls, pending, refused });
        let none = close(", 0 resets of a reached encoder refused");
        assert_eq!(present_figure(&none), figure(312, 7, 0));
        let some = close(", 268 resets of a reached encoder refused");
        assert_eq!(present_figure(&some), figure(312, 7, 268));
        assert_eq!(present_figure(&close("")), None);
        assert_eq!(present_figure(&close(", some resets of a reached encoder refused")), None);
        assert_eq!(present_figure("the present side's close: many calls"), None);
        assert_eq!(present_figure(""), None);
    }

    /// The registry's root as `ioreg -n Root -d1 -a` prints it, its console users a session
    /// switched away from and the console's, each locked as given, `None` with the key absent
    /// as while it is not; with no console session where `console` is `None`.
    fn root(background: Option<bool>, console: Option<Option<bool>>) -> String {
        let session = |on: bool, locked: Option<bool>| {
            let locked = locked.map_or_else(String::new, |locked| {
                format!("\t\t\t<key>CGSSessionScreenIsLocked</key>\n\t\t\t<{locked}/>\n")
            });
            format!(
                "\t\t<dict>\n{locked}\t\t\t<key>kCGSSessionOnConsoleKey</key>\n\t\t\t<{on}/>\n\
                 \t\t\t<key>kCGSSessionUserIDKey</key>\n\t\t\t<integer>501</integer>\n\t\t</dict>\n"
            )
        };
        let console = console.map_or_else(String::new, |locked| session(true, locked));
        format!(
            "<plist version=\"1.0\">\n<dict>\n\t<key>IOConsoleLocked</key>\n\t<false/>\n\
             \t<key>IOConsoleUsers</key>\n\t<array>\n{}{console}\t</array>\n\
             \t<key>IOKitBuildVersion</key>\n\t<string>Darwin</string>\n</dict>\n</plist>\n",
            session(false, background)
        )
    }

    /// The console session's lock is read, not another session's; with no session on the
    /// console the screen counts as locked.
    #[test]
    fn a_locked_screen_is_the_console_sessions() {
        assert!(!locked_in(&root(None, Some(None))));
        assert!(!locked_in(&root(None, Some(Some(false)))));
        assert!(locked_in(&root(None, Some(Some(true)))));
        assert!(!locked_in(&root(Some(true), Some(None))), "a background session's lock");
        assert!(locked_in(&root(Some(false), Some(Some(true)))));
        assert!(locked_in(&root(Some(false), None)), "the login window");
        let empty = "<dict>\n\t<key>IOConsoleUsers</key>\n\t<array/>\n</dict>";
        assert!(locked_in(empty));
        assert!(locked_in("<dict>\n\t<key>IOKitBuildVersion</key>\n</dict>"));
    }

    /// A screen locked before a client run fails that run; the run exits 3 only where every
    /// failure is such a run, under each driver, and otherwise fails as it would.
    #[test]
    fn a_locked_screen_exits_3_only_where_the_runs_it_kept_are_the_only_failures() {
        // One driver's step: its failed device tests, then its two client runs, before each
        // of which the registry read `roots`.
        let step = |tests: &[&str], roots: [&str; 2]| {
            let mut failed: Vec<String> = tests.iter().map(|&test| test.to_owned()).collect();
            let mut locked = 0;
            for (root, arm) in roots.into_iter().zip(["plain", "lagged"]) {
                if locked_in(root) {
                    failed.push(format!("client, {arm} (not run: the screen is locked)"));
                    locked += 1;
                }
            }
            vulkan_verdict(&failed, locked).err()
        };
        let (open, shut) = (root(None, Some(None)), root(None, Some(Some(true))));
        assert!(step(&[], [&open, &open]).is_none());
        let after_plain = || step(&[], [&open, &shut]).expect("the lagged run not run");
        let both = || step(&[], [&shut, &shut]).expect("neither run");
        let test = |roots| step(&["swapchain::a_test"], roots).expect("a test failed");
        assert!(locked_alone(&[after_plain()]));
        assert!(locked_alone(&[after_plain(), both()]), "both drivers locked");
        assert!(!locked_alone(&[test([&shut, &shut])]), "a test failed beside the lock");
        assert!(!locked_alone(&[both(), test([&open, &open])]), "the other driver's test");
        let metal = Failed::from("the Metal step ended with 1".to_owned());
        assert!(!locked_alone(&[metal, both()]), "the Metal step failed");
        assert!(!locked_alone(&[]), "nothing failed");
    }

    #[test]
    fn the_device_tests_are_rhi_vulkans_canary_and_swapchain_modules_and_eight_test_targets() {
        let library: Vec<&str> = DEVICE_TESTS
            .iter()
            .filter(|(_, target, _)| target.is_none())
            .map(|(_, _, prefix)| *prefix)
            .collect();
        assert_eq!(library, ["canary::", "swapchain::"]);
        // Each test target by its name too: another binary's name would run the wrong one.
        let targets: Vec<(&str, &str, &str)> = DEVICE_TESTS
            .iter()
            .filter_map(|(package, target, prefix)| Some((*package, (*target)?, *prefix)))
            .collect();
        assert_eq!(
            targets,
            [
                ("lactose-rhi-vulkan", "integration", ""),
                ("lactose-render-graph", "integration", "device::"),
                ("lactose-renderer", "integration", "device::"),
                ("lactose-app-client", "integration", "extract::"),
                ("lactose-app-client", "integration", "upload::"),
                ("lactose-app-client", "integration", "gpu::"),
                ("lactose-app-client", "integration", "recovery::vulkan::"),
                ("lactose-terrain", "integration", "device::"),
            ]
        );
    }

    #[test]
    fn a_canary_is_heard_in_each_phrasing_seen_and_no_other_misuse_is() {
        let [(_, api, _), (_, shader, _)] = METAL_CANARIES;
        for (phrasings, text, heard) in [
            // Xcode 27.2 on the M1; Xcode 26.6 on the hosted runner wrote the same phrase.
            (
                api,
                "validateComputeFunctionArguments:1043: failed assertion `Compute \
                 Function(canary): missing Buffer binding at index 0 for o[0].'",
                Some("missing Buffer binding at index 0"),
            ),
            // Xcode 16.4 on the oldest runner.
            (
                api,
                "validateComputeFunctionArguments:1056: failed assertion `Compute \
                 Function(canary): missing buffer binding at index 0 for o[0].'",
                Some("missing buffer binding at index 0"),
            ),
            // Xcode 27.2 on the M1.
            (
                shader,
                "Invalid Metal usage: Invalid store in 'device' or 'constant' address space at \
                 offset 4194304, executing compute function: \"canary\" \nMTLBuffer: <no label>",
                Some(
                    "Invalid store in 'device' or 'constant' address space at offset 4194304, \
                     executing compute function: \"canary\"",
                ),
            ),
            // Xcode 26.6 on the hosted runner.
            (
                shader,
                "Invalid device store at offset 4194304, executing kernel function: \"canary\" \
                 encoder: \"0\", dispatch: 0",
                Some(
                    "Invalid device store at offset 4194304, executing kernel function: \"canary\"",
                ),
            ),
            // Another binding index, another kernel's store, another offset, a load.
            (
                api,
                "failed assertion `Compute Function(canary): missing buffer binding at index 1 \
                 for at[0].'",
                None,
            ),
            (
                shader,
                "Invalid device store at offset 4194304, executing kernel function: \"cull\" \
                 encoder: \"0\", dispatch: 0",
                None,
            ),
            (
                shader,
                "Invalid store in 'device' or 'constant' address space at offset 64, executing \
                 compute function: \"canary\"",
                None,
            ),
            (
                shader,
                "Invalid device load at offset 4194304, executing kernel function: \"canary\"",
                None,
            ),
        ] {
            assert_eq!(said(phrasings, text), heard, "{text}");
        }
    }
}
