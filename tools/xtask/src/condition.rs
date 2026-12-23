//! The machine a GPU's figure was taken on and the state it was in (milestone 3 plan, section 4,
//! "A GPU figure records the power and thermal state it was taken in"): what
//! `cargo xtask measure` reads of the memory, the GPU, the power and the heat before a run,
//! through it and after it, the header's rows of them, and [`trusted`], which refuses the file
//! of a run whose reading cannot be relied on.
//!
//! A fact of the machine that cannot be read is written `unread`, never guessed. A sample of its
//! state that cannot be read refuses the run: a text the parsers do not know is never taken for
//! no cap.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::measure::command_output;

/// The variable that names the maker's performance mode of a laptop, which only the maker's own
/// tool reads: the header says `unread` without it.
pub const MAKER_MODE_VAR: &str = "LACTOSE_MEASURE_MAKER_MODE";

/// A fact that was not read.
pub const UNREAD: &str = "unread";

/// How often a discrete GPU is sampled through a run.
const PERIOD: Duration = Duration::from_secs(5);

/// How far the wall clock may part from the steady one over a run. More is a machine that slept
/// through a part of it, or a clock set by hand or by its time server, and either refuses.
const PARTED: Duration = Duration::from_secs(2);

/// The fields `nvidia-smi` is asked for, in [`NvidiaGpu`]'s order.
const NVIDIA_FIELDS: &str = "name,driver_version,memory.total,power.default_limit,power.limit,\
                             power.max_limit,power.draw,clocks.gr,clocks.mem,pstate,\
                             temperature.gpu,clocks_event_reasons.active";

/// The reasons an NVIDIA GPU's clocks are held that are caps of its power or its heat, by their
/// bits in `clocks_event_reasons.active` (`nvml.h`, `nvmlClocksEventReason*`).
const NVIDIA_CAPS: [(u64, &str); 5] = [
    (0x04, "software power cap"),
    (0x08, "hardware slowdown"),
    (0x20, "software thermal slowdown"),
    (0x40, "hardware thermal slowdown"),
    (0x80, "hardware power brake"),
];

/// The other reasons: idle, the clocks an application or the display set, and sync boost.
const NVIDIA_OTHER: u64 = 0x01 | 0x02 | 0x10 | 0x100;

/// What the machine draws its power from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The mains.
    Mains,
    /// A battery.
    Battery,
}

/// The machine's state at one moment. Each part is what was read, or why it was not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    /// When it was taken: `before`, `after`, or the seconds into the run.
    pub at: String,
    /// The power source.
    pub source: Result<Source, String>,
    /// Each cap of power or heat that is active, as the machine names it with its value.
    pub caps: Result<Vec<String>, String>,
    /// What the header says of the sample beside those two.
    pub says: Vec<String>,
}

/// The layout a frame's GPU time is read in (decision 5.17 of the milestone 3 plan).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Metal's own interval of the frame's submits.
    Interval,
    /// Two timestamps inside the frame's submit.
    InSubmit,
    /// Two timestamps in submits of their own on either side of it.
    Bracket,
}

impl Layout {
    /// The layout as the header, the figures and the test's variable name it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Interval => "Metal's interval",
            Self::InSubmit => "in-submit",
            Self::Bracket => "bracket",
        }
    }
}

/// What a run's reading rests on.
#[derive(Clone, Debug)]
pub struct Evidence<'a> {
    /// The machine's samples, in order, the first from before the run.
    pub samples: &'a [Sample],
    /// How far the wall clock parted from the steady one over the run ([`Watched::parted`]).
    pub parted: Duration,
    /// The frames that read no time, by scenario: on Metal those another submit's interval
    /// overlapped, under Vulkan those whose timestamps the queue did not keep.
    pub untimed: &'a [(String, u64)],
    /// Why the timestamp tests of the layout read in did not hold under the driver in this
    /// run, each a clause; empty where they held, and on Metal, which reads no timestamp.
    pub layout_failures: &'a [String],
}

/// Whether a file may be written of a run that rests on `evidence`: `Ok`, or every reason it may
/// not. A cap active at the first sample and unchanged since is no reason, a low-power mode among
/// them, and the header states it; one whose value moved is a cap the first sample did not show.
///
/// # Errors
///
/// A sample is missing or unreadable, or shows the battery; a sample after the first shows a cap
/// the first did not; the machine slept or its clock was set; a frame read no time; a timestamp
/// test did not hold.
pub fn trusted(evidence: &Evidence<'_>) -> Result<(), Vec<String>> {
    let mut reasons = Vec::new();
    let Some((first, later)) = evidence.samples.split_first() else {
        return Err(vec!["no sample of the machine's state was taken".to_owned()]);
    };
    if later.is_empty() {
        reasons.push("the machine's state was not sampled after the run".to_owned());
    }
    for sample in evidence.samples {
        match &sample.source {
            Ok(Source::Mains) => {}
            Ok(Source::Battery) => reasons.push(format!("{}: on battery", sample.at)),
            Err(why) => reasons.push(format!("{}: the power source: {why}", sample.at)),
        }
        if let Err(why) = &sample.caps {
            reasons.push(format!("{}: the power and thermal state: {why}", sample.at));
        }
    }
    if let Ok(at_start) = &first.caps {
        for sample in later {
            for cap in sample.caps.iter().flatten().filter(|cap| !at_start.contains(cap)) {
                reasons.push(format!("{}: {cap}, which was not active at the start", sample.at));
            }
        }
    }
    if evidence.parted > PARTED {
        reasons.push(format!(
            "the wall clock and the steady one parted by {:.1} s over the run: the machine slept, \
             or its clock was set",
            evidence.parted.as_secs_f64()
        ));
    }
    for (scenario, frames) in evidence.untimed.iter().filter(|(_, frames)| *frames > 0) {
        reasons.push(format!(
            "{scenario}: {frames} frame(s) read no time, another submit's interval overlapping \
             or no timestamp kept"
        ));
    }
    reasons.extend(evidence.layout_failures.iter().cloned());
    if reasons.is_empty() { Ok(()) } else { Err(reasons) }
}

