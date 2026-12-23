//! `surface-dispatch`: what the presence of a cooked `switch` of 16 and 128 surfaces costs a
//! frame that draws the standard surface alone, and what 1, 16, 64 and 128 surfaces add to the
//! pipelines' creation (`docs/proposals/artist-surfaces.md`; milestone 3 plan, section 3).
//!
//! The surfaces are generated (`surfaces.rs`) into a copy of `shaders/`, cooked with the pinned
//! Slang, and read by `scene-500k`'s two tests as they are, `the_fields_pipelines` and
//! `the_fields_frame_at_each_station`, each process given another build's cooked shaders. Four
//! parts, in this order, each a run of its own under `--part`: the cooks with their proofs
//! ([`Part::Cooks`]), Metal's own cache warmed ([`Part::WarmUp`]), the frames
//! ([`Part::Frames`]) and the creation ([`Part::Creation`]).
//!
//! # What is read, and how
//!
//! A frame's figure is the unlit median of sixty frames of `field-500k` at each station, `near`,
//! `far` and `away`. On Metal a set is six processes, the builds of 1, 16, 128, 128, 16 and 1
//! surfaces, against drift. c(T) at a station is the mean of T's two medians less the mean of
//! 1's two. n, the noise, is the largest of two things: the difference between one build's two
//! processes at one station, over the builds and the stations; and the largest difference
//! between two builds' means at `away`, which draws no triangle. A set is discarded where a
//! process is refused by [`condition::trusted`] or gives no reading, or where a build of one
//! surface is not within a twentieth of `scene-500k`'s 3.25 ms at `near` and 3.60 ms at `far` on
//! the M1; a discarded set has its file, which says why. Where n is above 0.03 ms the set is run
//! once more, both have their files, and the one with the smaller n is read. At most three sets
//! are run, discarded ones among them; if none stands the frame was not read. A layered driver
//! has one process a build, whose medians and their differences from 1's are printed and held to
//! nothing: no c, no n and no check.
//!
//! # The rules of the outcome, fixed before any figure was read
//!
//! - **A cost is real** when c(T) at a station exceeds both 0.05 ms and 3n, and the first three
//!   processes and the last three give it one sign.
//! - **Against the bound of 0.10 ms**, c(T) at a station is *under* it when c(T) + n is below
//!   0.10 ms, *over* it when c(T) - n is above, and otherwise *within n of it*.
//! - **Nothing competes with the switch**, so no arm wins or loses: the emitted code, the
//!   proposal's rule and the plan's decision 5.21 give it the dispatch.
//! - **The frame's outcome** is, for Metal at `near` and `far`: c(16), c(128), n, whether each
//!   cost is real, and each as under, over or within n of the bound.
//! - **What the frame's figure is** stands in each file ([`SAID`]). The figure can refuse a
//!   count. It cannot show that a game's own set fits a frame.
//! - **The creation's outcome** is the cold and the warm total at each of 1, 16, 64 and 128
//!   surfaces on each backend, each one's difference from 1's, each cook's time and bytes and the
//!   cache's bytes, against no bound: no document holds one, and none is proposed.
//! - **A build that cannot be made**, whose process is killed or one of whose stages a compiler
//!   refuses, is over the bound at its count.
//! - **A set discarded, run again or not read** is said to be.
//!
//! The files state each outcome in those words and recommend nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::frame::{
    CACHE_VAR, Field, LAYOUT_VAR, PIPELINES_TEST, Rows, on_each, timed_in, untimed,
};
use super::{
    Backend, Cut, Devices, Header, Load, Machine, Measurement, OnDevice, Options, Run,
    SHADER_SOURCES, SHADERS_VAR, Sampler, Workspace, build, default_workers, device_rows, figures,
    header, held, nextest_args, no_run, read_file, replace_dir, shell_line, short_env,
    slang_compiler, surfaces, write,
};
use crate::condition::{self, Evidence, Facts, Layout, Sample, Watch, Watched};
use crate::test_targets::TARGET;
use crate::vulkan;

/// A part of `surface-dispatch`, which `--part` runs alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Every build cooked and held to its proofs.
    Cooks,
    /// Each build the frames draw compiled once by Metal, so that its own cache holds it.
    WarmUp,
    /// The frames of the builds of 1, 16 and 128 surfaces.
    Frames,
    /// The pipelines of the builds of 1, 16, 64 and 128, cold and warm.
    Creation,
}

impl Part {
    /// Every part, in the order a run with no `--part` takes them.
    pub const ALL: [Self; 4] = [Self::Cooks, Self::WarmUp, Self::Frames, Self::Creation];

    /// Its name on the command line and in its files'.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Cooks => "cooks",
            Self::WarmUp => "warm-up",
            Self::Frames => "frames",
            Self::Creation => "creation",
        }
    }
}

/// The surfaces of the builds whose frames are read: the engine's own, then the two the
/// proposal's bound names.
const FRAMED: [u32; 3] = [1, 16, 128];
/// The surfaces of the builds whose creation is read.
const CREATED: [u32; 4] = [1, 16, 64, 128];
/// The cold processes of each build and backend, each with a cook of its own.
const ROUNDS: u32 = 2;

/// The two cooked stages that call `surface_sample`: every other is the engine's in every build.
const SWITCHED: [&str; 2] = ["renderer/forward.fs_main", "renderer/gbuffer.fs_main"];

/// The stations, in the order of a [`Reading`]'s medians.
const STATIONS: [&str; 3] = ["near", "far", "away"];
/// Where [`STATIONS`] has the one that draws no triangle.
const AWAY: usize = 2;
/// The M1's medians at `near` and `far` that a set's builds of one surface are held to within a
/// twentieth of, in microseconds: `scene-500k`'s of 22 and 23 December 2026.
const BASE_US: [i64; 2] = [3_250, 3_600];
/// The noise above which a set is run once more, in half microseconds: 0.03 ms.
const NOISY: i64 = 60;
/// The least cost that is real, in half microseconds: 0.05 ms.
const REAL: i64 = 100;
/// The bound on a frame's cost, in half microseconds: 0.10 ms.
const BOUND: i64 = 200;

/// The most bytes a serialised pipeline archive may have on Metal.
const ARCHIVE_MOST: u64 = 64 << 20;

/// Past nextest's own end of a test, five minutes, with room for cargo.
const DEADLINE: Duration = Duration::from_secs(600);

/// What each file of the frames says of its figure.
const SAID: &str = "No generated surface is drawn: `Renderer::admit` refuses every surface but \
                    zero, and this lane leaves that. The figure is for arithmetic cases, \
                    `SurfaceInput` as it is, and the drawn surface at case 0. Cases that sample, a \
                    wider `SurfaceInput`, or a later case may cost more; none is read. What a drawn \
                    surface costs is its own code's and is not read either. The figure can refuse a \
                    count. It cannot show that a game's own set fits a frame";
/// What no file of this measurement reads.
const NOT_READ: &str = "what surfaces that differ between neighbouring pixels cost, whether a \
                        sort by surface repays itself, and this measurement on a discrete GPU \
                        under Vulkan. The decision on `docs/proposals/artist-surfaces.md` says \
                        whether any is owed";
/// What the creation's file says of a cold process.
const COLD: &str = "a start from an empty pipeline cache, with the 32 fragment functions new to \
                    Metal and compiled from source, as the client does today: each cold process has \
                    a cook with a salt of its own, which reaches every case of the `gbuffer` and \
                    `forward` fragment stages. The other stages come from Metal's own per-user \
                    cache, which lies under both backends and which one process on the build of one \
                    surface fills first, its figures discarded. Architecture section 2 has a \
                    metallib and no source compiled at run time; a client built so is not what this \
                    reads";

/// What a build's marker of a backend says once Metal has compiled it.
const WARMED: &str = "warm";
/// The file in a salted build's directory that says a cold process has had it.
const USED: &str = "used";
/// The file in the measurement's directory that names the commit its builds were cooked at. It
/// is there only where every build holds its proofs.
const COOKED_AT: &str = "cooked-at";

/// `surface-dispatch`: the parts `--part` names, or all of them in order.
///
/// # Errors
///
/// A cook, a proof or a process failed, or a set of frames was discarded: its file says so too.
pub(super) fn run_surface_dispatch(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    out: &Path,
    devices: &mut Devices,
) -> Result<Vec<PathBuf>, String> {
    let dir = workspace.target_dir.join("measure").join(m.name);
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let cut = Cut { root: workspace.root.clone(), sdk: None, home: home.map(PathBuf::from) };
    let shaders = dir.join(build_name(1)).join("shaders");
    let facts = Facts::read();
    let field = Field { workspace, options, machine, m, out, shaders, dir, facts };
    let dispatch = Dispatch { field, cut };
    let backends = backends(options, cfg!(target_os = "macos"));
    let parts = options.part.map_or_else(|| Part::ALL.to_vec(), |part| vec![part]);
    let mut written = Vec::new();
    for part in parts {
        let files = if part == Part::Cooks {
            dispatch.cooks(&backends)
        } else {
            on_each(backends.iter().copied(), |backend| {
                let device = match backend {
                    Backend::Metal => None,
                    Backend::Vulkan(driver) => {
                        let device = devices.get(workspace, options, driver)?;
                        held(options.adapter.as_deref(), device.chosen.as_ref())?;
                        Some(device)
                    }
                };
                match part {
                    Part::Cooks | Part::WarmUp => dispatch.warm_up(backend, device),
                    Part::Frames => dispatch.frames(backend, device),
                    Part::Creation => dispatch.creation(backend, device),
                }
            })
        };
        match files {
            Ok(files) => written.extend(files),
            Err(why) => {
                for file in &written {
                    eprintln!("measure: wrote {}", file.display());
                }
                return Err(format!("{}: {why}", part.name()));
            }
        }
    }
    Ok(written)
}

