//! Milestone 3's measurements of a frame (its plan, section 4), which run on native Metal as
//! under a Vulkan driver, and whose files are written only where the run may be relied on: no
//! figure of a refused run is left where a criterion would be read from it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{
    Backend, Devices, Header, METAL_BACKEND, Machine, Measurement, OnDevice, Options, Record, Run,
    SHADERS_VAR, SHORT_VAR, Sampler, TRIANGLE_DEADLINE, WINDOWED, Workspace, build, build_client,
    canary_binaries, capture, client_adapter, default_workers, device_rows, figures, header,
    header_stem, held, metal_canary, nextest_args, no_run, outcome_field, outcome_fields,
    outcome_figures, pass_workers, read_file, run_canaries, shell_line, short_env, shown_path,
    validated_notes, write,
};
use crate::client::{self, CLIENT, FixedRun, Judged};
use crate::condition::{self, Evidence, Facts, Layout, Watch, Watched};
use crate::measure::ClientBackend;
use crate::test_targets::TARGET;
use crate::vulkan;

/// Writes the files of a run where nothing is said against it, and otherwise none: its figures
/// go to standard error, and every reason is the error, with each file of the run's name that
/// stands from an earlier one.
///
/// # Errors
///
/// A reason not to write, or a file that cannot be.
fn write_or_refuse(
    out: &Path,
    header: &Header,
    figures: &[(String, String)],
    output: &str,
    against: &[String],
) -> Result<Vec<PathBuf>, String> {
    if against.is_empty() {
        return write(out, header, figures, output);
    }
    for (name, value) in figures {
        eprintln!("measure: not recorded: {name} {value}");
    }
    let mut why = format!("no file is written: {}", against.join("; "));
    for kind in ["md", "json"] {
        let file = format!("{}.{kind}", header_stem(header));
        if out.join(&file).exists() {
            why.push_str(&format!("; {file} is an earlier run's"));
        }
    }
    Err(why)
}

/// What the client's runs on one backend are made under, every validator it has on.
enum Under<'a> {
    /// `lactose-rhi-metal`, under Metal's API and shader validation.
    Metal,
    /// `lactose-rhi-vulkan`, under the pinned layer and, on MoltenVK, Metal's validators too.
    Vulkan(&'a vulkan::Run),
}

impl Under<'_> {
    fn backend(&self) -> ClientBackend {
        match self {
            Self::Metal => ClientBackend::Metal,
            Self::Vulkan(_) => ClientBackend::Vulkan,
        }
    }

    /// Whether Metal's validators are on.
    fn metal(&self) -> bool {
        match self {
            Self::Metal => true,
            Self::Vulkan(run) => run.metal,
        }
    }

    fn apply(&self, command: &mut Command) {
        match self {
            Self::Metal => {
                vulkan::MetalValidators::Both.apply(command).env_remove("LACTOSE_GPU_ADAPTER");
            }
            Self::Vulkan(run) => {
                run.apply(command);
            }
        }
    }
}

/// `scene-frame`: on each backend, its validators' canaries, then the client binary's two
/// fixed-frame runs over cooked packs ([`FixedRun`]), each in a process of its own; one pair of
/// files for each backend, written where every canary was heard and both comparisons held.
pub(super) fn run_scene_frame(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    out: &Path,
    devices: &mut Devices,
) -> Result<Vec<PathBuf>, String> {
    let shaders = devices.shaders(workspace)?;
    let binary = build_client(workspace)?;
    let dir = workspace.target_dir.join("measure").join("scene-frame");
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    client::cook_scenes(&workspace.cargo, &workspace.root, &dir)?;
    let facts = Facts::read();
    let client = Client { workspace, options, machine, m, out, binary, shaders, dir, facts };
    on_each(options.backends(cfg!(target_os = "macos")), |backend| match backend {
        Backend::Metal => client.on_metal(),
        Backend::Vulkan(driver) => devices
            .get(workspace, options, driver)
            .and_then(|device| client.on_vulkan(driver, device)),
    })
}

/// `run` on each of `backends`, one that fails keeping none of the rest from running:
/// every file written, or why each backend that failed did.
pub(super) fn on_each(
    backends: impl IntoIterator<Item = Backend>,
    mut run: impl FnMut(Backend) -> Result<Vec<PathBuf>, String>,
) -> Result<Vec<PathBuf>, String> {
    let (mut written, mut failed) = (Vec::new(), Vec::new());
    for backend in backends {
        match run(backend) {
            Ok(files) => written.extend(files),
            Err(why) => failed.push(format!("under {}: {why}", backend.name())),
        }
    }
    if failed.is_empty() {
        return Ok(written);
    }
    for file in &written {
        eprintln!("measure: wrote {}", file.display());
    }
    Err(failed.join(", and "))
}

/// What the client's runs share on every backend.
struct Client<'a> {
    workspace: &'a Workspace,
    options: &'a Options,
    machine: &'a Machine,
    m: &'static Measurement,
    out: &'a Path,
    binary: PathBuf,
    shaders: PathBuf,
    /// The runs' own directory, which holds the packs.
    dir: PathBuf,
    facts: Facts,
}