/// The header's rows of `samples`: every sample's state where they differ, once where they do
/// not.
#[must_use]
pub fn rows(samples: &[Sample]) -> Vec<(String, String)> {
    let source = |sample: &Sample| match &sample.source {
        Ok(Source::Mains) => "mains".to_owned(),
        Ok(Source::Battery) => "battery".to_owned(),
        Err(why) => format!("{UNREAD}: {why}"),
    };
    let caps = |sample: &Sample| match &sample.caps {
        Ok(caps) if caps.is_empty() => "none".to_owned(),
        Ok(caps) => caps.join(", "),
        Err(why) => format!("{UNREAD}: {why}"),
    };
    let told = |text: &dyn Fn(&Sample) -> String| {
        let texts: Vec<String> = samples.iter().map(text).collect();
        match texts.first() {
            None => UNREAD.to_owned(),
            Some(first) if texts.iter().all(|text| text == first) => {
                format!("{first}, at each of {} samples", texts.len())
            }
            Some(_) => {
                let each = samples.iter().zip(&texts);
                each.map(|(s, text)| format!("{}: {text}", s.at)).collect::<Vec<_>>().join("; ")
            }
        }
    };
    let mut rows = vec![
        ("Power source".to_owned(), told(&source)),
        ("Power and thermal caps".to_owned(), told(&caps)),
    ];
    if samples.iter().any(|sample| !sample.says.is_empty()) {
        rows.push(("Power and thermal state".to_owned(), told(&|sample| sample.says.join(", "))));
    }
    rows
}

// ---- The machine ----

/// The machine's facts a GPU figure is read beside, each [`UNREAD`] where it could not be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// The machine's memory in bytes.
    pub memory: Option<u64>,
    /// An Apple GPU's core count.
    pub gpu_cores: Option<u32>,
    /// The discrete GPU as its driver's tool reports it.
    pub discrete: Option<NvidiaGpu>,
    /// The rows of a machine that is no Mac, by name.
    pub other: Vec<(String, String)>,
}

impl Facts {
    /// The facts of this machine.
    #[must_use]
    pub fn read() -> Self {
        let run = |program: &str, args: &[&str]| command_output(program, args);
        if cfg!(target_os = "macos") {
            return Self {
                memory: run("sysctl", &["-n", "hw.memsize"]).and_then(|text| text.parse().ok()),
                gpu_cores: run("ioreg", &["-rc", "AGXAccelerator", "-d", "1"])
                    .and_then(|text| gpu_core_count(&text)),
                discrete: None,
                other: Vec::new(),
            };
        }
        let shell = |script: &str| {
            let args = ["-NoProfile", "-NonInteractive", "-Command", script];
            cfg!(windows).then(|| run("powershell", &args)).flatten().filter(|t| !t.is_empty())
        };
        let or_unread = |text: Option<String>| text.unwrap_or_else(|| UNREAD.to_owned());
        let maker = std::env::var(MAKER_MODE_VAR).ok().filter(|mode| !mode.is_empty());
        let discrete = nvidia_smi().ok();
        let version = discrete.as_ref().map(|gpu| gpu.driver.clone());
        Self {
            memory: if cfg!(target_os = "linux") {
                std::fs::read_to_string("/proc/meminfo").ok().and_then(|text| meminfo_total(&text))
            } else {
                shell("(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory")
                    .and_then(|text| text.parse().ok())
            },
            gpu_cores: None,
            discrete,
            other: vec![
                ("GPU's driver version".to_owned(), or_unread(version)),
                ("Maker's performance mode".to_owned(), or_unread(maker)),
                (
                    "Panel driven by".to_owned(),
                    or_unread(shell(
                        "(Get-CimInstance Win32_VideoController | Where-Object \
                         { $_.CurrentHorizontalResolution }).Name -join ', '",
                    )),
                ),
            ],
        }
    }

    /// The header's rows of the facts.
    #[must_use]
    pub fn rows(&self) -> Vec<(String, String)> {
        let unread = || UNREAD.to_owned();
        let mac = cfg!(target_os = "macos");
        let mut rows = vec![
            ("Machine's memory".to_owned(), self.memory.map_or_else(unread, gib)),
            (
                "GPU's dedicated memory".to_owned(),
                match &self.discrete {
                    Some(gpu) => format!("{} MiB", gpu.memory_mib),
                    None if mac => "none, unified".to_owned(),
                    None => unread(),
                },
            ),
        ];
        if mac {
            let cores = self.gpu_cores.map_or_else(unread, |cores| cores.to_string());
            rows.push(("GPU's cores".to_owned(), cores));
        }
        if let Some(gpu) = &self.discrete {
            rows.push((
                "GPU's power limits".to_owned(),
                format!(
                    "{} W by default, {} W current, {} W at most",
                    gpu.default_limit, gpu.limit, gpu.max_limit
                ),
            ));
        }
        rows.extend(self.other.iter().cloned());
        rows
    }