/// The backends of the run: every one [`Options::backends`] gives, but for KosmicKrisp where no
/// flag names it, which is not timed.
fn backends(options: &Options, mac: bool) -> Vec<Backend> {
    let mut backends = options.backends(mac);
    if options.driver.is_none() {
        backends.retain(|backend| *backend != Backend::Vulkan(vulkan::Driver::KosmicKrisp));
    }
    backends
}

/// Whether `backend` is a driver over Metal, whose frame is held to nothing (D170).
fn layered(backend: Backend) -> bool {
    use vulkan::Driver::{KosmicKrisp, MoltenVk};
    matches!(backend, Backend::Vulkan(MoltenVk | KosmicKrisp))
}

/// The directory of the build of `surfaces` with no salt, below the measurement's.
fn build_name(surfaces: u32) -> String {
    surfaces.to_string()
}

/// The directory of the salted build of `surfaces` that `backend`'s cold process of `round` has.
fn salted_name(backend: Backend, surfaces: u32, round: u32) -> String {
    format!("salted-{}-{surfaces}-{round}", backend.name())
}

/// The marker of [`Part::WarmUp`] in a build's directory.
fn warm_name(backend: Backend) -> String {
    format!("warm-{}", backend.name())
}

/// Whether a set of `backend` on a machine of `cpu` is held to the medians `scene-500k` has on
/// the M1. A short run's numbers mean nothing, so it is held to none.
fn held_to_base(backend: Backend, cpu: &str, short: bool) -> bool {
    backend == Backend::Metal && cpu == "Apple M1" && !short
}

/// Empties `dir`, the measurement's: every build and marker of an earlier run goes, and the
/// commit they were cooked at with them, so that no part reads a build of another cook.
fn emptied(dir: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("{}: {e}", dir.display());
    if dir.exists() {
        fs::remove_dir_all(dir).map_err(failed)?;
    }
    fs::create_dir_all(dir).map_err(failed)
}

/// What the proofs say of the build in the directory `build`, which is removed where they refuse
/// it, so that no part measures it.
fn kept(build: &Path, held: Result<(), String>) -> Result<(), String> {
    held.map_err(|why| {
        let name = build.file_name().unwrap_or_default().to_string_lossy();
        match fs::remove_dir_all(build) {
            Ok(()) => format!("{name}: {why}"),
            Err(e) => format!("{name}: {why}; and it could not be removed: {e}"),
        }
    })
}

/// The commit the builds in `dir` were cooked at.
///
/// # Errors
///
/// No cooks whose every build held its proofs stand there.
fn cooked_at(dir: &Path) -> Result<String, String> {
    fs::read_to_string(dir.join(COOKED_AT)).map_err(|_| {
        "no builds that hold their proofs are cooked: `--part cooks` makes them".to_owned()
    })
}

/// What the parts share: `scene-500k`'s processes, on this measurement's builds.
struct Dispatch<'a> {
    field: Field<'a>,
    cut: Cut,
}

/// One process of a test of `scene.rs`.
struct Process {
    /// The figures it printed, those of one that failed after printing them among them.
    found: Rows,
    /// Why it failed, in its own words.
    failed: Option<String>,
    /// Whether it was killed for its time.
    killed: bool,
    /// Every reason [`condition::trusted`] refuses it.
    refused: Vec<String>,
    samples: Vec<Sample>,
    load: (String, String),
    seconds: f64,
    /// What it wrote to its standard output, no path of this machine in it.
    output: String,
}

impl Process {
    /// Why it is no reading, where it is none.
    fn against(&self) -> Option<String> {
        self.failed.clone().or_else(|| {
            (!self.refused.is_empty()).then(|| format!("refused: {}", self.refused.join("; ")))
        })
    }

    /// Its figures' rows of how it ran, named for `name`.
    fn ran(&self, name: &str) -> Rows {
        let mut rows = vec![
            (format!("{name}.seconds"), format!("{:.1}", self.seconds)),
            (format!("{name}.load_before"), self.load.0.clone()),
            (format!("{name}.load_after"), self.load.1.clone()),
        ];
        if let Some(why) = &self.failed {
            rows.push((format!("{name}.failed"), why.clone()));
        }
        if !self.refused.is_empty() {
            rows.push((format!("{name}.refused"), self.refused.join("; ")));
        }
        rows
    }
}

