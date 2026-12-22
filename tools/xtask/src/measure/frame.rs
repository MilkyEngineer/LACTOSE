//! Milestone 3's measurements of a frame (its plan, section 4), which run on native Metal as
//! under a Vulkan driver, and whose files are written only where the run may be relied on: no
//! figure of a refused run is left where a criterion would be read from it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{
    Backend, Devices, Header, Machine, Measurement, OnDevice, Options, Record, Sampler,
    TRIANGLE_DEADLINE, WINDOWED, Workspace, build_client, canary_binaries, client_adapter,
    default_workers, header, held, metal_canary, outcome_field, outcome_fields, outcome_figures,
    pass_workers, read_file, run_canaries, shell_line, shown_path, validated_notes, write,
};
use crate::client::{self, CLIENT, FixedRun, Judged};
use crate::condition::{self, Facts, Watch};
use crate::measure::ClientBackend;
use crate::vulkan;

/// Writes the files of a run where nothing is said against it, and otherwise none: its figures
/// go to standard error, and every reason is the error.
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
    Err(format!("no file is written: {}", against.join("; ")))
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
    let (mut written, mut failed) = (Vec::new(), Vec::new());
    for backend in options.backends(cfg!(target_os = "macos")) {
        let result = match backend {
            Backend::Metal => client.on_metal(),
            Backend::Vulkan(driver) => devices
                .get(workspace, options, driver)
                .and_then(|device| client.on_vulkan(driver, device)),
        };
        match result {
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
        let samples = watch.stop();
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
             the host's within the lit tolerance or the run fails"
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

    /// A canary not heard shows no validator was on, whatever the runs say.
    #[test]
    fn a_canary_not_heard_writes_no_file() {
        let mut deaf = record(None);
        deaf.failures.push("a canary: not heard".to_owned());
        let (left, result) = settled("deaf", &deaf);
        assert_eq!((left, result), (0, Err("no file is written: a canary: not heard".to_owned())));
    }
}