    /// What a criterion's file says of the machine in its first line: an M1's core count and
    /// memory, or that a discrete GPU is a stand-in for the class the criterion names, with the
    /// part and its power limit (decision 5.3 of the milestone 3 plan).
    #[must_use]
    pub fn label(&self) -> String {
        if cfg!(target_os = "macos") {
            return format!(
                "a GPU of {} cores and {} of memory",
                self.gpu_cores.map_or_else(|| UNREAD.to_owned(), |cores| cores.to_string()),
                self.memory.map_or_else(|| UNREAD.to_owned(), gib)
            );
        }
        match &self.discrete {
            Some(gpu) => format!(
                "a stand-in for an RTX 3060-class GPU: {} at a power limit of {} W",
                gpu.name, gpu.limit
            ),
            None => format!("a stand-in for an RTX 3060-class GPU, its part and limit {UNREAD}"),
        }
    }
}

fn gib(bytes: u64) -> String {
    let gib = bytes as f64 / f64::from(1_u32 << 30);
    if gib.fract() == 0.0 { format!("{gib:.0} GiB") } else { format!("{gib:.2} GiB") }
}

/// `gpu-core-count` in `ioreg -rc AGXAccelerator`'s output.
fn gpu_core_count(ioreg: &str) -> Option<u32> {
    let line = ioreg.lines().find(|line| line.contains("\"gpu-core-count\""))?;
    line.rsplit_once('=')?.1.trim().parse().ok()
}

/// `MemTotal` of `/proc/meminfo`, in bytes.
fn meminfo_total(text: &str) -> Option<u64> {
    let line = text.lines().find_map(|line| line.strip_prefix("MemTotal:"))?;
    Some(line.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()? * 1024)
}

// ---- The samples ----

/// The machine's state now, for the sample `at`.
#[must_use]
pub fn sample(at: &str) -> Sample {
    let read = |program: &str, args: &[&str]| {
        command_output(program, args).ok_or_else(|| format!("`{program}` could not be run"))
    };
    if cfg!(target_os = "macos") {
        let cores = thread::available_parallelism().map_or(0, |n| n.get() as u64);
        let caps = read("pmset", &["-g", "therm"]).and_then(|text| thermal_caps(&text, cores));
        let low = read("pmset", &["-g"]).and_then(|text| low_power_mode(&text));
        return mac_sample(at, read("pmset", &["-g", "batt"]), caps, low);
    }
    if cfg!(windows) {
        let shell =
            |script| read("powershell", &["-NoProfile", "-NonInteractive", "-Command", script]);
        return discrete_sample(
            at,
            shell(
                "Add-Type -AssemblyName System.Windows.Forms; \
                 [System.Windows.Forms.SystemInformation]::PowerStatus.PowerLineStatus",
            ),
            shell(
                "(Get-ItemProperty 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\Power\\User\\\
                 PowerSchemes').ActiveOverlayAcPowerScheme",
            ),
            nvidia_smi(),
        );
    }
    let why = "this system's is not read".to_owned();
    Sample { at: at.to_owned(), source: Err(why.clone()), caps: Err(why), says: Vec::new() }
}

/// A Mac's sample, from `pmset -g batt`'s text, the caps of `pmset -g therm` and the low-power
/// mode, which is a cap of its power.
fn mac_sample(
    at: &str,
    battery: Result<String, String>,
    caps: Result<Vec<String>, String>,
    low: Result<bool, String>,
) -> Sample {
    let caps = match (caps, &low) {
        (Ok(mut caps), Ok(low)) => {
            if *low {
                caps.push("low-power mode".to_owned());
            }
            Ok(caps)
        }
        (Err(why), _) => Err(why),
        (_, Err(why)) => Err(why.clone()),
    };
    let says = low.iter().map(|on| format!("low-power mode {}", if *on { "on" } else { "off" }));
    Sample {
        at: at.to_owned(),
        source: battery.and_then(|text| mac_source(&text)),
        caps,
        says: says.collect(),
    }
}

/// The sample of a machine with an NVIDIA GPU, from Windows' `PowerLineStatus` and the identity
/// of its power mode's overlay, and the GPU's own report.
fn discrete_sample(
    at: &str,
    line: Result<String, String>,
    overlay: Result<String, String>,
    gpu: Result<NvidiaGpu, String>,
) -> Sample {
    let mut says = Vec::new();
    says.push(format!(
        "Windows power mode {}",
        overlay.map_or_else(|why| format!("{UNREAD}: {why}"), |overlay| power_mode(&overlay))
    ));
    if let Ok(gpu) = &gpu {
        says.push(gpu.state());
    }
    Sample {
        at: at.to_owned(),
        source: line.and_then(|text| match text.trim() {
            "Online" => Ok(Source::Mains),
            "Offline" => Ok(Source::Battery),
            other => Err(format!("Windows says `{other}`")),
        }),
        caps: gpu.and_then(|gpu| gpu.caps()),
        says,
    }
}

/// The power source `pmset -g batt` names in its first line.
fn mac_source(text: &str) -> Result<Source, String> {
    match text.lines().next().unwrap_or_default().trim() {
        "Now drawing from 'AC Power'" => Ok(Source::Mains),
        "Now drawing from 'Battery Power'" => Ok(Source::Battery),
        other => Err(format!("`pmset -g batt` says `{other}`")),
    }
}