impl Dispatch<'_> {
    fn dir(&self, name: &str) -> PathBuf {
        self.field.dir.join(name)
    }

    /// `text` with no path of this machine in it.
    fn cut(&self, text: &str) -> String {
        self.cut.text(&replace_dir(
            text,
            &self.field.workspace.target_dir.to_string_lossy(),
            "target",
        ))
    }

    /// The process of `test` on `device` with the cooked shaders of the build `name` and
    /// `extra`, watched as `scene-500k`'s is and judged by the same rule. `framed` says it is to
    /// have counted the frames that read no time.
    fn process(
        &self,
        run: Run,
        device: Option<&OnDevice>,
        name: &str,
        extra: &[(&str, &Path)],
        layout_failures: &[String],
        framed: bool,
    ) -> Result<Process, String> {
        let shaders = self.dir(name).join("shaders");
        let mut env = vec![(SHADERS_VAR, shaders.as_path())];
        env.extend_from_slice(extra);
        let mut command = self.field.command(run, TARGET, device, &env);
        let watch = Watch::start();
        let sampler = Sampler::start();
        let began = Instant::now();
        let ended = vulkan::run_bounded(&mut command, DEADLINE);
        let seconds = began.elapsed().as_secs_f64();
        let load = match sampler.stop() {
            Load::Averages { before, after } => (before, after),
            Load::Idle(share) => {
                let share = share.map_or_else(|why| why, |share| format!("{share:.1}% idle"));
                (share.clone(), share)
            }
        };
        let Watched { samples, parted } = watch.stop();
        let ended = ended.map_err(|e| format!("cannot run the test: {e}"))?;
        let found = figures(&ended.stdout)?;
        let mut failed = (!ended.succeeded).then(|| self.cut(&message(&ended)));
        let mut untimed_frames = Vec::new();
        if framed && failed.is_none() {
            match untimed(&found) {
                Ok(counts) => untimed_frames = counts,
                Err(why) => failed = Some(why),
            }
        }
        let evidence =
            Evidence { samples: &samples, parted, untimed: &untimed_frames, layout_failures };
        let refused = condition::trusted(&evidence).err().unwrap_or_default();
        Ok(Process {
            found,
            failed,
            killed: killed(&ended),
            refused,
            samples,
            load,
            seconds,
            output: self.cut(&ended.stdout),
        })
    }

    /// The pipelines' test, as a device test.
    fn pipelines_run(&self) -> Run {
        let (package, file, _) = self.field.m.run.ignored_test().expect("an ignored test");
        Run::Device { package, file, test: PIPELINES_TEST }
    }

    /// Builds the tests' binary, so that no process of a window does.
    fn build_tests(&self) -> Result<(), String> {
        build(self.field.workspace, &no_run(&nextest_args(self.field.m.run, TARGET)))
    }

    /// The header of a file of `part`, which ran `ran`.
    fn header(&self, part: Part, workers: String, ran: String, load: Load) -> Header {
        let Field { options, machine, m, facts, .. } = &self.field;
        let mut header = header(options, machine, m, "release", workers, ran, load);
        header.part = Some(part.name());
        header.label = Some(format!("{}; read against no criterion", facts.label()));
        header
    }

    /// The command of `test`'s processes, for a header: the shaders' variable names a build by
    /// what it holds, `builds`.
    fn ran(&self, run: Run, builds: &str) -> String {
        let mut shown = short_env(self.field.options);
        shown.push((SHADERS_VAR, format!("target/measure/surface-dispatch/{builds}/shaders")));
        shell_line(&shown, "cargo", &nextest_args(run, TARGET))
    }

    /// The header's rows of the device `found` names, and of the machine over `samples`.
    fn machine_rows(
        &self,
        device: Option<&OnDevice>,
        found: &Rows,
        samples: &[Sample],
    ) -> Result<Rows, String> {
        let mut rows = match device {
            Some(device) => device_rows(device, found)?,
            None => self.field.metal_rows(found),
        };
        rows.extend(self.field.facts.rows());
        rows.extend(condition::rows(samples));
        Ok(rows)
    }

    // ---- The cooks ----

    /// Cooks every build, the salted ones for each of `backends`, holds each to its proofs and
    /// writes the times, the bytes and a generated case's size.
    fn cooks(&self, backends: &[Backend]) -> Result<Vec<PathBuf>, String> {
        let workspace = self.field.workspace;
        let slangc = slang_compiler(workspace)?;
        // The cooker is built first, so that no cook's time holds its compile.
        let cooker = ["build", "--locked", "--package", "lactose-cook", "--bin", "ricotta"];
        build(workspace, &cooker.map(str::to_owned))?;
        self.build_tests()?;
        let sources = workspace.root.join(SHADER_SOURCES);
        let shipped = read_file(&sources.join(surfaces::MODULE))?;

        let sampler = Sampler::start();
        let mut found = Rows::new();
        let mut cook = |name: &str, surfaces: u32, salt: Option<u32>| -> Result<Cooked, String> {
            eprintln!("measure: cooking {name}, {surfaces} surface(s)");
            let out = self.dir(name);
            let text = surfaces::module(&shipped, surfaces, salt)?;
            let _ = fs::remove_dir_all(&out);
            copy_tree(&sources, &out.join("src"))?;
            let module = out.join("src").join(surfaces::MODULE);
            fs::write(&module, text).map_err(|e| format!("{}: {e}", module.display()))?;
            let began = Instant::now();
            let code = crate::slang::cook(
                &workspace.cargo,
                &workspace.root,
                &slangc,
                &out.join("src"),
                &out,
            )?;
            let seconds = began.elapsed().as_secs_f64();
            let cooked = Cooked::read(&code)?;
            let mut row = |part: &str, value: String| found.push((format!("{name}.{part}"), value));
            row("cook_seconds", format!("{seconds:.1}"));
            if let Some(salt) = salt {
                row("salt", salt.to_string());
            }
            for (part, bytes) in cooked.bytes(|_| true) {
                row(part, bytes.to_string());
            }
            for (part, bytes) in cooked.bytes(|stage| SWITCHED.contains(&stage)) {
                row(&format!("switched.{part}"), bytes.to_string());
            }
            for stage in SWITCHED {
                let (msl, spirv) = cooked.switch_cases(stage)?;
                row(&format!("{stage}.msl_cases"), msl.to_string());
                row(&format!("{stage}.spirv_cases"), spirv.to_string());
            }
            Ok(cooked)
        };

        emptied(&self.field.dir)?;
        let engine = cook(&build_name(1), 1, None)?;
        let mut largest = None;
        for surfaces in &FRAMED[1..] {
            let name = build_name(*surfaces);
            let cooked = cook(&name, *surfaces, None)?;
            kept(&self.dir(&name), cooked.held(*surfaces, &engine, &[]))?;
            largest = Some(cooked);
        }
        let largest = largest.expect("a build with generated surfaces");
        // Far enough apart that no case of two builds of a run has one literal.
        let salt = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.subsec_nanos() ^ (since.as_secs() as u32));
        let mut salted: Vec<Cooked> = Vec::new();
        for backend in backends {
            for round in 0..ROUNDS {
                for surfaces in CREATED {
                    let name = salted_name(*backend, surfaces, round);
                    let salt = salt.wrapping_add(1_000 * salted.len() as u32) % (1 << 23);
                    let cooked = cook(&name, surfaces, Some(salt))?;
                    let earlier: Vec<&Cooked> = salted.iter().chain([&engine]).collect();
                    kept(&self.dir(&name), cooked.held(surfaces, &engine, &earlier))?;
                    salted.push(cooked);
                }
            }
        }
        let load = sampler.stop();
        let stamp = self.dir(COOKED_AT);
        fs::write(&stamp, &self.field.machine.commit)
            .map_err(|e| format!("{}: {e}", stamp.display()))?;

        let sizes = largest.case_sizes(FRAMED[2])?;
        for (what, sizes) in [("msl_lines", &sizes.0), ("spirv_instructions", &sizes.1)] {
            let sum: usize = sizes.iter().sum();
            let mean = sum as f64 / sizes.len() as f64;
            found.push((format!("case.{what}.mean"), format!("{mean:.1}")));
            for (end, size) in [("least", sizes.iter().min()), ("most", sizes.iter().max())] {
                found.push((format!("case.{what}.{end}"), size.copied().unwrap_or(0).to_string()));
            }
        }
        let ran =
            "cargo run --locked --package lactose-cook --bin ricotta, once a build".to_owned();
        let workers = default_workers(self.field.machine);
        let mut header = self.header(Part::Cooks, workers, ran, load);
        header.notes = vec![
            note(
                "Builds",
                "`shaders/` with `modules/lactose/surface.slang` written for that many surfaces: \
                 `1` is the engine's own, byte for byte. A salted build is one cold process's \
                 (`salted-<backend>-<surfaces>-<round>`)",
            ),
            note(
                "Proofs, held or no file is written",
                "the largest `switch` of the `gbuffer` and the `forward` fragment stage has a case \
                 for each surface of every build but `1`, in the MSL and in the SPIR-V; every other \
                 stage's MSL and SPIR-V are the engine's byte for byte; and those two stages of a \
                 salted build differ from every earlier one's in both",
            ),
            note(
                "A cook's time",
                "of every shader of the engine, 3 targets each, with the cooker built: a change of \
                 one surface cooks no less today. Bytes are of the code, the `switched` ones of the \
                 two stages alone; a metallib's move with its file's name",
            ),
            note(
                "A generated case's size",
                "over the 127 of the build of 128, in its `gbuffer` fragment stage: the lines of \
                 its function in the MSL, the instructions from its label to the next case's in the \
                 SPIR-V",
            ),
            note("What the metallib is not", "read by any run: the tests compile the MSL"),
            note("Not read", NOT_READ),
        ];
        write(self.field.out, &header, &found, "")
    }

    // ---- The warm-up ----

    /// Has Metal compile each framed build once, outside a job, so that its own cache holds the
    /// build when the frame's test makes its pipelines inside one, where 20 seconds abort it. A
    /// build killed twice is marked so and is not framed. Writes no file.
    fn warm_up(&self, backend: Backend, device: Option<&OnDevice>) -> Result<Vec<PathBuf>, String> {
        cooked_at(&self.field.dir)?;
        self.build_tests()?;
        for surfaces in FRAMED {
            let name = build_name(surfaces);
            let marker = self.dir(&name).join(warm_name(backend));
            let _ = fs::remove_file(&marker);
            let mut said = String::new();
            for _ in 0..2 {
                let ran = self.process(self.pipelines_run(), device, &name, &[], &[], false)?;
                let total = figure_of(&ran.found, "pipelines.cold.creation_ms").unwrap_or("none");
                eprintln!(
                    "measure: warmed {name} under {} in {:.1} s, discarded: creation {total} ms",
                    backend.name(),
                    ran.seconds
                );
                let Some(why) = ran.failed else {
                    said = WARMED.to_owned();
                    break;
                };
                eprintln!("measure: the warm-up of {name} failed: {why}");
                said = why;
            }
            if surfaces == 1 && said != WARMED {
                return Err(format!("the engine's own build did not run: {said}"));
            }
            fs::write(&marker, said).map_err(|e| format!("{}: {e}", marker.display()))?;
        }
        Ok(Vec::new())
    }

    // ---- The frames ----

    /// One set of the frames, and its file.
    fn frames(&self, backend: Backend, device: Option<&OnDevice>) -> Result<Vec<PathBuf>, String> {
        let cooked_at = cooked_at(&self.field.dir)?;
        let (mut framed, mut left_out) = (Vec::new(), Vec::new());
        for surfaces in FRAMED {
            let marker = self.dir(&build_name(surfaces)).join(warm_name(backend));
            match fs::read_to_string(&marker) {
                Ok(said) if said == WARMED => framed.push(surfaces),
                Ok(said) => left_out.push((surfaces, said)),
                Err(_) => {
                    return Err(format!(
                        "the build of {surfaces} was not warmed under {}: `--part warm-up` does, \
                         after `--part cooks`",
                        backend.name()
                    ));
                }
            }
        }
        self.build_tests()?;
        let (layout, layout_rows, layout_failures) = match device {
            None => (Layout::Interval, Rows::new(), Vec::new()),
            Some(device) => self.field.layout(device)?,
        };
        let layout_name = Path::new(layout.name());
        let named = [(LAYOUT_VAR, layout_name)];
        let extra = if device.is_some() { &named[..] } else { &[] };

        // Whether the set is read, or its medians printed alone.
        let read = !layered(backend);
        let on_base = held_to_base(backend, &self.field.machine.cpu, self.field.options.short);
        let order = order(&framed, read);
        let mut left: Vec<u32> = order.iter().rev().copied().collect();
        let (mut processes, mut readings, mut against) = (Vec::new(), Vec::new(), Vec::new());
        let mut again = BTreeSet::new();
        let sampler = Sampler::start();
        while let Some(surfaces) = left.pop() {
            let at = processes.len() + 1;
            eprintln!(
                "measure: frame process {at}, {surfaces} surface(s), under {}",
                backend.name()
            );
            let name = build_name(surfaces);
            let ran =
                self.process(self.field.m.run, device, &name, extra, &layout_failures, true)?;
            let reading = Reading::of(surfaces, &ran.found);
            let why = match &reading {
                _ if ran.against().is_some() => ran.against(),
                Err(why) => Some(why.clone()),
                Ok(reading) if surfaces == 1 && on_base => reading.off_base(),
                Ok(_) => None,
            };
            eprintln!("measure: {:.0} s, {reading:?}, against it: {why:?}", ran.seconds);
            readings.extend(reading);
            let refused = !ran.refused.is_empty() && ran.failed.is_none();
            processes.push((surfaces, ran));
            if let Some(why) = why {
                against.push(format!("process {at}, of {surfaces} surface(s): {why}"));
                if read {
                    // Nothing after it could make the set stand.
                    break;
                }
                if refused && again.insert(surfaces) {
                    left.push(surfaces);
                }
            }
        }
        let load = sampler.stop();

        let list =
            |counts: &[u32]| counts.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
        let ran_order: Vec<u32> = processes.iter().map(|(surfaces, _)| *surfaces).collect();
        let mut found =
            vec![("set.order".to_owned(), list(&order)), ("set.ran".to_owned(), list(&ran_order))];
        let outcome = match (read, against.is_empty()) {
            (true, true) => "stands".to_owned(),
            (true, false) => format!("discarded: {}", against.join("; ")),
            (false, _) => "held to nothing".to_owned(),
        };
        found.push(("set.outcome".to_owned(), outcome));
        for (surfaces, why) in &left_out {
            let why = format!("not framed, over the bound: its warm-up failed twice: {why}");
            found.push((format!("t{surfaces}.outcome"), why));
        }
        if read && against.is_empty() {
            found.extend(SetRead::of(&readings).rows());
        } else if !read {
            found.extend(differences(&readings));
        }
        let mut output = String::new();
        for (at, (surfaces, ran)) in processes.iter().enumerate() {
            let name = format!("p{}.t{surfaces}", at + 1);
            found.extend(ran.ran(&name));
            for light in ["unlit", "lit"] {
                for station in STATIONS {
                    let figure = format!("{station}.{light}.gpu_median_ms");
                    if let Some(median) = figure_of(&ran.found, &figure) {
                        found.push((format!("{name}.{figure}"), median.to_owned()));
                    }
                }
            }
            output.push_str(&format!("---- {name}\n{}\n", ran.output));
        }
        found.extend(layout_rows);

        let first = processes.first().map_or_else(Rows::new, |(_, ran)| ran.found.clone());
        let samples: Vec<Sample> =
            processes.iter().flat_map(|(_, ran)| ran.samples.iter().cloned()).collect();
        let workers = figure_of(&first, "frame_workers").unwrap_or("unreported").to_owned();
        let ran = self.ran(self.field.m.run, "<surfaces>");
        let mut header = self.header(Part::Frames, workers, ran, load);
        header.variant = Some(backend.name());
        header.notes = self.machine_rows(device, &first, &samples)?;
        header.notes.push(note("Builds cooked at", &format!("`{cooked_at}`")));
        header.notes.push(note("Timed in", timed_in(layout)));
        header.notes.push(note(
            "Read",
            if read {
                "the unlit medians. `t<T>.<station>.cost_ms` is the mean of T's two medians less the \
                 mean of 1's two, and `noise_ms` the largest of the differences between one build's \
                 two processes at one station and between two builds' means at `away`. A cost is real \
                 past 0.05 ms and three times the noise, of one sign in both halves of the set; under \
                 the bound of 0.10 ms where cost and noise together are below it, over it where the \
                 cost less the noise is above, and otherwise within n of it. A noise above 0.03 ms \
                 has the set run once more. The lit medians are held to nothing"
            } else {
                "nothing: a layered driver's medians and their differences from the build of one \
                 surface are printed and held to nothing (D170)"
            },
        ));
        header.notes.push(note("Said of the figure", SAID));
        header.notes.push(note("Not read", NOT_READ));
        let files = write(self.field.out, &header, &found, &output)?;
        let ended = processes.iter().all(|(_, ran)| ran.failed.is_none());
        if against.is_empty() || (!read && ended) {
            return Ok(files);
        }
        for file in &files {
            eprintln!("measure: wrote {}", file.display());
        }
        Err(format!("the set is no reading, as its file says: {}", against.join("; ")))
    }

    // ---- The creation ----

    /// The pipelines of each salted build made cold and then warm, twice over, and their file.
    fn creation(
        &self,
        backend: Backend,
        device: Option<&OnDevice>,
    ) -> Result<Vec<PathBuf>, String> {
        let cooked_at = cooked_at(&self.field.dir)?;
        for round in 0..ROUNDS {
            for surfaces in CREATED {
                let name = salted_name(backend, surfaces, round);
                let dir = self.dir(&name);
                if !dir.join("shaders").is_dir() || dir.join(USED).exists() {
                    return Err(format!(
                        "{name} is not cooked, or a cold process has had it, so Metal may hold its \
                         functions: `--part cooks` makes every build anew"
                    ));
                }
            }
        }
        self.build_tests()?;
        let run = self.pipelines_run();
        let cache = self.field.dir.join(format!("{}.pipelines", backend.name()));
        // The stages no salt reaches come from Metal's own cache at every start that is read.
        let first = self.process(run, device, &build_name(1), &[], &[], false)?;
        if let Some(why) = &first.failed {
            return Err(format!("the engine's own build did not run: {why}"));
        }
        // A device that is not the one `--adapter` names is refused before a salted build is used.
        if let Some(device) = device {
            device_rows(device, &first.found)?;
        }
        let mut found = Rows::new();
        let (mut samples, mut output) = (Vec::new(), String::new());
        let (mut totals, mut killed_at) = (Totals::default(), None);
        let (mut archives, mut against) = (0, Vec::new());
        let sampler = Sampler::start();
        for round in 0..ROUNDS {
            for surfaces in CREATED {
                let at = format!("t{surfaces}.round{}", round + 1);
                if killed_at.is_some_and(|killed| surfaces > killed) {
                    let why = "not tried: a smaller build was killed, so it is over the bound";
                    found.push((format!("{at}.outcome"), why.to_owned()));
                    continue;
                }
                let name = salted_name(backend, surfaces, round);
                let used = self.dir(&name).join(USED);
                fs::write(&used, "").map_err(|e| format!("{}: {e}", used.display()))?;
                // A run that was stopped may have left one.
                let _ = fs::remove_file(&cache);
                archives += 1;
                for start in ["cold", "warm"] {
                    let extra = [(CACHE_VAR, cache.as_path())];
                    let ran = self.process(run, device, &name, &extra, &[], false)?;
                    let total = figure_of(&ran.found, &format!("pipelines.{start}.creation_ms"));
                    let bytes = figure_of(&ran.found, "pipelines.cache_bytes");
                    eprintln!(
                        "measure: {surfaces} surface(s), {start}, under {}: {} ms in {:.1} s",
                        backend.name(),
                        total.unwrap_or("none"),
                        ran.seconds
                    );
                    let figures =
                        ran.found.iter().filter(|(name, _)| name.starts_with("pipelines."));
                    found.extend(
                        figures.map(|(name, value)| (format!("{at}.{name}"), value.clone())),
                    );
                    found.extend(ran.ran(&format!("{at}.{start}")));
                    if ran.refused.is_empty() {
                        if let Some(total) = total.map(thousandths).transpose()? {
                            totals.add(start, surfaces, total);
                        }
                    } else {
                        against.push(format!("{at}, {start}: {}", ran.refused.join("; ")));
                    }
                    if let Some(bytes) = bytes.and_then(|bytes| bytes.parse::<u64>().ok()) {
                        let share = bytes as f64 * 100.0 / ARCHIVE_MOST as f64;
                        let share = format!("{share:.1}%");
                        found.push((format!("{at}.cache_share_of_64_mib"), share));
                    }
                    output.push_str(&format!("---- {at}, {start}\n{}\n", ran.output));
                    samples.extend(ran.samples.iter().cloned());
                    if let Some(why) = &ran.failed {
                        eprintln!("measure: {at}, {start}, failed: {why}");
                        if total.is_none() && start == "cold" {
                            let why = format!("could not be made, over the bound: {why}");
                            found.push((format!("{at}.outcome"), why));
                        }
                        if ran.killed {
                            killed_at =
                                Some(killed_at.map_or(surfaces, |at: u32| at.min(surfaces)));
                        }
                        break;
                    }
                }
            }
        }
        let load = sampler.stop();
        let _ = fs::remove_file(&cache);
        let mut rows = totals.rows();
        if backend == Backend::Metal {
            rows.push(("gpuarchiver_directories_at_most".to_owned(), archives.to_string()));
        }
        rows.append(&mut found);

        let workers = "none: the pipelines are made on one thread".to_owned();
        let builds = format!("salted-{}-<surfaces>-<round>", backend.name());
        let mut header = self.header(Part::Creation, workers, self.ran(run, &builds), load);
        header.variant = Some(backend.name());
        header.notes = self.machine_rows(device, &first.found, &samples)?;
        let mut notes = vec![
            note("Builds cooked at", &format!("`{cooked_at}`")),
            note("Cold", COLD),
            note(
                "Warm",
                "a second process of the same build, from the cache the first wrote. `cold.t<T>` and \
                 `warm.t<T>` are the means of the two rounds' totals, and `less_one_ms` their \
                 difference from 1's",
            ),
            note(
                "Pipelines",
                "58, one after another on one thread; the switch is in 32 of their fragment \
                 functions, the G-buffer's sixteen and the forward's, made from two cooked stages",
            ),
            note(
                "Read against",
                "no bound: no document holds one, and none is proposed. A build that cannot be made \
                 is over the bound at its count",
            ),
        ];
        if backend == Backend::Metal {
            notes.push(note(
                "The cache",
                "a serialised archive, past 64 MiB an error. Metal gives no stage's own time, so \
                 the total stands alone. Each archive written leaves at most one directory under \
                 the per-user cache's `com.apple.gpuarchiver`, never read or deleted here",
            ));
        }
        if !against.is_empty() {
            notes.push(note("Refused, and in no mean", &against.join("; ")));
        }
        notes.push(note("Not read", NOT_READ));
        header.notes.extend(notes);
        write(self.field.out, &header, &rows, &output)
    }
}