impl Client<'_> {
    fn on_metal(&self) -> Result<Vec<PathBuf>, String> {
        let mut canaries = Record::default();
        for canary in vulkan::METAL_CANARIES {
            metal_canary(self.workspace, canary, &mut canaries)?;
        }
        self.run(Backend::Metal, &Under::Metal, None, canaries, |named| {
            let row = |name: &str, value: String| (name.to_owned(), value);
            vec![
                row("Device", named.unwrap_or("unreported").to_owned()),
                row("Driver", format!("Metal, {}'s own, `--backend metal`", self.machine.os)),
                row(
                    "Validation",
                    "Metal's API and shader validation, each canary run in a process of its own \
                     first"
                        .to_owned(),
                ),
                row("Presentation", WINDOWED.to_owned()),
                row("Environment", {
                    let set = vulkan::MetalValidators::Both.settings().iter();
                    let set = set.map(|(name, value)| format!("`{name}={value}`"));
                    set.collect::<Vec<_>>().join(", ")
                }),
            ]
        })
    }

    fn on_vulkan(&self, driver: vulkan::Driver, device: &OnDevice) -> Result<Vec<PathBuf>, String> {
        let root = &self.workspace.root;
        let pin = vulkan::Pin::parse(&read_file(&root.join(vulkan::PIN_FILE))?)?;
        let sdk = vulkan::sdk(&pin, &self.workspace.target_dir)?;
        let [layers, no_layers] = vulkan::layer_dirs(&sdk, &self.dir)?;
        let chosen = held(self.options.adapter.as_deref(), device.chosen.as_ref())?;
        let run = vulkan::Run::environment(
            driver,
            &sdk,
            [&layers, &no_layers, &self.shaders],
            vulkan::Validators::Plain,
            chosen.map(|chosen| chosen.asked.as_str()),
        )?;
        // The canaries run in the repository's root, the client in the runs' directory.
        run.refuse_overrides(root)?;
        run.refuse_overrides(&self.dir)?;
        let canaries = run_canaries(self.workspace, &run, &canary_binaries(self.workspace)?)?;
        let backend = Backend::Vulkan(driver);
        self.run(backend, &Under::Vulkan(&run), device.chosen.as_ref(), canaries, |named| {
            validated_notes(device, named, &run, &pin, [root, &sdk.root])
        })
    }

    /// Makes both runs under `under`, on the device `chosen` where `--adapter` chose one, after
    /// its `canaries`, and writes the backend's files where all of them hold. `notes` gives the
    /// header's rows of the device, by the name the runs logged.
    fn run(
        &self,
        backend: Backend,
        under: &Under<'_>,
        chosen: Option<&super::Chosen>,
        canaries: Record,
        notes: impl FnOnce(Option<&str>) -> Vec<(String, String)>,
    ) -> Result<Vec<PathBuf>, String> {
        let dirs = [self.shaders.as_path(), self.dir.as_path()];
        let adapter = chosen.map(|chosen| chosen.asked.as_str());
        let (mut judged, mut ran) = (Vec::new(), Vec::new());
        let watch = Watch::start();
        let sampler = Sampler::start();
        for run in FixedRun::ALL {
            let args = run.args(under.backend(), adapter, dirs, backend.name());
            let mut command = Command::new(&self.binary);
            under.apply(&mut command);
            command.args(&args).current_dir(&self.dir).stdin(Stdio::null());
            pass_workers(&mut command, self.machine);
            eprintln!(
                "measure: scene-frame under {}, `{}`, {} frames",
                backend.name(),
                run.scene(),
                run.frames()
            );
            let ended = vulkan::run_bounded(&mut command, TRIANGLE_DEADLINE)
                .map_err(|e| format!("cannot run {}: {e}", self.binary.display()))?;
            let root = &self.workspace.root;
            let shown: Vec<String> =
                args.iter().map(|arg| shown_path(root, Path::new(arg))).collect();
            ran.push(shell_line(&[], &format!("target/release/{CLIENT}"), &shown));
            judged.push((run, run.judge(chosen, &ended, under.metal())));
        }
        let load = sampler.stop();
        let samples = watch.stop().samples;
        let named = judged.iter().find_map(|(_, (_, _, ended))| client_adapter(&ended.text()));
        let Record { found, failures, output } = frame_record(canaries, &judged);
        let workers = default_workers(self.machine);
        let ran = ran.join("`, then `");
        let mut header = header(self.options, self.machine, self.m, "release", workers, ran, load);
        header.variant = Some(backend.name());
        header.label = Some(self.facts.label());
        header.notes.extend(notes(named.as_deref()));
        header.notes.extend(self.facts.rows());
        header.notes.extend(condition::rows(&samples));
        header.notes.push((
            "Comparison".to_owned(),
            "over `reduced` a pixel surely drawn or surely clear is the reference's exactly or the \
             run fails, and one within a quarter of a pixel of an edge is one of the colours that \
             meet there; over `walkers` a pixel within that margin is not compared, and another is \
             the host's within 2 of 255 in each channel or the run fails; a walker's vertex is the \
             host's within 32 units of position and 48 of normal"
                .to_owned(),
        ));
        write_or_refuse(self.out, &header, &found, &output, &failures)
    }
}

/// One backend's record: its `canaries`' rows, failures and output, then each run's as it was
/// judged, its figures named for its scene.
fn frame_record(canaries: Record, judged: &[(FixedRun, Judged)]) -> Record {
    let mut record = canaries;
    for (run, (verdict, _, ended)) in judged {
        let scene = run.scene();
        let named = |(name, value)| (format!("{scene}.{name}"), value);
        record.found.extend(run_figures(*run, ended, verdict).into_iter().map(named));
        record.failures.extend(verdict.failure.iter().map(|why| format!("`{scene}`: {why}")));
        record.output.push_str(&vulkan::entry(CLIENT, scene, &[], verdict, ended));
        record.output.push_str(&vulkan::output(CLIENT, ended));
    }
    record
}