/// The active caps `pmset -g therm` prints on a machine of `cores` logical cores: a warning
/// level above zero, a scheduler or speed limit under 100, or fewer CPUs than it has. A line
/// this does not know, or a text without all three of its parts, is an error.
fn thermal_caps(text: &str, cores: u64) -> Result<Vec<String>, String> {
    let mut caps = Vec::new();
    let mut told = [false; 3];
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let unknown = || format!("`pmset -g therm` says `{line}`, which is not known");
        let part = match line {
            "Note: No thermal warning level has been recorded" => 0,
            "Note: No performance warning level has been recorded" => 1,
            "Note: No CPU power status has been recorded" => 2,
            _ if line.ends_with("CPU Power notify") => 2,
            _ => {
                let (name, value) = line.split_once('=').ok_or_else(unknown)?;
                let value: u64 = value.trim().parse().map_err(|_| unknown())?;
                let name = name.trim();
                // A level follows the time it was read at, on the same line.
                let ends = |level: &str| name.ends_with(level).then(|| level.to_owned());
                let (part, name, capped) = if let Some(name) = ends("Thermal Warning Level") {
                    (0, name, value > 0)
                } else if let Some(name) = ends("Performance Warning Level") {
                    (1, name, value > 0)
                } else {
                    let capped = match name {
                        "CPU_Scheduler_Limit" | "CPU_Speed_Limit" => value < 100,
                        "CPU_Available_CPUs" => value < cores,
                        _ => return Err(unknown()),
                    };
                    (2, name.to_owned(), capped)
                };
                if capped {
                    caps.push(format!("{name} = {value}"));
                }
                part
            }
        };
        told[part] = true;
    }
    if told.contains(&false) {
        return Err(format!("`pmset -g therm` says too little: `{}`", text.trim()));
    }
    Ok(caps)
}

/// Whether `pmset -g`'s settings in use hold the low-power mode on.
fn low_power_mode(text: &str) -> Result<bool, String> {
    let mut values = text.lines().filter_map(|line| line.trim().strip_prefix("lowpowermode"));
    match values.next().map(str::trim) {
        Some("0") => Ok(false),
        Some("1") => Ok(true),
        Some(other) => Err(format!("`pmset -g` says `lowpowermode {other}`")),
        None => Err("`pmset -g` names no `lowpowermode`".to_owned()),
    }
}

/// The Windows power mode of the overlay `guid`: the balanced one is all zeros, or unset.
fn power_mode(guid: &str) -> String {
    let guid = guid.trim().to_lowercase();
    match guid.as_str() {
        "" | "00000000-0000-0000-0000-000000000000" => "balanced".to_owned(),
        "ded574b5-45a0-4f42-8737-46345c09c238" => "best performance".to_owned(),
        "961cc777-2547-4f9d-8174-7d86181b8a7a" => "best power efficiency".to_owned(),
        _ => format!("of the overlay {guid}"),
    }
}

/// An NVIDIA GPU as `nvidia-smi` reports it, each figure as printed: watts, MHz, MiB and
/// degrees Celsius.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NvidiaGpu {
    name: String,
    driver: String,
    memory_mib: String,
    default_limit: String,
    limit: String,
    max_limit: String,
    draw: String,
    graphics_clock: String,
    memory_clock: String,
    performance_state: String,
    temperature: String,
    reasons: String,
}

impl NvidiaGpu {
    /// The one GPU `nvidia-smi` lists in `text`, [`NVIDIA_FIELDS`] as unitless CSV. A field it
    /// does not support is printed in brackets and is [`UNREAD`].
    fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
        let (Some(line), None) = (lines.next(), lines.next()) else {
            return Err(format!("`nvidia-smi` lists other than one GPU: `{}`", text.trim()));
        };
        let fields: Vec<String> = line
            .split(',')
            .map(str::trim)
            .map(|field| if field.starts_with('[') { UNREAD } else { field }.to_owned())
            .collect();
        let fields: [String; 12] = fields
            .try_into()
            .map_err(|_| format!("`nvidia-smi` says `{line}`, which is not its twelve fields"))?;
        let [
            name,
            driver,
            memory_mib,
            default_limit,
            limit,
            max_limit,
            draw,
            graphics_clock,
            memory_clock,
            performance_state,
            temperature,
            reasons,
        ] = fields;
        Ok(Self {
            name,
            driver,
            memory_mib,
            default_limit,
            limit,
            max_limit,
            draw,
            graphics_clock,
            memory_clock,
            performance_state,
            temperature,
            reasons,
        })
    }

    /// The bits of the reasons its clocks are held.
    fn bits(&self) -> Result<u64, String> {
        self.reasons
            .strip_prefix("0x")
            .and_then(|hex| u64::from_str_radix(hex, 16).ok())
            .ok_or_else(|| format!("`nvidia-smi` gives the clocks' reasons as `{}`", self.reasons))
    }

    /// The caps of its power or heat that hold its clocks, or why they are not known: a reason
    /// outside those `nvml.h` names is an error. The power cap is named with the limit it holds
    /// the GPU to, so that a limit that moves under it is another cap to [`trusted`].
    fn caps(&self) -> Result<Vec<String>, String> {
        let bits = self.bits()?;
        let known = NVIDIA_CAPS.iter().fold(NVIDIA_OTHER, |known, (bit, _)| known | bit);
        if bits & !known != 0 {
            return Err(format!("`nvidia-smi` gives a reason not known: `{}`", self.reasons));
        }
        let active = NVIDIA_CAPS.iter().filter(|(bit, _)| bits & bit != 0);
        Ok(active
            .map(|(bit, name)| match bit {
                0x04 => format!("{name} at {} W", self.limit),
                _ => (*name).to_owned(),
            })
            .collect())
    }

    /// Its state for the header. A draw read while the GPU is idle is the query waking it, and
    /// is left out.
    fn state(&self) -> String {
        let idle = self.bits().is_ok_and(|bits| bits & 0x01 != 0);
        let draw = if idle { String::new() } else { format!("{} W, ", self.draw) };
        format!(
            "{draw}limit {} W, {} MHz graphics, {} MHz memory, {}, {} C",
            self.limit,
            self.graphics_clock,
            self.memory_clock,
            self.performance_state,
            self.temperature
        )
    }
}