/// A header's row.
fn note(name: &str, value: &str) -> (String, String) {
    (name.to_owned(), value.to_owned())
}

/// The value of the figure `name` among `found`.
fn figure_of<'f>(found: &'f [(String, String)], name: &str) -> Option<&'f str> {
    found.iter().find(|(found, _)| found == name).map(|(_, value)| value.as_str())
}

/// Whether nextest ended the test of `ended` for its time, or this command did.
fn killed(ended: &vulkan::Ended) -> bool {
    ended.killed_at.is_some() || ended.text().lines().any(|line| line.contains("TIMEOUT ["))
}

/// What a process that failed says of it: each panic with its message, the end of a job that
/// did not return and nextest's own verdict; its last line where it has none of them.
fn message(ended: &vulkan::Ended) -> String {
    let text = ended.text();
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    let mut told: Vec<&str> = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let panicked = line.contains("panicked at");
        let telling = panicked
            || line.contains("the test's job did not return")
            || line.contains("TIMEOUT [")
            || line.contains("SIGABRT");
        for line in [Some(line), lines.get(at + 1).filter(|_| panicked)].into_iter().flatten() {
            if telling && !told.contains(line) {
                told.push(line);
            }
        }
    }
    if told.is_empty() {
        told.extend(lines.last());
    }
    let told: String = told.join("; ").chars().take(1_000).collect();
    format!("{}: {told}", ended.status)
}