/// The figures of the run that `ended`: how it ended, its frames and those of them the criterion
/// counts, the pixels held and how far the farthest was, and what its validators said.
fn run_figures(
    run: FixedRun,
    ended: &vulkan::Ended,
    verdict: &vulkan::Verdict,
) -> Vec<(String, String)> {
    let mut found = vec![("run".to_owned(), ended.status.clone())];
    let line = ended.stdout.lines().find(|line| outcome_fields(line).is_some());
    if let Some((outcome, counted)) =
        line.and_then(outcome_fields).zip(line.and_then(outcome_figures))
    {
        let mut row = |name: &str, value: String| found.push((name.to_owned(), value));
        let count = |name: &str| {
            let value = counted.iter().find(|(n, _)| n == name).map(|(_, value)| value);
            value.and_then(|value| value.parse::<u64>().ok())
        };
        let text = |count: Option<u64>| count.map_or_else(|| "none".to_owned(), |n| n.to_string());
        let frames = count("frames");
        row("frames", text(frames));
        match run {
            // The binary counts those asked for from the load on and ends after them.
            FixedRun::Streamed => {
                let asked = run.frames().parse::<u64>().ok();
                row("frames_before_the_load", {
                    text(frames.zip(asked).and_then(|(ran, asked)| ran.checked_sub(asked)))
                });
                row("frames_from_the_load", text(asked));
            }
            FixedRun::Walk => {
                let joined = outcome_field(outcome, "joined").unwrap_or_default();
                let joined = joined.strip_prefix("Some(").and_then(|j| j.strip_suffix(')'));
                let joined = joined.and_then(|joined| joined.parse::<u64>().ok());
                row("joined_at_frame", text(joined));
                row("frames_from_the_join", {
                    text(frames.zip(joined).and_then(|(ran, joined)| ran.checked_sub(joined)))
                });
            }
        }
        row("packs", outcome_field(outcome, "packs").unwrap_or_else(|| "none".to_owned()));
        let compared = count("counts.drawn").zip(count("counts.clear"));
        row("pixels_compared", text(compared.map(|(drawn, clear)| drawn + clear)));
        row("pixels_within_the_margin", text(count("counts.margin")));
        match run {
            // The binary ends with 1 on any difference, and prints no outcome.
            FixedRun::Streamed => {
                row("greatest_difference", text(compared.map(|_| 0)));
                let surely = counted.iter().find(|(name, _)| name == "surely");
                let surely = surely.map_or(0, |(_, list)| list.split(", ").count() as u64);
                row("instances_held", surely.to_string());
            }
            FixedRun::Walk => {
                let walk = outcome_field(outcome, "walk").unwrap_or_default();
                let field = |name| outcome_field(&walk, name).unwrap_or_else(|| "none".to_owned());
                row("greatest_difference", field("worst"));
                // The first `characters` is the skinning's, beside the pixels' own.
                let skinned = walk.split_once("Skinned { ").map_or("", |(_, skinned)| skinned);
                let skin = |name| {
                    let value = outcome_field(skinned, name).unwrap_or_else(|| "none".to_owned());
                    value.trim_end_matches(" }").to_owned()
                };
                row("characters_held", skin("characters"));
                row("vertices_held", skin("vertices"));
                row("greatest_position_units", skin("position"));
                row("greatest_normal_units", skin("normal"));
                row("characters_seen", field("seen"));
                row("pixels_lit", field("lit"));
            }
        }
        row("messages", text(count("messages")));
    }
    found.push(("validator_messages".to_owned(), verdict.messages.len().to_string()));
    found.push(("driver_lines".to_owned(), verdict.driver.len().to_string()));
    found
}

/// The variable that names the layout [`Run::SceneField`]'s test reads a Vulkan driver's frames
/// in: [`Layout::name`]'s.
pub(super) const LAYOUT_VAR: &str = "LACTOSE_MEASURE_LAYOUT";
/// The variable that names the pipeline cache's file its pipelines are made with.
pub(super) const CACHE_VAR: &str = "LACTOSE_MEASURE_PIPELINE_CACHE";
/// The test of its pipelines, beside the measurement's own.
pub(super) const PIPELINES_TEST: &str = "the_fields_pipelines";

/// The timestamp tests of `lactose-rhi-vulkan` that print the driver's verdict on both writes
/// inside the work's own submit, each with the work its line names.
const IN_SUBMIT_TESTS: [(&str, &str); 2] = [
    ("dispatch", "timestamps_in_a_lagging_dispatchs_submit_give_the_drivers_verdict"),
    ("render pass", "timestamps_in_a_lagging_render_passs_submit_give_the_drivers_verdict"),
];
/// Those that hold the bracket, and fail where the driver does not.
const BRACKET_TESTS: [&str; 2] = [
    "timestamps_around_a_lagging_dispatch_read_its_lag",
    "timestamps_in_submits_around_a_lagging_render_pass_read_its_lag",
];

/// A timestamp test, as an ignored test on a device.
const fn timestamp_test(test: &'static str) -> Run {
    Run::Device { package: "lactose-rhi-vulkan", file: "crates/rhi-vulkan/tests/device.rs", test }
}