fn nvidia_smi() -> Result<NvidiaGpu, String> {
    let query = format!("--query-gpu={NVIDIA_FIELDS}");
    command_output("nvidia-smi", &[&query, "--format=csv,noheader,nounits"])
        .ok_or_else(|| "`nvidia-smi` could not be run".to_owned())
        .and_then(|text| NvidiaGpu::parse(&text))
}

/// The machine's samples around one run: one before, one each [`PERIOD`] through it where the
/// GPU is discrete, and one after. A Mac is not sampled through the run: its GPU shares the
/// machine with the sampler.
pub struct Watch {
    /// The start by both clocks. `Instant` leaves out the time a Mac sleeps, so a run's own
    /// timings show nothing of a sleep and only the wall clock does. Where a system's `Instant`
    /// counts a sleep, the two show a clock that was set and nothing else.
    started: (SystemTime, Instant),
    before: Sample,
    through: Option<(thread::JoinHandle<Vec<Sample>>, Arc<AtomicBool>)>,
}

/// What a [`Watch`] saw of its run.
#[derive(Debug)]
pub struct Watched {
    /// Every sample in order, from before the run to after it.
    pub samples: Vec<Sample>,
    /// How far the wall clock parted from the steady one over the run, either way.
    pub parted: Duration,
}

/// How far a wall clock that went from `from` to `to` parted from the `steady` time between them,
/// either way: one set back may end before it began.
fn parted(from: SystemTime, to: SystemTime, steady: Duration) -> Duration {
    to.duration_since(from + steady).unwrap_or_else(|before| before.duration())
}

impl Watch {
    /// The first sample taken, and the sampling through the run started.
    #[must_use]
    pub fn start() -> Self {
        let started = (SystemTime::now(), Instant::now());
        let before = sample("before");
        let through = (!cfg!(target_os = "macos")).then(|| {
            let stop = Arc::new(AtomicBool::new(false));
            let stopped = Arc::clone(&stop);
            let thread = thread::spawn(move || {
                let started = Instant::now();
                let mut samples = Vec::new();
                loop {
                    thread::park_timeout(PERIOD);
                    if stopped.load(Ordering::Acquire) {
                        return samples;
                    }
                    samples.push(sample(&format!("{} s", started.elapsed().as_secs())));
                }
            });
            (thread, stop)
        });
        Self { started, before, through }
    }

    /// What was seen of the run, its last sample taken now.
    #[must_use]
    pub fn stop(self) -> Watched {
        self.ended(|| sample("after"))
    }