/// A figure of three decimals, as the tests print a time in milliseconds, in thousandths.
fn thousandths(text: &str) -> Result<i64, String> {
    let value = || {
        let (whole, part) = text.split_once('.')?;
        let digits = part.len() == 3 && part.bytes().all(|digit| digit.is_ascii_digit());
        let whole: i64 = whole.parse().ok().filter(|whole| *whole >= 0)?;
        digits.then(|| part.parse::<i64>().ok())?.map(|part| whole * 1_000 + part)
    };
    value().ok_or_else(|| format!("`{text}` is no time of three decimals"))
}

/// The builds of `counts` in the order of one set: up and then down again where the set is
/// `read`, so that a drift falls on both of a build's processes, else once each.
fn order(counts: &[u32], read: bool) -> Vec<u32> {
    let down = counts.iter().rev().filter(|_| read);
    counts.iter().chain(down).copied().collect()
}

/// One process's unlit medians at [`STATIONS`], in microseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reading {
    surfaces: u32,
    medians: [i64; 3],
}

impl Reading {
    fn of(surfaces: u32, found: &Rows) -> Result<Self, String> {
        let mut medians = [0; 3];
        for (median, station) in medians.iter_mut().zip(STATIONS) {
            let name = format!("{station}.unlit.gpu_median_ms");
            let text = figure_of(found, &name).ok_or_else(|| format!("no figure `{name}`"))?;
            *median = thousandths(text)?;
        }
        Ok(Self { surfaces, medians })
    }

    /// Why this reading of the build of one surface is not the M1's, where it is not.
    fn off_base(&self) -> Option<String> {
        let off = |(median, base): (&i64, i64)| (median - base).abs() * 20 > base;
        let off = self.medians.iter().zip(BASE_US).any(off);
        off.then(|| {
            let [near, far, _] = self.medians.map(|median| median as f64 / 1e3);
            format!(
                "one surface at {near:.3} ms at `near` and {far:.3} at `far`, not within a \
                 twentieth of `scene-500k`'s 3.25 and 3.60"
            )
        })
    }
}

/// The differences of a layered driver's medians from its build of one surface's, by the last
/// process of each build.
fn differences(readings: &[Reading]) -> Rows {
    let last = |surfaces| readings.iter().rev().find(|reading| reading.surfaces == surfaces);
    let mut rows = Rows::new();
    let Some(one) = last(1) else { return rows };
    for reading in FRAMED[1..].iter().filter_map(|&surfaces| last(surfaces)) {
        for (at, station) in STATIONS.iter().enumerate() {
            let difference = (reading.medians[at] - one.medians[at]) as f64 / 1e3;
            let name = format!("t{}.{station}.less_one_ms", reading.surfaces);
            rows.push((name, format!("{difference:.3}")));
        }
    }
    rows
}

/// What a set that stands reads, by the rules of this module's comment. Every time is in half
/// microseconds, so that a mean of two medians is exact.
#[derive(Debug, PartialEq, Eq)]
struct SetRead {
    noise: i64,
    costs: Vec<Cost>,
}

/// c(T) of a build at one station.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cost {
    surfaces: u32,
    station: usize,
    cost: i64,
    real: bool,
    against: Against,
}

/// Where a cost and its noise stand to the bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Against {
    Under,
    Over,
    Within,
}

impl SetRead {
    /// Of a whole set's readings, each build twice, in the order the processes ran.
    fn of(readings: &[Reading]) -> Self {
        let pair = |surfaces: u32| {
            let mut of = readings.iter().filter(move |reading| reading.surfaces == surfaces);
            [of.next(), of.next()].map(|reading| reading.expect("two processes a build").medians)
        };
        let builds: BTreeSet<u32> = readings.iter().map(|reading| reading.surfaces).collect();
        let pairs: BTreeMap<u32, [[i64; 3]; 2]> =
            builds.iter().map(|&surfaces| (surfaces, pair(surfaces))).collect();
        let sum = |surfaces: u32, at: usize| pairs[&surfaces][0][at] + pairs[&surfaces][1][at];
        let between_processes = pairs.values().flat_map(|[first, second]| {
            first.iter().zip(second).map(|(first, second)| 2 * (first - second).abs())
        });
        let aways = || builds.iter().map(|&surfaces| sum(surfaces, AWAY));
        let between_builds = aways().max().unwrap_or(0) - aways().min().unwrap_or(0);
        let noise = between_processes.max().unwrap_or(0).max(between_builds);
        let mut costs = Vec::new();
        for &surfaces in builds.iter().filter(|&&surfaces| surfaces != 1) {
            for (station, _) in STATIONS.iter().enumerate() {
                let cost = sum(surfaces, station) - sum(1, station);
                let half = |half: usize| pairs[&surfaces][half][station] - pairs[&1][half][station];
                costs.push(Cost {
                    surfaces,
                    station,
                    cost,
                    real: cost > REAL && cost > 3 * noise && half(0) > 0 && half(1) > 0,
                    against: if cost + noise < BOUND {
                        Against::Under
                    } else if cost - noise > BOUND {
                        Against::Over
                    } else {
                        Against::Within
                    },
                });
            }
        }
        Self { noise, costs }
    }

    fn rows(&self) -> Rows {
        let ms = |halves: i64| format!("{:.4}", halves as f64 / 2e3);
        let mut rows = vec![("noise_ms".to_owned(), ms(self.noise))];
        let noisy = self.noise > NOISY;
        let said = if noisy { "above 0.03 ms: run the set once more" } else { "at most 0.03 ms" };
        rows.push(("noise".to_owned(), said.to_owned()));
        for Cost { surfaces, station, cost, real, against } in &self.costs {
            let name = format!("t{surfaces}.{}", STATIONS[*station]);
            rows.push((format!("{name}.cost_ms"), ms(*cost)));
            // `away` draws nothing: its difference is noise and has no outcome.
            if *station != AWAY {
                let real = if *real { "real" } else { "not shown to be real" };
                rows.push((format!("{name}.cost_is"), real.to_owned()));
                let against = match against {
                    Against::Under => "under 0.10 ms",
                    Against::Over => "over 0.10 ms",
                    Against::Within => "within n of 0.10 ms",
                };
                rows.push((format!("{name}.bound"), against.to_owned()));
            }
        }
        rows
    }
}