/// The verdict on `work` in `output`, an in-submit test's: whether it held, and the verdict as
/// the test wrote it.
///
/// # Errors
///
/// The test printed no verdict on `work`, or none this reads.
fn verdict(output: &str, work: &str) -> Result<(bool, String), String> {
    let start = format!("in-submit verdict: {work}: ");
    // Under the test's own `test <name> ... ` where it is the first line printed.
    let said = output.lines().find_map(|line| line.split_once(&start));
    let (_, said) =
        said.ok_or_else(|| format!("the timestamp test of a {work} gave no verdict"))?;
    match said.split(',').next() {
        Some("held") => Ok((true, said.to_owned())),
        Some("failed") => Ok((false, said.to_owned())),
        _ => Err(format!("the timestamp test of a {work} gave a verdict not known: `{said}`")),
    }
}

/// [`Field::layout`]'s answer, `run` giving a timestamp test's output, or why it failed.
fn layout_by(
    run: impl Fn(&'static str) -> Result<String, String>,
) -> Result<(Layout, Rows, Vec<String>), String> {
    let (mut both, mut rows) = (true, Rows::new());
    for (work, test) in IN_SUBMIT_TESTS {
        let (held, said) = verdict(&run(test)?, work)?;
        both &= held;
        rows.push((format!("layout.in_submit.{}", work.replace(' ', "_")), said));
    }
    if both {
        return Ok((Layout::InSubmit, rows, Vec::new()));
    }
    let mut failures = Vec::new();
    for test in BRACKET_TESTS {
        let result = run(test);
        let said = if result.is_ok() { "held" } else { "failed" };
        rows.push((format!("layout.bracket.{test}"), said.to_owned()));
        if let Err(why) = result {
            failures.push(format!("the bracket does not hold under the driver: {test}: {why}"));
        }
    }
    Ok((Layout::Bracket, rows, failures))
}

/// The frames that read no time, by scenario, of `found`: each figure `<scenario>.frames_untimed`.
///
/// # Errors
///
/// A count that is none, or no such figure at all: nothing then says every frame read a time.
pub(super) fn untimed(found: &[(String, String)]) -> Result<Vec<(String, u64)>, String> {
    let counts = found.iter().filter_map(|(name, value)| {
        let scenario = name.strip_suffix(".frames_untimed")?;
        let count = value.parse().map_err(|_| format!("`{name}` is `{value}`, not a count"));
        Some(count.map(|count| (scenario.to_owned(), count)))
    });
    let counts = counts.collect::<Result<Vec<_>, _>>()?;
    if counts.is_empty() {
        return Err("the test printed no count of the frames that read no time".to_owned());
    }
    Ok(counts)
}

/// `scene-500k`: on each backend, a Vulkan driver's verdict on its timestamps, the pipelines
/// made cold and then warm in processes of their own, and the field's frame at each station;
/// one pair of files a backend, written where [`condition::trusted`] finds nothing against it.
pub(super) fn run_scene_field(
    workspace: &Workspace,
    options: &Options,
    machine: &Machine,
    m: &'static Measurement,
    out: &Path,
    devices: &mut Devices,
) -> Result<Vec<PathBuf>, String> {
    let shaders = devices.shaders(workspace)?;
    let dir = workspace.target_dir.join("measure").join(m.name);
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    build(workspace, &no_run(&nextest_args(m.run, TARGET)))?;
    let facts = Facts::read();
    let field = Field { workspace, options, machine, m, out, shaders, dir, facts };
    on_each(options.backends(cfg!(target_os = "macos")), |backend| match backend {
        Backend::Metal => field.read(backend, None),
        Backend::Vulkan(driver) => {
            let device = devices.get(workspace, options, driver)?;
            held(options.adapter.as_deref(), device.chosen.as_ref())?;
            field.read(backend, Some(device))
        }
    })
}

/// What the processes of `scene-500k`, of `memory-m3` and of `surface-dispatch` share on every
/// backend.
pub(super) struct Field<'a> {
    pub(super) workspace: &'a Workspace,
    pub(super) options: &'a Options,
    pub(super) machine: &'a Machine,
    pub(super) m: &'static Measurement,
    pub(super) out: &'a Path,
    pub(super) shaders: PathBuf,
    /// The directory of the pipeline caches `scene-500k`'s runs keep between two processes.
    pub(super) dir: PathBuf,
    pub(super) facts: Facts,
}