    /// [`stop`](Self::stop), the last sample `after`'s, taken once the sampler has ended.
    fn ended(self, after: impl FnOnce() -> Sample) -> Watched {
        let mut samples = vec![self.before];
        if let Some((thread, stop)) = self.through {
            stop.store(true, Ordering::Release);
            thread.thread().unpark();
            match thread.join() {
                Ok(through) => samples.extend(through),
                Err(_) => samples.push(Sample {
                    at: "through".to_owned(),
                    source: Err("the sampler ended early".to_owned()),
                    caps: Err("the sampler ended early".to_owned()),
                    says: Vec::new(),
                }),
            }
        }
        samples.push(after());
        let (wall, steady) = self.started;
        Watched { samples, parted: parted(wall, SystemTime::now(), steady.elapsed()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `pmset -g therm` on this machine with no cap.
    const CALM: &str = "Note: No thermal warning level has been recorded\n\
                        Note: No performance warning level has been recorded\n\
                        Note: No CPU power status has been recorded\n";
    const MAINS: &str = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged; \
                         0:00 remaining present: true";
    const BATTERY: &str = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t80%; \
                           discharging; 5:00 remaining present: true";
    const SETTINGS: &str = "System-wide power settings:\nCurrently in use:\n standby              1\n \
                            lowpowermode         0\n womp                 1\n";
    /// `nvidia-smi`'s answer of an invented GPU, under load and under its power cap.
    const LOADED: &str = "NVIDIA GeForce RTX 0000 Laptop GPU, 600.00, 8188, 80.00, 85.00, 105.00, \
                          84.10, 2100, 8001, P0, 71, 0x0000000000000004\n";

    fn mac(at: &str, therm: &str) -> Sample {
        let low = low_power_mode(SETTINGS);
        mac_sample(at, Ok(MAINS.to_owned()), thermal_caps(therm, 8), low)
    }

    fn judged(samples: &[Sample]) -> Result<(), Vec<String>> {
        trusted(&Evidence { samples, ..CALM_RUN })
    }

    /// The evidence of a run nothing is said against, but for its samples.
    const CALM_RUN: Evidence<'static> =
        Evidence { samples: &[], parted: Duration::ZERO, untimed: &[], layout_failures: &[] };

    /// A sample of the machine of [`LOADED`]'s GPU on the mains, its limit `limit` and its
    /// clocks held for `reasons`.
    fn laptop(at: &str, limit: &str, reasons: u64) -> Sample {
        let reasons = format!("{reasons:#018x}");
        let text = LOADED.replace("85.00", limit).replace("0x0000000000000004", &reasons);
        let online = Ok("Online".to_owned());
        discrete_sample(at, online, Ok(String::new()), NvidiaGpu::parse(&text))
    }

    #[test]
    fn the_thermal_state_reads_as_no_cap_alone_where_pmset_records_none() {
        assert_eq!(thermal_caps(CALM, 8), Ok(Vec::new()));
        let level = CALM.replace(
            "Note: No thermal warning level has been recorded",
            "2026-12-22 22:00:00 +0100 Thermal Warning Level = 5",
        );
        assert_eq!(thermal_caps(&level, 8), Ok(vec!["Thermal Warning Level = 5".to_owned()]));
        assert_eq!(thermal_caps(&level.replace("= 5", "= 0"), 8), Ok(Vec::new()));
        let limits = |scheduler, cpus, speed| {
            CALM.replace(
                "Note: No CPU power status has been recorded",
                &format!(
                    "2026-12-22 22:00:00 +0100 CPU Power notify\n\tCPU_Scheduler_Limit \t= \
                     {scheduler}\n\tCPU_Available_CPUs \t= {cpus}\n\tCPU_Speed_Limit \t= {speed}"
                ),
            )
        };
        assert_eq!(thermal_caps(&limits(100, 8, 100), 8), Ok(Vec::new()));
        assert_eq!(
            thermal_caps(&limits(90, 6, 70), 8),
            Ok(["CPU_Scheduler_Limit = 90", "CPU_Available_CPUs = 6", "CPU_Speed_Limit = 70"]
                .map(str::to_owned)
                .to_vec())
        );
        // An unknown line, an unknown value, a missing part and an empty text are no answer.
        let odd = format!("{CALM}Note: Something new has been recorded\n");
        assert!(thermal_caps(&odd, 8).is_err_and(|why| why.contains("Something new")));
        assert!(thermal_caps(&level.replace("= 5", "= hot"), 8).is_err());
        assert!(thermal_caps(&format!("{CALM}GPU_Speed_Limit = 50"), 8).is_err());
        assert!(thermal_caps("Note: No thermal warning level has been recorded", 8).is_err());
        assert!(thermal_caps("", 8).is_err());
    }

    #[test]
    fn the_power_source_and_the_low_power_mode_are_read_or_an_error() {
        assert_eq!(mac_source(MAINS), Ok(Source::Mains));
        assert_eq!(mac_source(BATTERY), Ok(Source::Battery));
        assert!(mac_source("Now drawing from 'UPS Power'").is_err());
        assert!(mac_source("").is_err());
        assert_eq!(low_power_mode(SETTINGS), Ok(false));
        let on = SETTINGS.replace("lowpowermode         0", "lowpowermode         1");
        assert_eq!(low_power_mode(&on), Ok(true));
        assert!(low_power_mode(&SETTINGS.replace("lowpowermode", "powermode")).is_err());
        assert!(low_power_mode(&on.replace("lowpowermode         1", "lowpowermode 2")).is_err());
        assert!(low_power_mode("").is_err());
        let low = mac_sample("before", Ok(MAINS.into()), thermal_caps(CALM, 8), Ok(true));
        assert_eq!(low.caps, Ok(vec!["low-power mode".to_owned()]));
        for (line, source) in [("Online", Ok(Source::Mains)), ("Offline\r\n", Ok(Source::Battery))]
        {
            let gpu = NvidiaGpu::parse(LOADED);
            let read = discrete_sample("before", Ok(line.to_owned()), Ok(String::new()), gpu);
            assert_eq!(read.source, source, "{line}");
        }
        let gpu = NvidiaGpu::parse(LOADED);
        let odd = discrete_sample("before", Ok("Unknown".into()), Ok(String::new()), gpu);
        assert!(odd.source.is_err());
    }

    #[test]
    fn a_discrete_gpu_s_report_gives_its_limits_its_state_and_its_caps() {
        let gpu = NvidiaGpu::parse(LOADED).unwrap();
        assert_eq!(gpu.caps(), Ok(vec!["software power cap at 85.00 W".to_owned()]));
        assert_eq!(
            gpu.state(),
            "84.10 W, limit 85.00 W, 2100 MHz graphics, 8001 MHz memory, P0, 71 C"
        );
        let with = |reasons: &str| NvidiaGpu { reasons: reasons.to_owned(), ..gpu.clone() };
        // At idle the draw is the query's own.
        assert_eq!(with("0x0000000000000001").caps(), Ok(Vec::new()));
        assert!(with("0x0000000000000001").state().starts_with("limit 85.00 W, 2100 MHz"));
        assert_eq!(with("0x0000000000000068").caps().unwrap().len(), 3);
        // A reason not known, one not given and another shape of answer are errors.
        assert!(with("0x0000000000000200").caps().is_err());
        assert!(
            NvidiaGpu::parse(&LOADED.replace("0x0000000000000004", "[N/A]"))
                .unwrap()
                .caps()
                .is_err()
        );
        assert!(NvidiaGpu::parse("").is_err());
        assert!(NvidiaGpu::parse("NVIDIA-SMI has failed").is_err());
        assert!(NvidiaGpu::parse(&format!("{LOADED}{LOADED}")).is_err());
        assert_eq!(power_mode("{odd}"), "of the overlay {odd}");
        assert_eq!(power_mode("00000000-0000-0000-0000-000000000000\r\n"), "balanced");
    }

    #[test]
    fn a_reading_is_refused_for_each_reason_and_every_one_is_given() {
        let calm = [mac("before", CALM), mac("after", CALM)];
        assert_eq!(judged(&calm), Ok(()));
        let hot = CALM.replace(
            "Note: No CPU power status has been recorded",
            "CPU Power notify\nCPU_Speed_Limit = 70",
        );
        // A cap that came during the run; one there at the start and unchanged; one that moved.
        let refused = judged(&[mac("before", CALM), mac("after", &hot)]).unwrap_err();
        assert_eq!(refused, ["after: CPU_Speed_Limit = 70, which was not active at the start"]);
        assert_eq!(judged(&[mac("before", &hot), mac("after", &hot)]), Ok(()));
        let hotter = hot.replace("= 70", "= 50");
        assert_eq!(judged(&[mac("before", &hot), mac("after", &hotter)]).unwrap_err().len(), 1);
        // In the middle alone.
        let through = [mac("before", CALM), mac("5 s", &hot), mac("after", CALM)];
        assert!(judged(&through).unwrap_err()[0].starts_with("5 s: CPU_Speed_Limit"));
        // The battery, at either end.
        let on_battery = |at| Sample { source: mac_source(BATTERY), ..mac(at, CALM) };
        assert_eq!(
            judged(&[on_battery("before"), calm[1].clone()]),
            Err(vec!["before: on battery".to_owned()])
        );
        assert!(judged(&[calm[0].clone(), on_battery("after")]).is_err());
        // A text not known, at the start too, where a cap would not refuse.
        assert!(judged(&[mac("before", "?"), calm[1].clone()]).is_err());
        assert!(judged(&[calm[0].clone(), mac("after", "")]).is_err());
        // Too few samples.
        assert!(judged(&[]).is_err());
        assert!(judged(&calm[..1]).is_err());
        // A frame with no time, and a layout whose test failed.
        let untimed = [("far".to_owned(), 0), ("near".to_owned(), 1)];
        let failures = ["the bracket's render pass test failed".to_owned()];
        let evidence = Evidence { samples: &calm, untimed: &untimed, ..CALM_RUN };
        let refused = trusted(&evidence).unwrap_err();
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(refused[0].starts_with("near: 1 frame(s) read no time"));
        let evidence = Evidence { samples: &calm, layout_failures: &failures, ..CALM_RUN };
        assert_eq!(trusted(&evidence).unwrap_err(), failures);
        let all = Evidence {
            samples: &[on_battery("before"), mac("after", &hot)],
            parted: Duration::from_secs(60),
            untimed: &untimed,
            layout_failures: &failures,
        };
        assert_eq!(trusted(&all).unwrap_err().len(), 5);
    }

    #[test]
    fn a_low_power_mode_on_from_the_start_is_stated_and_one_that_came_on_refuses() {
        let set = |at: &str, on| mac_sample(at, Ok(MAINS.into()), thermal_caps(CALM, 8), Ok(on));
        let from_the_start = [set("before", true), set("after", true)];
        assert_eq!(judged(&from_the_start), Ok(()));
        let stated = rows(&from_the_start);
        assert_eq!(stated[1].1, "low-power mode, at each of 2 samples");
        assert_eq!(stated[2].1, "low-power mode on, at each of 2 samples");
        assert_eq!(
            judged(&[set("before", false), set("after", true)]).unwrap_err(),
            ["after: low-power mode, which was not active at the start"]
        );
    }

    /// A discrete GPU's samples through a run: a cap that came, a limit that moved under the
    /// cap, one that moved with none, and a sample `nvidia-smi` did not give.
    #[test]
    fn a_discrete_gpu_s_samples_refuse_a_cap_that_came_and_a_limit_that_moved_under_one() {
        let (idle, power, slowdown) = (0x01, 0x04, 0x08);
        let calm = [laptop("before", "85.00", idle), laptop("5 s", "85.00", 0)];
        assert_eq!(judged(&calm), Ok(()));
        let held = ["before", "5 s", "after"].map(|at| laptop(at, "85.00", power));
        assert_eq!(judged(&held), Ok(()));
        assert_eq!(rows(&held)[1].1, "software power cap at 85.00 W, at each of 3 samples");

        let came = [calm[0].clone(), laptop("5 s", "85.00", slowdown), laptop("after", "85.00", 0)];
        assert_eq!(
            judged(&came).unwrap_err(),
            ["5 s: hardware slowdown, which was not active at the start"]
        );
        let fell = [held[0].clone(), laptop("5 s", "40.00", power), held[2].clone()];
        assert_eq!(
            judged(&fell).unwrap_err(),
            ["5 s: software power cap at 40.00 W, which was not active at the start"]
        );
        // With no cap active the limit holds nothing, and each sample's is stated.
        let moved = [laptop("before", "85.00", 0), laptop("after", "40.00", 0)];
        assert_eq!(judged(&moved), Ok(()));
        let stated = &rows(&moved)[2].1;
        assert!(stated.contains("before: Windows power mode balanced, 84.10 W, limit 85.00 W"));
        assert!(stated.contains("after: Windows power mode balanced, 84.10 W, limit 40.00 W"));

        let silent = |at: &str| {
            let failed = Err("`nvidia-smi` could not be run".to_owned());
            discrete_sample(at, Ok("Online".to_owned()), Ok(String::new()), failed)
        };
        assert_eq!(judged(&[calm[0].clone(), silent("after")]).unwrap_err().len(), 1);
        assert_eq!(judged(&[silent("before"), calm[1].clone()]).unwrap_err().len(), 1);
    }

    /// A machine that slept, and a clock set forward or back, refuse; a run's own seconds and a
    /// time server's slew do not.
    #[test]
    fn a_run_the_two_clocks_part_over_is_refused() {
        let (minute, from) = (Duration::from_secs(60), SystemTime::UNIX_EPOCH + PERIOD * 100);
        assert_eq!(parted(from, from + minute, minute), Duration::ZERO);
        assert_eq!(parted(from, from + minute * 3, minute), minute * 2);
        assert_eq!(parted(from, from - minute, minute), minute * 2);

        let calm = [mac("before", CALM), mac("after", CALM)];
        let after = |parted| trusted(&Evidence { samples: &calm, parted, ..CALM_RUN });
        assert_eq!(after(Duration::from_millis(1900)), Ok(()));
        let refused = after(Duration::from_millis(2100)).unwrap_err();
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(refused[0].contains("parted by 2.1 s over the run"), "{refused:?}");
    }

    /// The watch gives its own clocks' parting, and a sampler that ended early is a sample that
    /// could not be read. The last sample is told: a process spawned here would hold a copy of
    /// the locks `heavy`'s tests drop beside this one.
    #[test]
    fn a_sampler_that_ended_early_and_a_sleep_reach_what_the_watch_gives() {
        let began = SystemTime::now() - Duration::from_secs(3600);
        let sampler = thread::spawn(|| -> Vec<Sample> { panic!("the test's own") });
        let watched = Watch {
            started: (began, Instant::now()),
            before: mac("before", CALM),
            through: Some((sampler, Arc::new(AtomicBool::new(false)))),
        }
        .ended(|| mac("after", CALM));
        assert!(watched.parted > PARTED, "{:?}", watched.parted);
        let at: Vec<&str> = watched.samples.iter().map(|sample| sample.at.as_str()).collect();
        assert_eq!(at, ["before", "through", "after"]);
        let refused = judged(&watched.samples).unwrap_err();
        assert_eq!(refused.len(), 2, "{refused:?}");
        assert!(refused.iter().all(|why| why.starts_with("through: ")), "{refused:?}");
    }

    /// No state is read on Linux, so no run there may be relied on.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_run_on_linux_is_refused() {
        let refused = judged(&[sample("before"), sample("after")]).unwrap_err();
        assert_eq!(refused.len(), 4, "{refused:?}");
        assert!(refused.iter().all(|why| why.contains("this system's is not read")));
    }

    #[test]
    fn the_header_states_the_state_once_where_it_held_and_each_sample_where_not() {
        let hot = CALM.replace(
            "Note: No thermal warning level has been recorded",
            "Thermal \
                                Warning Level = 1",
        );
        let rows = rows(&[mac("before", CALM), mac("after", &hot)]);
        assert_eq!(rows[0], ("Power source".into(), "mains, at each of 2 samples".into()));
        assert_eq!(rows[1].1, "before: none; after: Thermal Warning Level = 1");
        assert_eq!(rows[2].1, "low-power mode off, at each of 2 samples");
    }

    #[test]
    fn a_fact_that_does_not_read_is_unread_and_a_machine_is_named_by_its_part() {
        let ioreg = "+-o AGXAcceleratorG13G_B0\n      \"model\" = \"Apple M1\"\n      \
                     \"gpu-core-count\" = 8\n";
        assert_eq!(gpu_core_count(ioreg), Some(8));
        assert_eq!(gpu_core_count(""), None);
        assert_eq!(
            meminfo_total("MemTotal:       16473000 kB\nMemFree: 1 kB"),
            Some(16_868_352_000)
        );
        assert_eq!(
            (gib(17_179_869_184), gib(16_868_352_000)),
            ("16 GiB".into(), "15.71 GiB".into())
        );
        let none = Facts { memory: None, gpu_cores: None, discrete: None, other: Vec::new() };
        assert_eq!(none.rows()[0], ("Machine's memory".to_owned(), UNREAD.to_owned()));
        assert!(none.label().contains(UNREAD));
        let laptop = Facts { discrete: NvidiaGpu::parse(LOADED).ok(), ..none };
        let rows = laptop.rows();
        assert!(rows.contains(&("GPU's dedicated memory".to_owned(), "8188 MiB".to_owned())));
        assert!(
            rows.iter()
                .any(|(_, value)| value == "80.00 W by default, 85.00 W current, 105.00 W at most")
        );
        if !cfg!(target_os = "macos") {
            assert_eq!(
                laptop.label(),
                "a stand-in for an RTX 3060-class GPU: NVIDIA GeForce RTX 0000 Laptop GPU at a \
                 power limit of 85.00 W"
            );
        }
    }
}