/// The totals of the pipelines' creation, in microseconds, by start and by count.
#[derive(Default)]
struct Totals(BTreeMap<(&'static str, u32), Vec<i64>>);

impl Totals {
    fn add(&mut self, start: &'static str, surfaces: u32, total: i64) {
        self.0.entry((start, surfaces)).or_default().push(total);
    }

    /// Each build's mean and its difference from the build of one's.
    fn rows(&self) -> Rows {
        let mean = |start, surfaces| {
            let totals = self.0.get(&(start, surfaces))?;
            Some(totals.iter().sum::<i64>() as f64 / totals.len() as f64 / 1e3)
        };
        let mut rows = Rows::new();
        for &(start, surfaces) in self.0.keys() {
            let Some(own) = mean(start, surfaces) else { continue };
            rows.push((format!("{start}.t{surfaces}.creation_ms"), format!("{own:.3}")));
            if let Some(one) = mean(start, 1).filter(|_| surfaces != 1) {
                rows.push((
                    format!("{start}.t{surfaces}.less_one_ms"),
                    format!("{:.3}", own - one),
                ));
            }
        }
        rows
    }
}

// ---- What a build cooked to ----

/// A stage's code.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Stage {
    msl: Vec<u8>,
    spirv: Vec<u8>,
    /// Its metallib's bytes, counted and never compared: they move with its file's name.
    metallib: u64,
}

/// Every cooked stage of a build, by the name of its files below the code's directory.
struct Cooked(BTreeMap<String, Stage>);

impl Cooked {
    fn read(code: &Path) -> Result<Self, String> {
        let mut stages: BTreeMap<String, Stage> = BTreeMap::new();
        for file in files_below(code)? {
            let bytes = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let name = file.strip_prefix(code).unwrap_or(&file).with_extension("");
            let stage = stages.entry(name.to_string_lossy().replace('\\', "/")).or_default();
            match file.extension().and_then(|extension| extension.to_str()) {
                Some("msl") => stage.msl = bytes,
                Some("spirv") => stage.spirv = bytes,
                Some("metallib") => stage.metallib = bytes.len() as u64,
                _ => return Err(format!("{}: no code of a stage", file.display())),
            }
        }
        Ok(Self(stages))
    }

    /// The bytes of each target's code over the stages `of` takes.
    fn bytes(&self, of: impl Fn(&str) -> bool) -> [(&'static str, u64); 3] {
        let of = self.0.iter().filter(|(name, _)| of(name)).map(|(_, stage)| stage);
        let mut sums = [("spirv_bytes", 0), ("msl_bytes", 0), ("metallib_bytes", 0)];
        for stage in of {
            sums[0].1 += stage.spirv.len() as u64;
            sums[1].1 += stage.msl.len() as u64;
            sums[2].1 += stage.metallib;
        }
        sums
    }

    fn stage(&self, name: &str) -> Result<&Stage, String> {
        self.0.get(name).ok_or_else(|| format!("no stage `{name}` was cooked"))
    }

    /// The cases of the largest `switch` of the stage `name`, in its MSL and in its SPIR-V.
    fn switch_cases(&self, name: &str) -> Result<(usize, usize), String> {
        let stage = self.stage(name)?;
        let msl = msl_switches(&String::from_utf8_lossy(&stage.msl)).into_iter().max();
        let spirv = spirv_switches(&stage.spirv)?;
        let spirv = spirv.iter().map(|switch| switch.cases.len()).max();
        Ok((msl.unwrap_or(0), spirv.unwrap_or(0)))
    }

    /// Holds a build of `surfaces` to its proofs: the switch's cases in both targets, every
    /// stage that does not call it the `engine`'s, and the two that do unlike each of `unlike`'s.
    fn held(&self, surfaces: u32, engine: &Self, unlike: &[&Self]) -> Result<(), String> {
        // One surface is no choice, and the compiler may leave no switch of it.
        for name in SWITCHED.into_iter().filter(|_| surfaces > 1) {
            let (msl, spirv) = self.switch_cases(name)?;
            if [msl, spirv] != [surfaces as usize; 2] {
                return Err(format!(
                    "the largest switch of `{name}` has {msl} cases in the MSL and {spirv} in the \
                     SPIR-V, not {surfaces}"
                ));
            }
        }
        if !self.0.keys().eq(engine.0.keys()) {
            return Err("the build's stages are not the engine's".to_owned());
        }
        for (name, stage) in &self.0 {
            let theirs = engine.stage(name)?;
            let same = (stage.msl == theirs.msl, stage.spirv == theirs.spirv);
            if !SWITCHED.contains(&name.as_str()) && same != (true, true) {
                return Err(format!("`{name}` is not the engine's, and calls no surface"));
            }
        }
        for name in SWITCHED {
            let stage = self.stage(name)?;
            for other in unlike {
                let other = other.stage(name)?;
                if stage.msl == other.msl || stage.spirv == other.spirv {
                    return Err(format!(
                        "the salt does not reach `{name}`: an earlier cook has it"
                    ));
                }
            }
        }
        Ok(())
    }

    /// The size of each generated case of a build of `surfaces` in the G-buffer's fragment
    /// stage: its function's lines in the MSL, and its instructions in the SPIR-V.
    fn case_sizes(&self, surfaces: u32) -> Result<(Vec<usize>, Vec<usize>), String> {
        let stage = self.stage(SWITCHED[1])?;
        let msl = String::from_utf8_lossy(&stage.msl);
        let switches = spirv_switches(&stage.spirv)?;
        let switch = switches.iter().max_by_key(|switch| switch.cases.len()).ok_or("no switch")?;
        let mut sizes = (Vec::new(), Vec::new());
        for case in 1..surfaces {
            let lines = msl_function_lines(&msl, &format!("Surface{case}_evaluate_"));
            sizes.0.push(lines.ok_or_else(|| format!("no function of surface {case} in the MSL"))?);
            let instructions = switch.cases.get(&case);
            sizes.1.push(*instructions.ok_or_else(|| format!("no case {case} in the SPIR-V"))?);
        }
        Ok(sizes)
    }
}

/// Every file below `dir`, in order of its path.
fn files_below(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let failed = |e: std::io::Error| format!("{}: {e}", dir.display());
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(failed)? {
        let path = entry.map_err(failed)?.path();
        if path.is_dir() {
            files.extend(files_below(&path)?);
        } else {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// Copies every file below `from` to its place below `to`.
fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    for file in files_below(from)? {
        let copy = to.join(file.strip_prefix(from).unwrap_or(&file));
        let parent = copy.parent().unwrap_or(to);
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        fs::copy(&file, &copy).map_err(|e| format!("{}: {e}", copy.display()))?;
    }
    Ok(())
}

/// The `case` labels of each `switch` of `msl` that are its own and no inner one's.
fn msl_switches(msl: &str) -> Vec<usize> {
    let own_cases = |body: &str| {
        let (mut depth, mut cases) = (0_usize, 0);
        for (at, c) in body.char_indices() {
            match c {
                '{' => depth += 1,
                '}' if depth == 1 => break,
                '}' => depth -= 1,
                _ if depth == 1 && body[at..].starts_with("case ") => cases += 1,
                _ => {}
            }
        }
        cases
    };
    let bodies = msl.match_indices("switch(").filter_map(|(at, _)| {
        let open = msl[at..].find('{')?;
        Some(&msl[at + open..])
    });
    bodies.map(own_cases).collect()
}

/// The lines of the function of `msl` whose name starts with `name`, its signature and braces
/// among them: from the line that opens its definition to the brace that closes it.
fn msl_function_lines(msl: &str, name: &str) -> Option<usize> {
    let lines: Vec<&str> = msl.lines().filter(|line| !line.trim().is_empty()).collect();
    let opens = |at: &usize| {
        lines[*at].contains(name)
            && !lines[*at].starts_with(char::is_whitespace)
            && lines.get(at + 1) == Some(&"{")
    };
    let first = (0..lines.len()).find(opens)?;
    let length = lines[first..].iter().position(|line| *line == "}")?;
    Some(length + 1)
}

/// An `OpSwitch`: the instructions of each of its cases, by the literal.
#[derive(Debug, Default, PartialEq, Eq)]
struct Switch {
    cases: BTreeMap<u32, usize>,
}

/// Every `OpSwitch` of a SPIR-V module on a 32-bit selector. A case's instructions are those
/// from its label to the next of the switch's labels or its merge's, in the module's order.
fn spirv_switches(code: &[u8]) -> Result<Vec<Switch>, String> {
    const SELECTION_MERGE: u32 = 247;
    const LABEL: u32 = 248;
    const SWITCH: u32 = 251;
    let (words, rest) = code.as_chunks::<4>();
    let words: Vec<u32> = words.iter().map(|word| u32::from_le_bytes(*word)).collect();
    if words.first() != Some(&0x0723_0203) || !rest.is_empty() {
        return Err("the code is no SPIR-V".to_owned());
    }
    let mut instructions: Vec<&[u32]> = Vec::new();
    let mut at = 5;
    while at < words.len() {
        let length = (words[at] >> 16) as usize;
        let instruction = words.get(at..at + length).filter(|_| length > 0);
        instructions.push(instruction.ok_or("the SPIR-V ends inside an instruction")?);
        at += length;
    }
    let opcode = |instruction: &[u32]| instruction[0] & 0xffff;
    let mut switches = Vec::new();
    for (at, switch) in instructions.iter().enumerate().filter(|(_, i)| opcode(i) == SWITCH) {
        let merge = instructions[at - 1];
        let merge = (opcode(merge) == SELECTION_MERGE).then(|| merge[1]);
        let targets: BTreeMap<u32, u32> =
            switch[3..].as_chunks().0.iter().map(|&[literal, target]| (literal, target)).collect();
        let mut sizes: BTreeMap<u32, usize> = BTreeMap::new();
        let mut label = None;
        for instruction in &instructions[at + 1..] {
            if opcode(instruction) == LABEL {
                let id = instruction[1];
                if Some(id) == merge {
                    break;
                }
                if id == switch[2] || targets.values().any(|&target| target == id) {
                    label = Some(id);
                }
            }
            if let Some(label) = label {
                *sizes.entry(label).or_default() += 1;
            }
        }
        let cases = targets
            .iter()
            .map(|(&literal, target)| (literal, sizes.get(target).copied().unwrap_or(0)))
            .collect();
        switches.push(Switch { cases });
    }
    Ok(switches)
}

#[cfg(test)]
mod tests {
    use super::super::parse_on;
    use super::*;

    fn set(medians: [[i64; 3]; 6]) -> SetRead {
        let order = order(&FRAMED, true);
        assert_eq!(order, [1, 16, 128, 128, 16, 1]);
        let readings: Vec<Reading> = order
            .into_iter()
            .zip(medians)
            .map(|(surfaces, medians)| Reading { surfaces, medians })
            .collect();
        SetRead::of(&readings)
    }

    fn cost(set: &SetRead, surfaces: u32, station: &str) -> Cost {
        let station = STATIONS.iter().position(|name| *name == station).unwrap();
        let of = |cost: &&Cost| (cost.surfaces, cost.station) == (surfaces, station);
        *set.costs.iter().find(of).unwrap()
    }

    /// The rules of the outcome, each at its edge: the noise is the largest of the two kinds of
    /// difference, a cost is real past 0.05 ms and past three times the noise, and the bound is
    /// read with the noise on either side.
    #[test]
    fn a_set_is_read_by_the_rules() {
        // One build's two processes part by 0.004 ms at most, `away`'s means by 0.002.
        let read = set([
            [3_250, 3_590, 1_580],
            [3_290, 3_650, 1_581],
            [3_360, 3_700, 1_583],
            [3_364, 3_702, 1_581],
            [3_294, 3_652, 1_582],
            [3_252, 3_592, 1_580],
        ]);
        assert_eq!(read.noise, 8);
        let near = cost(&read, 16, "near");
        assert_eq!((near.cost, near.real, near.against), (82, false, Against::Under));
        let far = cost(&read, 16, "far");
        assert_eq!((far.cost, far.real, far.against), (120, true, Against::Under));
        let near = cost(&read, 128, "near");
        assert_eq!((near.cost, near.real, near.against), (222, true, Against::Over));
        let far = cost(&read, 128, "far");
        assert_eq!((far.cost, far.real, far.against), (220, true, Against::Over));
        let rows = read.rows();
        assert_eq!(figure_of(&rows, "noise_ms"), Some("0.0040"));
        assert_eq!(figure_of(&rows, "t128.near.cost_ms"), Some("0.1110"));
        assert_eq!(figure_of(&rows, "t128.near.bound"), Some("over 0.10 ms"));
        assert_eq!(figure_of(&rows, "t16.near.cost_is"), Some("not shown to be real"));
        assert_eq!(figure_of(&rows, "t16.away.bound"), None, "`away` has no outcome");
    }

    #[test]
    fn noise_and_a_sign_that_turns_hold_a_cost_back() {
        // 128 reads 0.1 ms more in one half and less in the other: 0.055 of a cost, all noise.
        let read = set([
            [3_250, 3_600, 1_580],
            [3_250, 3_600, 1_580],
            [3_450, 3_600, 1_580],
            [3_160, 3_600, 1_580],
            [3_250, 3_600, 1_580],
            [3_250, 3_600, 1_580],
        ]);
        assert_eq!(read.noise, 2 * 290);
        let near = cost(&read, 128, "near");
        assert_eq!((near.cost, near.real, near.against), (110, false, Against::Within));
        assert!(read.noise > NOISY);
        assert!(figure_of(&read.rows(), "noise").unwrap().contains("once more"));
        // Two builds that part at `away` are noise though each one's processes agree.
        let away = set([
            [3_250, 3_600, 1_580],
            [3_250, 3_600, 1_620],
            [3_250, 3_600, 1_600],
            [3_250, 3_600, 1_600],
            [3_250, 3_600, 1_620],
            [3_250, 3_600, 1_580],
        ]);
        assert_eq!(away.noise, 80);
        // A cost of 0.06 ms whose halves have two signs is not real however small the noise is.
        let mut turned = away;
        turned.noise = 0;
        assert!(turned.costs.iter().all(|cost| !cost.real));
    }

    /// A cost past both thresholds is real where both halves agree and not where they do not.
    #[test]
    fn both_halves_of_a_set_give_a_real_cost_one_sign() {
        let drifted = |first_one: i64, last_one: i64| {
            set([
                [first_one, 3_600, 1_580],
                [3_250, 3_600, 1_580],
                [3_310, 3_600, 1_580],
                [3_310, 3_600, 1_580],
                [3_250, 3_600, 1_580],
                [last_one, 3_600, 1_580],
            ])
        };
        assert!(cost(&drifted(3_250, 3_250), 128, "near").real);
        let turned = drifted(3_180, 3_320);
        assert_eq!(cost(&turned, 128, "near").cost, 120);
        assert!(!cost(&turned, 128, "near").real);
    }

    #[test]
    fn a_layered_drivers_builds_run_once_each_and_are_only_set_beside_one() {
        assert_eq!(order(&FRAMED, false), FRAMED);
        assert_eq!(order(&[1, 16], true), [1, 16, 16, 1]);
        let reading = |surfaces, near| Reading { surfaces, medians: [near, 5_000, 4_000] };
        let rows = differences(&[reading(1, 4_700), reading(16, 4_720), reading(16, 4_690)]);
        assert_eq!(rows.len(), 3);
        assert_eq!(figure_of(&rows, "t16.near.less_one_ms"), Some("-0.010"), "the last run");
        let layered = |driver| layered(Backend::Vulkan(driver));
        assert!(layered(vulkan::Driver::MoltenVk) && !layered(vulkan::Driver::System));
    }

    #[test]
    fn a_short_run_is_held_to_no_medians() {
        assert!(held_to_base(Backend::Metal, "Apple M1", false));
        assert!(!held_to_base(Backend::Metal, "Apple M1", true));
        assert!(!held_to_base(Backend::Metal, "Apple M2", false));
        assert!(!held_to_base(Backend::Vulkan(vulkan::Driver::MoltenVk), "Apple M1", false));
    }

    /// A measurement's directory with the builds of 1, 16 and 128, each with a warm-up's marker.
    fn builds(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("measure-surface-dispatch-{name}-{}", std::process::id()));
        emptied(&dir).unwrap();
        for surfaces in FRAMED {
            let build = dir.join(build_name(surfaces));
            fs::create_dir_all(build.join("shaders")).unwrap();
            fs::write(build.join(warm_name(Backend::Metal)), WARMED).unwrap();
        }
        dir
    }

    #[test]
    fn a_refused_build_is_removed_and_one_that_holds_is_kept() {
        let dir = builds("refused");
        assert_eq!(kept(&dir.join("1"), Ok(())), Ok(()));
        let why = kept(&dir.join("16"), Err("15 cases".to_owned())).unwrap_err();
        assert_eq!(why, "16: 15 cases");
        assert!(dir.join("1").is_dir() && dir.join("128").is_dir());
        assert!(!dir.join("16").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A cook that is refused leaves neither an earlier run's builds nor its commit, so the parts
    /// after it have nothing to read.
    #[test]
    fn the_cooks_leave_no_earlier_build_and_no_commit_until_every_proof_holds() {
        let dir = builds("emptied");
        assert!(cooked_at(&dir).unwrap_err().contains("`--part cooks`"));
        fs::write(dir.join(COOKED_AT), "0123456789ab").unwrap();
        assert_eq!(cooked_at(&dir).as_deref(), Ok("0123456789ab"));
        emptied(&dir).unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        assert!(cooked_at(&dir).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_reading_is_the_unlit_medians_held_to_the_m1s() {
        let figures = |near: &str, far: &str| {
            let medians = [("near.unlit", near), ("far.unlit", far), ("away.unlit", "1.570")];
            let mut found: Rows = medians
                .map(|(name, value)| (format!("{name}.gpu_median_ms"), value.to_owned()))
                .into();
            found.push(("near.lit.gpu_median_ms".to_owned(), "6.017".to_owned()));
            found
        };
        let read = |near, far| Reading::of(1, &figures(near, far)).unwrap();
        assert_eq!(read("3.251", "3.579").medians, [3_251, 3_579, 1_570]);
        assert_eq!(read("3.251", "3.579").off_base(), None);
        // A twentieth is 0.1625 ms at `near` and 0.18 at `far`.
        assert_eq!(read("3.412", "3.780").off_base(), None);
        assert!(read("3.413", "3.600").off_base().unwrap().contains("3.413"));
        assert!(read("3.250", "3.419").off_base().is_some());
        assert!(Reading::of(1, &figures("3.25", "3.579")).is_err());
        assert!(Reading::of(1, &Rows::new()).unwrap_err().contains("near.unlit"));
        for bad in ["", "3", "-1.000", "3.2511", "3.2a1", ".250", "+3.+25"] {
            assert!(thousandths(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_creations_totals_are_set_beside_the_build_of_ones() {
        let mut totals = Totals::default();
        for (start, surfaces, total) in
            [("cold", 1, 1_000), ("cold", 1, 1_200), ("cold", 16, 5_100), ("warm", 16, 50)]
        {
            totals.add(start, surfaces, total);
        }
        let rows = totals.rows();
        assert_eq!(figure_of(&rows, "cold.t1.creation_ms"), Some("1.100"));
        assert_eq!(figure_of(&rows, "cold.t16.less_one_ms"), Some("4.000"));
        assert_eq!(figure_of(&rows, "warm.t16.creation_ms"), Some("0.050"));
        assert_eq!(figure_of(&rows, "warm.t16.less_one_ms"), None, "no build of one to set it by");
    }

    #[test]
    fn a_process_that_failed_says_why() {
        let ended = |stdout: &str, stderr: &str| vulkan::Ended {
            succeeded: false,
            status: "exit status: 100".into(),
            stdout: stdout.into(),
            stderr: stderr.into(),
            killed_at: None,
        };
        let slow =
            ended("", "thread 'main' panicked at a.rs:3:5:\nthe test's job did not return\n");
        let said = message(&slow);
        assert!(said.contains("a.rs:3:5:; the test's job did not return"), "{said}");
        assert_eq!(said.matches("did not return").count(), 1);
        assert!(!killed(&slow));
        let timed_out = ended("measure: a 1\n", "     TIMEOUT [ 300.012s] a test\nerror: failed\n");
        assert!(killed(&timed_out));
        assert!(message(&timed_out).contains("TIMEOUT [ 300.012s]"));
        assert_eq!(message(&ended("one\ntwo\n\n", "")), "exit status: 100: two");
    }

    #[test]
    fn a_part_is_one_of_surface_dispatchs_alone() {
        let parse = |args: &[&str]| parse_on(args, true);
        for part in Part::ALL {
            let options = parse(&["surface-dispatch", "--part", part.name()]).unwrap();
            assert_eq!(options.part, Some(part));
        }
        let whole = parse(&["surface-dispatch"]).unwrap();
        assert_eq!(whole.part, None);
        let names = |options: &Options, mac| {
            backends(options, mac).into_iter().map(Backend::name).collect::<Vec<_>>()
        };
        assert_eq!(names(&whole, true), ["metal", "moltenvk"], "KosmicKrisp is not timed");
        assert_eq!(names(&whole, false), ["system"]);
        let named = parse(&["surface-dispatch", "--driver", "kosmickrisp"]).unwrap();
        assert_eq!(names(&named, true), ["kosmickrisp"]);
        let metal = parse(&["surface-dispatch", "--backend", "metal"]).unwrap();
        assert_eq!(names(&metal, true), ["metal"]);
        for refused in [
            &["scene-500k", "--part", "frames"][..],
            &["surface-dispatch", "scene-500k", "--part", "frames"],
            &["--all", "--part", "frames"],
            &["surface-dispatch", "--part", "lunch"],
            &["surface-dispatch", "--part"],
            &["surface-dispatch", "--part", "frames", "--part", "cooks"],
        ] {
            assert!(parse(refused).is_err(), "{refused:?}");
        }
    }

    // ---- What a build cooked to ----

    /// MSL in the cook's form with a switch of `cases`, another inside its first case, and the
    /// surfaces' functions.
    fn msl(cases: usize, salt: u32) -> Vec<u8> {
        let mut text = String::from("#include <metal_stdlib>\n\n");
        for case in 1..cases {
            text.push_str(&format!(
                "SurfaceSample_0 Surface{case}_evaluate_0(SurfaceInput_0 thread* input_0)\n{{\n    \
                 if (true)\n    {{\n        a();\n    }}\n\n    return b;\n}}\n\n"
            ));
        }
        text.push_str("[[fragment]] void fs_main()\n{\n    for(;;)\n    {\n        switch(s_0)\n");
        text.push_str("        {\n");
        for case in 0..cases {
            text.push_str(&format!("        case {case}U:\n            {{\n"));
            if case == 0 {
                text.push_str("                switch(t_0)\n                {\n");
                text.push_str("                case 7U:\n                    { break; }\n");
                text.push_str("                }\n");
            }
            text.push_str(&format!("                x = {salt};\n            }}\n"));
        }
        text.push_str("        default:\n            { }\n        }\n    }\n}\n");
        text.into_bytes()
    }

    /// SPIR-V with a caseless switch around one of `cases`, each case two instructions longer
    /// than the one before it.
    fn spirv(cases: u32, salt: u32) -> Vec<u8> {
        let mut words: Vec<u32> = vec![0x0723_0203, 0x0001_0600, 0, 1_000, 0];
        let mut op = |code: u32, operands: &[u32]| {
            words.push(((operands.len() as u32 + 1) << 16) | code);
            words.extend_from_slice(operands);
        };
        op(247, &[900, 0]);
        op(251, &[1, 901]);
        op(248, &[901]);
        op(247, &[902, 0]);
        let literals: Vec<u32> = (0..cases).flat_map(|case| [case, 100 + case]).collect();
        op(251, &[[2, 903].as_slice(), literals.as_slice()].concat());
        for case in 0..cases {
            op(248, &[100 + case]);
            // A block of its own inside the case.
            op(248, &[500 + case]);
            for _ in 0..2 * case {
                op(133, &[3, salt, 5]);
            }
        }
        op(248, &[903]);
        op(249, &[902]);
        op(248, &[902]);
        op(133, &[3, salt, 5]);
        op(248, &[900]);
        words.iter().flat_map(|word| word.to_le_bytes()).collect()
    }

    /// A build of `surfaces` with `salt` in the two switched stages.
    fn cooked(surfaces: u32, salt: u32) -> Cooked {
        let switched = Stage {
            msl: msl(surfaces as usize, salt),
            spirv: spirv(surfaces, salt),
            metallib: u64::from(salt),
        };
        let other = Stage { msl: b"cull".to_vec(), spirv: spirv(1, 0), metallib: 9 };
        let stages = SWITCHED.iter().map(|name| ((*name).to_owned(), switched.clone()));
        Cooked(stages.chain([("renderer/cull.cs_main".to_owned(), other)]).collect())
    }

    #[test]
    fn a_switchs_own_cases_are_counted_in_both_targets() {
        assert_eq!(msl_switches(std::str::from_utf8(&msl(16, 1)).unwrap()), [16, 1]);
        let switches = spirv_switches(&spirv(16, 1)).unwrap();
        let cases: Vec<usize> = switches.iter().map(|switch| switch.cases.len()).collect();
        assert_eq!(cases, [0, 16], "the caseless one around the early return is counted apart");
        assert!(spirv_switches(b"not code").is_err());
        let mut cut = spirv(2, 1);
        cut.truncate(cut.len() - 4);
        assert!(spirv_switches(&cut).is_err());
    }

    #[test]
    fn a_cases_size_is_its_functions_lines_and_its_own_instructions() {
        let (lines, instructions) = cooked(4, 1).case_sizes(4).unwrap();
        // The signature, the body's five lines that are not blank and the two braces.
        assert_eq!(lines, [8, 8, 8]);
        assert_eq!(instructions, [4, 6, 8], "two labels, and two more a case");
        assert!(cooked(4, 1).case_sizes(5).is_err(), "a surface that was not cooked");
    }

    #[test]
    fn a_build_with_a_case_missing_is_refused() {
        let engine = cooked(1, 0);
        assert_eq!(cooked(16, 1).held(16, &engine, &[]), Ok(()));
        let error = cooked(15, 1).held(16, &engine, &[]).unwrap_err();
        assert!(error.contains("15 cases in the MSL and 15 in the SPIR-V, not 16"), "{error}");
        // One target alone is enough.
        for name in SWITCHED {
            let mut build = cooked(16, 1);
            build.0.get_mut(name).unwrap().msl = msl(15, 1);
            assert!(build.held(16, &engine, &[]).unwrap_err().contains("15 cases in the MSL"));
            let mut build = cooked(16, 1);
            build.0.get_mut(name).unwrap().spirv = spirv(15, 1);
            assert!(build.held(16, &engine, &[]).unwrap_err().contains("15 in the SPIR-V"));
        }
    }

    #[test]
    fn a_build_that_moves_another_stage_is_refused() {
        let engine = cooked(1, 0);
        let moved = |change: fn(&mut Stage)| {
            let mut build = cooked(16, 1);
            change(build.0.get_mut("renderer/cull.cs_main").unwrap());
            build.held(16, &engine, &[])
        };
        assert!(moved(|stage| stage.msl.push(b' ')).unwrap_err().contains("cull.cs_main"));
        assert!(moved(|stage| stage.spirv = spirv(1, 7)).unwrap_err().contains("cull.cs_main"));
        assert_eq!(moved(|stage| stage.metallib = 1), Ok(()), "a metallib's bytes move");
        let mut fewer = cooked(16, 1);
        fewer.0.remove("renderer/cull.cs_main");
        assert!(fewer.held(16, &engine, &[]).is_err());
    }

    #[test]
    fn a_salt_that_misses_a_switched_stage_is_refused() {
        let engine = cooked(1, 0);
        let last = cooked(16, 1);
        assert_eq!(cooked(16, 2).held(16, &engine, &[&last, &engine]), Ok(()));
        for name in SWITCHED {
            for target in ["msl", "spirv"] {
                let mut build = cooked(16, 2);
                let stage = build.0.get_mut(name).unwrap();
                match target {
                    "msl" => stage.msl = msl(16, 1),
                    _ => stage.spirv = spirv(16, 1),
                }
                let error = build.held(16, &engine, &[&engine, &last]).unwrap_err();
                assert!(error.contains(name), "{target}: {error}");
            }
        }
    }
}