impl Field<'_> {
    /// The process of the ignored test `run` of `target` on `device`, or on native Metal where there
    /// is none, with no validator, the engine's shaders and `extra`, which may name others.
    pub(super) fn command(
        &self,
        run: Run,
        target: &str,
        device: Option<&OnDevice>,
        extra: &[(&str, &Path)],
    ) -> Command {
        let mut command = Command::new(&self.workspace.cargo);
        command.args(nextest_args(run, target)).current_dir(&self.workspace.root);
        match device {
            Some(device) => {
                device.run.apply(&mut command);
            }
            None => {
                let names = std::env::vars_os().filter_map(|(name, _)| name.into_string().ok());
                for name in vulkan::cleared(names) {
                    command.env_remove(name);
                }
                command.env(METAL_BACKEND.0, METAL_BACKEND.1);
            }
        }
        // The variables of these tests, so that the caller's do not leak in.
        for name in [SHORT_VAR, LAYOUT_VAR, CACHE_VAR] {
            command.env_remove(name);
        }
        command.envs(short_env(self.options)).env(SHADERS_VAR, &self.shaders);
        command.envs(extra.iter().copied());
        pass_workers(&mut command, self.machine);
        command
    }

    /// The layout `device`'s driver is read in (decision 5.17 of the milestone 3 plan): in the
    /// frame's own submit where both works held there, and otherwise in the bracket. With it
    /// the figures that say so, and why each of the layout's tests that failed did.
    pub(super) fn layout(&self, device: &OnDevice) -> Result<(Layout, Rows, Vec<String>), String> {
        build(self.workspace, &no_run(&nextest_args(timestamp_test(BRACKET_TESTS[0]), TARGET)))?;
        layout_by(|test| {
            eprintln!("measure: {}'s {test}", device.setting.driver);
            capture(&mut self.command(timestamp_test(test), TARGET, Some(device), &[]), |_, _| {})
        })
    }

    /// The figures of the field's pipelines made with no cache and then from the cache that run
    /// wrote, each in a process of its own.
    fn pipelines(&self, backend: Backend, device: Option<&OnDevice>) -> Result<Rows, String> {
        let Some((package, file, _)) = self.m.run.ignored_test() else { return Ok(Rows::new()) };
        let run = Run::Device { package, file, test: PIPELINES_TEST };
        let cache = self.dir.join(format!("{}.pipelines", backend.name()));
        // A run that was stopped may have left one.
        let _ = fs::remove_file(&cache);
        let mut rows = Rows::new();
        for start in ["cold", "warm"] {
            eprintln!("measure: the pipelines, {start}, under {}", backend.name());
            let mut command = self.command(run, TARGET, device, &[(CACHE_VAR, &cache)]);
            let found = figures(&capture(&mut command, |_, _| {})?)?;
            if !found.iter().any(|(name, _)| *name == format!("pipelines.{start}.count")) {
                return Err(format!("the pipelines' test made none {start}"));
            }
            // The device's own figures are the frames' process's to give, once in a file.
            rows.extend(found.into_iter().filter(|(name, _)| name.starts_with("pipelines.")));
        }
        fs::remove_file(&cache).map_err(|e| format!("{}: {e}", cache.display()))?;
        Ok(rows)
    }

    fn read(&self, backend: Backend, device: Option<&OnDevice>) -> Result<Vec<PathBuf>, String> {
        let (layout, layout_rows, layout_failures) = match device {
            None => (Layout::Interval, Rows::new(), Vec::new()),
            Some(device) => self.layout(device)?,
        };
        let pipelines = self.pipelines(backend, device)?;

        let layout_name = Path::new(layout.name());
        let named = [(LAYOUT_VAR, layout_name)];
        // Metal's interval is the only one there, and no choice of the test's.
        let extra = if device.is_some() { &named[..] } else { &[] };
        let mut command = self.command(self.m.run, TARGET, device, extra);
        eprintln!("measure: {} under {}, {}", self.m.name, backend.name(), layout.name());
        let watch = Watch::start();
        let sampler = Sampler::start();
        let output = capture(&mut command, |_, _| {});
        let load = sampler.stop();
        let Watched { samples, parted } = watch.stop();
        let output = output?;
        let mut found = figures(&output)?;
        let untimed = untimed(&found)?;
        let mut notes = match device {
            Some(device) => device_rows(device, &found)?,
            None => self.metal_rows(&found),
        };
        let workers = found.iter().find(|(name, _)| name == "frame_workers");
        let workers = workers.map_or_else(|| "unreported".to_owned(), |(_, n)| n.clone());
        found.extend(layout_rows);
        found.extend(pipelines);

        notes.push(("Timed in".to_owned(), timed_in(layout).to_owned()));
        notes.push(("High-water marks".to_owned(), MARKS.to_owned()));
        notes.extend(self.facts.rows());
        notes.extend(condition::rows(&samples));
        let mut shown = short_env(self.options);
        shown.push((SHADERS_VAR, shown_path(&self.workspace.root, &self.shaders)));
        shown.extend(extra.iter().map(|(name, _)| (*name, layout.name().to_owned())));
        let ran = shell_line(&shown, "cargo", &nextest_args(self.m.run, TARGET));
        let mut header = header(self.options, self.machine, self.m, "release", workers, ran, load);
        header.variant = Some(backend.name());
        header.label = Some(field_label(backend, &self.facts.label()));
        header.notes.extend(notes);
        let evidence = Evidence {
            samples: &samples,
            parted,
            untimed: &untimed,
            layout_failures: &layout_failures,
        };
        let against = condition::trusted(&evidence).err().unwrap_or_default();
        write_or_refuse(self.out, &header, &found, &output, &against)
    }

    /// The header's rows of the Metal device, by the name among `found`.
    pub(super) fn metal_rows(&self, found: &[(String, String)]) -> Rows {
        let device = found.iter().find(|(name, _)| name == "device.adapter");
        let device = device.map_or("unreported", |(_, name)| name.as_str());
        vec![
            ("Device".to_owned(), device.to_owned()),
            ("Driver".to_owned(), {
                format!("Metal, {}'s own, `--backend metal`", self.machine.os)
            }),
            (
                "Validation".to_owned(),
                "none: every variable that turns a validator of Metal's on is cleared".to_owned(),
            ),
        ]
    }
}

/// Figures, or a header's rows: each a name and a value.
pub(super) type Rows = Vec<(String, String)>;

/// The first line's label of `scene-500k`'s file under `backend` on the machine `label`
/// describes: beside it, that decision 5.4 reads a layered driver against no criterion.
fn field_label(backend: Backend, label: &str) -> String {
    use vulkan::Driver::{KosmicKrisp, MoltenVk};

    match backend {
        Backend::Vulkan(MoltenVk | KosmicKrisp) => format!("{label}; read against no criterion"),
        _ => label.to_owned(),
    }
}

/// What the header says of the cull's high-water marks, the figures `marks.*`: what they are
/// the most of.
const MARKS: &str = "the most any frame of the run drew, the untimed checks and every timed frame \
                     among them, with every region of the field held and under the field's own view \
                     at its three stations: of the entry table in entries, and of each pipeline's \
                     range of the compacted buffer in triangles. Counts, and no times";

/// What the header says of `layout`: what a time holds, and what `idle` does.
pub(super) const fn timed_in(layout: Layout) -> &'static str {
    match layout {
        Layout::Interval => {
            "Metal's interval: from the GPU's start on the frame's first command buffer to its end \
             on the last. An `idle` interval is from a frame's submit to the next one's less that \
             time, and is not idle: small dispatches keep the GPU at work in it, at most 128 an \
             interval (`intervals_at_128_fillers` counts those that reached it) and none of them \
             timed"
        }
        Layout::InSubmit => {
            "in-submit: two timestamps, at the two ends of the frame's own commands. `floor` is a \
             frame that clears the target and draws nothing, never subtracted. An `idle` interval \
             is from a frame's submit to the next one's less its time"
        }
        Layout::Bracket => {
            "bracket: two timestamps in submits of their own on either side of the frame's, each \
             waiting on the one before, so a time holds the handoffs between the three and the \
             host's submit of the frame. `floor` is a frame that clears the target and draws \
             nothing, read so, and is never subtracted. An `idle` interval is from a frame's \
             submit to the next one's less its time"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::sample_header;
    use super::*;

    /// The outcome lines of the gate's two runs on Metal, `surely` cut to the count it holds.
    fn outcome(run: FixedRun) -> String {
        match run {
            FixedRun::Streamed => format!(
                "Outcome {{ packs: 1, frames: 606, drew: 303, held: 303, shed: 0, dropped: 0, \
                 busy: 0, joined: None, counts: Some(Counts {{ drawn: 12803, clear: 181215, \
                 margin: 2590 }}), surely: Some([{}]), walk: None, messages: 0, recoveries: 0 }}\n",
                vec!["108"; 64].join(", ")
            ),
            FixedRun::Walk => "Outcome { packs: 2, frames: 210, drew: 193, held: 17, shed: 0, \
                               dropped: 0, busy: 0, joined: Some(60), counts: Some(Counts { drawn: \
                               2437481, clear: 360151, margin: 348096 }), surely: None, walk: \
                               Some(Walk { skinned: Skinned { characters: 256, vertices: 1245184, \
                               position: 5.98, normal: 3.81 }, terrain: 2437026, lit: 1707985, \
                               characters: 455, clear: 360151, margin: 348096, one_depth: 0, seen: \
                               66, worst: 1, clamped: 0, steps: [175, 111] }), messages: 0, \
                               recoveries: 0 }\n"
                .to_owned(),
        }
    }

    fn ended(code: i32, stdout: &str, stderr: &str) -> vulkan::Ended {
        vulkan::Ended {
            succeeded: code == 0,
            status: format!("exit status: {code}"),
            stdout: stdout.to_owned(),
            stderr: stderr.to_owned(),
            killed_at: None,
        }
    }

    /// The record of both runs, the one of `altered` having ended as given instead.
    fn record(altered: Option<(FixedRun, vulkan::Ended)>) -> Record {
        let judged: Vec<_> = FixedRun::ALL
            .into_iter()
            .map(|run| {
                let given = altered.as_ref().filter(|(of, _)| *of == run);
                let ended = given.map_or_else(|| ended(0, &outcome(run), ""), |(_, e)| e.clone());
                (run, run.judge(None, &ended, false))
            })
            .collect();
        frame_record(Record::default(), &judged)
    }

    /// What `record` leaves in a directory of its own, and what is said of it.
    fn settled(name: &str, record: &Record) -> (usize, Result<Vec<PathBuf>, String>) {
        let out = std::env::temp_dir().join(format!("xtask-frame-{}-{name}", std::process::id()));
        fs::create_dir_all(&out).unwrap();
        let Record { found, failures, output } = record;
        let result = write_or_refuse(&out, &sample_header(), found, output, failures);
        let left = fs::read_dir(&out).unwrap().count();
        fs::remove_dir_all(&out).unwrap();
        (left, result)
    }

    /// Both runs' figures, each under its scene's name, with the frames the criterion counts told
    /// from those before them.
    #[test]
    fn both_runs_that_hold_are_written_with_the_frames_each_counts() {
        let record = record(None);
        assert_eq!(record.failures, Vec::<String>::new());
        let get = |name: &str| {
            let row = record.found.iter().find(|(n, _)| n == name);
            row.map_or_else(|| panic!("no {name} in {:?}", record.found), |(_, v)| v.as_str())
        };
        for (name, value) in [
            ("reduced.frames", "606"),
            ("reduced.frames_before_the_load", "6"),
            ("reduced.frames_from_the_load", "600"),
            ("reduced.packs", "1"),
            ("reduced.pixels_compared", "194018"),
            ("reduced.pixels_within_the_margin", "2590"),
            ("reduced.greatest_difference", "0"),
            ("reduced.instances_held", "64"),
            ("walkers.frames", "210"),
            ("walkers.joined_at_frame", "60"),
            ("walkers.frames_from_the_join", "150"),
            ("walkers.packs", "2"),
            ("walkers.pixels_compared", "2797632"),
            ("walkers.greatest_difference", "1"),
            ("walkers.characters_held", "256"),
            ("walkers.vertices_held", "1245184"),
            ("walkers.greatest_position_units", "5.98"),
            ("walkers.greatest_normal_units", "3.81"),
            ("walkers.characters_seen", "66"),
            ("walkers.pixels_lit", "1707985"),
            ("walkers.validator_messages", "0"),
        ] {
            assert_eq!(get(name), value, "{name}");
        }
        let (left, result) = settled("held", &record);
        assert_eq!((left, result.unwrap().len()), (2, 2));
    }

    /// Either run's comparison failing leaves no file, though the other's held.
    #[test]
    fn a_failed_comparison_of_either_run_writes_no_file() {
        for (run, why) in [
            (FixedRun::Streamed, "InvalidData: pixel (3, 4) is [0, 0, 0, 255], expected Clear"),
            (FixedRun::Walk, "InvalidData: character 3, vertex 4: past its bound"),
        ] {
            let failed = ended(1, "", &format!("lactose-app-client: {why}\n"));
            let (left, result) = settled(run.file(), &record(Some((run, failed))));
            let error = result.unwrap_err();
            assert_eq!(left, 0, "{run:?}: {error}");
            assert!(error.contains(&format!("`{}`: ", run.scene())), "{error}");
            // A comparison never made is one that did not hold.
            let counts = outcome(run);
            let at = counts.find("counts: ").unwrap();
            let end = at + counts[at..].find("}), ").unwrap() + 2;
            let none = format!("{}counts: None{}", &counts[..at], &counts[end..]);
            let (left, result) = settled(run.file(), &record(Some((run, ended(0, &none, "")))));
            assert_eq!(left, 0, "{run:?}: {result:?}");
            assert!(result.unwrap_err().contains("was not compared"), "{none}");
        }
    }

    /// A run whose every frame came before the region it joined had loaded drew another scene.
    #[test]
    fn a_run_whose_every_frame_was_before_the_load_writes_no_file() {
        let early = outcome(FixedRun::Streamed).replace("frames: 606", "frames: 600");
        let early = record(Some((FixedRun::Streamed, ended(0, &early, ""))));
        let (left, result) = settled("early", &early);
        assert_eq!(left, 0);
        assert!(result.unwrap_err().contains("none before the region had loaded"));
        let early = outcome(FixedRun::Walk).replace("frames: 210", "frames: 209");
        let early = record(Some((FixedRun::Walk, ended(0, &early, ""))));
        assert!(settled("early", &early).1.unwrap_err().contains("150 from the join"));
    }

    /// A refused run's error names the files an earlier one of its name left, and leaves them.
    #[test]
    fn a_refusal_names_the_earlier_files_that_stand() {
        let out = std::env::temp_dir().join(format!("xtask-frame-{}-stands", std::process::id()));
        fs::create_dir_all(&out).unwrap();
        let (header, figures) = (sample_header(), [("a".to_owned(), "1".to_owned())]);
        let refuse = || write_or_refuse(&out, &header, &figures, "", &["hot".to_owned()]);
        assert_eq!(refuse(), Err("no file is written: hot".to_owned()));
        let written = write_or_refuse(&out, &header, &figures, "", &[]).unwrap();
        let read = || written.iter().map(|file| fs::read(file).unwrap()).collect::<Vec<_>>();
        let before = read();
        let error = refuse().unwrap_err();
        for file in &written {
            let name = file.file_name().unwrap().to_str().unwrap();
            assert!(error.contains(&format!("; {name} is an earlier run's")), "{error}");
        }
        assert_eq!(read(), before);
        fs::remove_dir_all(&out).unwrap();
    }

    /// A backend that fails is the measurement's failure and keeps none after it from running.
    #[test]
    fn a_backend_that_fails_keeps_none_after_it_from_running() {
        let options = super::super::parse(&["scene-500k"]).unwrap();
        let asked = options.backends(cfg!(target_os = "macos"));
        let mut ran = Vec::new();
        let result = on_each(asked.clone(), |backend| {
            ran.push(backend);
            if ran.len() == 1 { Err("no device".to_owned()) } else { Ok(Vec::new()) }
        });
        assert_eq!(ran, asked);
        assert_eq!(result, Err(format!("under {}: no device", asked[0].name())));
        assert_eq!(
            on_each(asked.clone(), |_| Ok(vec![PathBuf::new()])).unwrap().len(),
            asked.len()
        );
    }

    /// The layout is in-submit where both works held there, with no bracket run; else the
    /// bracket, each of its failures against the file; and a test with no verdict is an error.
    #[test]
    fn a_layout_is_chosen_by_both_verdicts_and_a_failed_bracket_is_said() {
        let said = |test: &str, held: [bool; 2]| {
            let at = IN_SUBMIT_TESTS.iter().position(|(_, in_submit)| *in_submit == test)?;
            let word = if held[at] { "held, 0" } else { "failed, 7" };
            let rounds = "of 64 rounds outside the band, at most 1.75ms short";
            Some(format!("in-submit verdict: {}: {word} {rounds}\n", IN_SUBMIT_TESTS[at].0))
        };
        let (layout, rows, failures) = layout_by(|test| {
            Ok(said(test, [true; 2]).unwrap_or_else(|| panic!("{test} was not needed")))
        })
        .unwrap();
        assert_eq!((layout, failures.len()), (Layout::InSubmit, 0));
        let names: Vec<&str> = rows.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["layout.in_submit.dispatch", "layout.in_submit.render_pass"]);
        assert!(rows.iter().all(|(_, said)| said.ends_with("at most 1.75ms short")), "{rows:?}");

        for held in [[true, false], [false, true], [false; 2]] {
            let (layout, rows, failures) =
                layout_by(|test| Ok(said(test, held).unwrap_or_default())).unwrap();
            assert_eq!((layout, rows.len(), failures.len()), (Layout::Bracket, 4, 0), "{held:?}");
        }
        let (layout, rows, failures) =
            layout_by(|test| said(test, [false; 2]).ok_or_else(|| "it ended with 101".to_owned()))
                .unwrap();
        assert_eq!((layout, failures.len()), (Layout::Bracket, 2));
        assert!(rows[2..].iter().all(|(_, said)| said == "failed"), "{rows:?}");
        assert!(layout_by(|_| Ok("ok\n".to_owned())).is_err());
        assert!(layout_by(|_| Err("it ended with 101".to_owned())).is_err());
    }

    #[test]
    fn the_drivers_verdict_is_read_from_the_tests_own_line() {
        let first = "test device::t ... in-submit verdict: dispatch: held, 0 of 64 rounds outside \
                     the band, at most 1.75ms short\nok\n";
        let held = "held, 0 of 64 rounds outside the band, at most 1.75ms short".to_owned();
        assert_eq!(verdict(first, "dispatch"), Ok((true, held)));
        let failed = "in-submit verdict: render pass: failed, 1 of 64 rounds outside the band, at \
                      most 95ms short\n";
        assert!(matches!(verdict(failed, "render pass"), Ok((false, _))));
        let none = "in-submit verdict: dispatch: failed, the queue keeps no valid bits\n";
        assert!(matches!(verdict(none, "dispatch"), Ok((false, _))));
        // A line of the other work, of no verdict known, or none at all is no pass.
        assert!(verdict(failed, "dispatch").is_err());
        assert!(verdict("in-submit verdict: dispatch: passed\n", "dispatch").is_err());
        assert!(verdict("ok\n", "dispatch").is_err());
    }

    /// The tests the layout and the pipelines are read by, which no measurement names, exist, and
    /// each verdict is printed where the runner reads it: on standard output.
    #[test]
    fn the_tests_beside_the_measurements_own_exist() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let timestamps = read_file(&root.join("crates/rhi-vulkan/tests/device.rs")).unwrap();
        let works = IN_SUBMIT_TESTS.map(|(_, test)| test);
        for test in works.iter().chain(&BRACKET_TESTS) {
            assert!(timestamps.contains(&format!("fn {test}(")), "{test}");
        }
        assert_eq!(timestamps.matches(" println!(\"in-submit verdict: ").count(), 2);
        let Some((_, file, _)) = super::super::find("scene-500k").unwrap().run.ignored_test()
        else {
            panic!("scene-500k is an ignored test");
        };
        let field = read_file(&root.join(file)).unwrap();
        assert!(field.contains(&format!("fn {PIPELINES_TEST}(")));
        for name in [LAYOUT_VAR, CACHE_VAR, Layout::InSubmit.name(), Layout::Bracket.name()] {
            assert!(field.contains(&format!("\"{name}\"")), "{name}");
        }
    }

    #[test]
    fn a_reading_with_a_frame_that_read_no_time_is_found_and_so_is_no_count() {
        let figure = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let found = [
            figure("near.unlit.frames_timed", "60"),
            figure("near.unlit.frames_untimed", "0"),
            figure("far.unlit.frames_untimed", "2"),
        ];
        let counts = untimed(&found).unwrap();
        assert_eq!(counts, [("near.unlit".to_owned(), 0), ("far.unlit".to_owned(), 2)]);
        assert!(untimed(&found[..1]).is_err());
        assert!(untimed(&[figure("near.unlit.frames_untimed", "none")]).is_err());
    }

    #[test]
    fn a_layered_drivers_file_says_it_meets_no_criterion() {
        use vulkan::Driver::{KosmicKrisp, MoltenVk, System};

        for driver in [MoltenVk, KosmicKrisp] {
            let label = field_label(Backend::Vulkan(driver), "a GPU");
            assert_eq!(label, "a GPU; read against no criterion");
        }
        for backend in [Backend::Metal, Backend::Vulkan(System)] {
            assert_eq!(field_label(backend, "a GPU"), "a GPU");
        }
    }

    /// A canary not heard shows no validator was on, whatever the runs say.
    #[test]
    fn a_canary_not_heard_writes_no_file() {
        let mut deaf = record(None);
        deaf.failures.push("a canary: not heard".to_owned());
        let (left, result) = settled("deaf", &deaf);
        assert_eq!((left, result), (0, Err("no file is written: a canary: not heard".to_owned())));
    }
}
