//! The pipeline cache as a binary archive, over the suite's cooked Metal libraries: a second
//! process that finds every pipeline of the first's archive and one that finds what the second
//! added, draws that share a stage with one of a loaded archive, bytes that fail a check, an
//! archive Metal refuses, threads that make pipelines as another writes the cache, and shader
//! validation, under which no archive is opened or written. `cargo xtask gpu` runs each under
//! both validators, and again under API validation alone, where an archive is made
//! (`METAL_API_ALONE` in `tools/xtask`).

use std::ffi::OsStr;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use lactose_rhi_api::{
    BufferDesc, BufferReach, BufferState, BufferTransition, BufferUsage, CacheIdentity, CacheStart,
    ColourTargetDesc, Compare, ComputePass, ComputePipelineDesc, ComputePipelineHandle, Constant,
    ConstantValue, Cull, DepthDesc, Device, DeviceRequest, Encoder, Format, GraphicsPipelineDesc,
    MemoryClass, PassReach, QueueRole, Sharing, StageDesc, StateOn, Submit, TimelinePoint,
    WriteMask, open_cache, seal_cache,
};
use lactose_rhi_metal::MetalDevice;

use crate::{Cooked, Counting, request, suite_shader};

/// The patience of a wait for the GPU.
const PATIENCE: Duration = Duration::from_secs(20);

/// The bound of a child process: past what three devices and their pipelines take on a loaded
/// machine, and under the Metal step's own.
const CHILD_PATIENCE: Duration = Duration::from_secs(60);

/// What a child process does, and the file it reads its cache from or writes it to.
const ROLE: &str = "LACTOSE_METAL_ARCHIVE_ROLE";
const FILE: &str = "LACTOSE_METAL_ARCHIVE_FILE";

/// The stages of the pipelines [`the_set`] makes.
const SET_STAGES: u64 = 9;

/// The stages of the suite's triangles.
const TRIANGLES: (&str, &str) = ("triangles.vs_main", "triangles.fs_main");

const DEPTH: DepthDesc =
    DepthDesc { format: Format::Depth32Float, compare: Compare::GreaterEqual, write: true };

/// Whether this process runs under shader validation, which the backend makes no archive under:
/// by the backend's own rule, over both variables that turn it on.
fn shader_validation() -> bool {
    let on = |name: &str, off: &[&str]| {
        std::env::var_os(name).is_some_and(|value| !off.iter().any(|off| value == *off))
    };
    on("MTL_SHADER_VALIDATION", &["", "0"]) || on("METAL_DEVICE_WRAPPER_TYPE", &["", "0", "1"])
}

fn device(sink: &Arc<Counting>, pipeline_cache: Vec<u8>) -> MetalDevice {
    let request = DeviceRequest { pipeline_cache, ..request(Arc::clone(sink) as _) };
    MetalDevice::new(request).expect("a Metal device of the required set")
}

/// The pipeline of a suite's kernel from its Metal library.
fn kernel(device: &MetalDevice, name: &str, constants: &[Constant]) -> ComputePipelineHandle {
    let shader = suite_shader(name, Cooked::MetalLibrary).expect("the suite's cooked shaders");
    let stage = StageDesc { shader: &shader, constants };
    device
        .create_compute_pipeline(&ComputePipelineDesc { label: "archive", stage })
        .expect("a compute pipeline")
}

/// The pipeline of `specialised.slang` with its `uint` constant given as `value`.
fn specialised(device: &MetalDevice, value: u32) {
    let given = [Constant { id: 3, value: ConstantValue::Uint(value) }];
    kernel(device, "specialised.cs_main", &given);
}

/// The pipeline of a suite's vertex stage and fragment stage, if any, from their Metal
/// libraries.
fn draw(
    device: &MetalDevice,
    vertex: &str,
    fragment: Option<&str>,
    colour: &[ColourTargetDesc],
    depth: Option<DepthDesc>,
) {
    let shader =
        |name| suite_shader(name, Cooked::MetalLibrary).expect("the suite's cooked shaders");
    let (vertex, fragment) = (shader(vertex), fragment.map(shader));
    let desc = GraphicsPipelineDesc {
        label: "archive",
        vertex: StageDesc { shader: &vertex, constants: &[] },
        fragment: fragment.as_ref().map(|shader| StageDesc { shader, constants: &[] }),
        colour,
        depth,
        cull: Cull::None,
    };
    device.create_graphics_pipeline(&desc).expect("a graphics pipeline");
}

/// Makes the set of pipelines the tests keep, [`SET_STAGES`] stages: a draw into one target,
/// the same with depth, a draw into two targets, two kernels and a kernel given a constant.
/// Returns `copy.slang`'s kernel.
fn the_set(device: &MetalDevice) -> ComputePipelineHandle {
    let target = |write_mask| ColourTargetDesc { format: Format::Rgba8Unorm, write_mask };
    let one = [target(WriteMask::ALL)];
    let (vertex, fragment) = TRIANGLES;
    draw(device, vertex, Some(fragment), &one, None);
    draw(device, vertex, Some(fragment), &one, Some(DEPTH));
    let two = [target(WriteMask::NONE), target(WriteMask::ALL)];
    draw(device, "gbuffer.vs_main", Some("gbuffer.fs_write"), &two, None);
    kernel(device, "store.cs_main", &[]);
    specialised(device, 7);
    kernel(device, "copy.cs_main", &[])
}

/// Copies words through `copy`, `copy.slang`'s kernel, and checks what it wrote.
fn copies(device: &MetalDevice, copy: ComputePipelineHandle) {
    const WORDS: u32 = 64;
    const ADD: u32 = 5;
    let size = u64::from(WORDS * 4);
    let buffer = |memory, usage: BufferUsage| {
        let sharing = Sharing::Exclusive;
        let desc = BufferDesc { label: "archive", size, usage, memory, sharing };
        device.create_buffer(&desc).expect("a buffer")
    };
    let from = buffer(MemoryClass::Upload, BufferUsage::DEVICE_ADDRESS);
    let to =
        buffer(MemoryClass::Device, BufferUsage::DEVICE_ADDRESS.union(BufferUsage::COPY_SOURCE));
    let out = buffer(MemoryClass::Readback, BufferUsage::COPY_DESTINATION);
    let words: Vec<u8> = (0..WORDS).flat_map(|word| (word * 3).to_le_bytes()).collect();
    device
        .write_buffer(from, 0, size, &mut |bytes| bytes.copy_from_slice(&words))
        .expect("the words");
    device.flush_buffer(from, 0, size).expect("the flush");

    let on = |state| StateOn { state, queue: QueueRole::Graphics };
    let to_state = |buffer, from, to| BufferTransition { buffer, from: on(from), to: on(to) };
    let mut encoder = device.create_encoder(QueueRole::Graphics, "archive").expect("an encoder");
    encoder.transition_buffers(&[
        to_state(from, BufferState::Undefined, BufferState::ShaderRead),
        to_state(to, BufferState::Undefined, BufferState::ShaderWrite),
        to_state(out, BufferState::Undefined, BufferState::CopyDestination),
    ]);
    let declared = [
        BufferReach { buffer: from, state: BufferState::ShaderRead },
        BufferReach { buffer: to, state: BufferState::ShaderWrite },
    ];
    let reach = PassReach { slots: &[], buffers: &declared };
    encoder.begin_compute_pass(&ComputePass { label: "archive", reach });
    encoder.bind_compute_pipeline(copy);
    encoder.push_address(0, from, 0);
    encoder.push_address(8, to, 0);
    encoder.push_bytes(16, &WORDS.to_le_bytes());
    encoder.push_bytes(20, &ADD.to_le_bytes());
    encoder.dispatch([1, 1, 1]);
    encoder.end_pass();
    encoder.transition_buffers(&[to_state(to, BufferState::ShaderWrite, BufferState::CopySource)]);
    let all = lactose_rhi_api::BufferCopy { source_offset: 0, destination_offset: 0, size };
    encoder.copy_buffer(to, out, &[all]);
    encoder.transition_buffers(&[to_state(
        out,
        BufferState::CopyDestination,
        BufferState::HostRead,
    )]);
    let timeline = device.create_timeline(0).expect("a timeline");
    let done = TimelinePoint { timeline, value: 1 };
    let mut encoders: [Box<dyn Encoder>; 1] = [encoder];
    let submit = Submit { encoders: &mut encoders, waits: &[], signals: &[done] };
    device.submit(QueueRole::Graphics, submit).expect("the submit");
    assert!(device.wait_timeline(done, PATIENCE).expect("the wait"), "the copy did not complete");
    device.invalidate_buffer(out, 0, size).expect("the invalidate");
    let mut read = Vec::new();
    device.read_buffer(out, 0, size, &mut |got| read.extend_from_slice(got)).expect("the read");
    let expected: Vec<u8> = (0..WORDS).flat_map(|word| (word * 3 + ADD).to_le_bytes()).collect();
    assert!(read == expected, "the copy wrote other words");
}

/// The cache's start, and the hits and misses it has counted.
fn stats(device: &MetalDevice) -> (CacheStart, u64, u64) {
    let stats = device.pipeline_stats();
    (stats.cache, stats.stage_hits, stats.stage_misses)
}

/// The files of this process that the backend left in the per-user temporary directory, which
/// the system names, whatever `TMPDIR` says.
fn left() -> Vec<String> {
    let named = Command::new("/usr/bin/getconf")
        .arg("DARWIN_USER_TEMP_DIR")
        .output()
        .expect("the per-user temporary directory's name");
    let directory = String::from_utf8(named.stdout).expect("a name in UTF-8");
    let of_this = format!("lactose-rhi-metal-{}-", std::process::id());
    std::fs::read_dir(directory.trim_end())
        .expect("the per-user temporary directory's entries")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(&of_this))
        .collect()
}

/// The identity a cache is sealed under, and its payload. The seal's framing is the facade's:
/// its magic, its version and the identity's length, four bytes each, then the identity.
fn opened(sealed: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let length = u32::from_le_bytes(sealed[8..12].try_into().expect("four bytes"));
    let identity = sealed[12..12 + length as usize].to_vec();
    let payload = open_cache(sealed, CacheIdentity(&identity)).expect("a sealed cache").to_vec();
    (identity, payload)
}

/// A directory the test makes for its files, others free to read it, removed with all in it
/// as this is dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let path = std::env::temp_dir().join(format!("{test}-{}", std::process::id()));
        std::fs::create_dir(&path).expect("a directory");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("its mode");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The command that runs `test` of this binary again, alone, as `role` over `file`.
fn again(test: &str, role: &str, file: &Path) -> Command {
    // The harness names a test by its path below the crate root.
    let (_, module) = module_path!().split_once("::").expect("a module of the binary");
    let mut command = Command::new(std::env::current_exe().expect("this binary's path"));
    command
        .args(["--exact", &format!("{module}::{test}"), "--include-ignored", "--nocapture"])
        .args(["--test-threads", "1"])
        .env(ROLE, role)
        .env(FILE, file);
    command
}

/// Runs a child within [`CHILD_PATIENCE`], forwards what it said, and fails unless it ended
/// well and said it finished its role.
fn finishes(role: &str, command: &mut Command) {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the child starts");
    let read = |mut pipe: Box<dyn Read + Send>| {
        let (read, reader) = mpsc::channel();
        std::thread::spawn(move || {
            let mut output = Vec::new();
            let _ = pipe.read_to_end(&mut output);
            let _ = read.send(String::from_utf8_lossy(&output).into_owned());
        });
        reader
    };
    let stdout = read(Box::new(child.stdout.take().expect("piped")));
    let stderr = read(Box::new(child.stderr.take().expect("piped")));
    let begun = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("the child is waited for") {
            break Some(status);
        }
        if begun.elapsed() >= CHILD_PATIENCE {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let stdout = stdout.recv_timeout(PATIENCE).expect("standard output held open");
    let stderr = stderr.recv_timeout(PATIENCE).expect("standard error held open");
    print!("{stdout}");
    eprint!("{stderr}");
    let status = status.unwrap_or_else(|| panic!("{role}: past {CHILD_PATIENCE:?}"));
    assert!(status.success(), "{role}: ended with {status}");
    assert!(stderr.contains(&finished(role)), "{role}: did not say it finished");
}

fn finished(role: &str) -> String {
    format!("child {role} finished")
}

/// The role this process was started for, with its file, or `None` in a test's own process.
fn role() -> Option<(String, PathBuf)> {
    let role = std::env::var(ROLE).ok()?;
    Some((role, PathBuf::from(std::env::var_os(FILE).expect("the role's file"))))
}

/// The plan's proof: a second process, given the first's cache, finds every pipeline of it and
/// not one it never held, and a third finds that one too in what the second serialised. The
/// children's `TMPDIR` is a directory others can read, which the backend must not take.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn a_second_process_finds_every_pipeline_of_a_good_archive() {
    let test = "a_second_process_finds_every_pipeline_of_a_good_archive";
    if shader_validation() {
        println!("{test}: skipped, no archive is made under shader validation");
        return;
    }
    let sink = Arc::new(Counting::default());
    if let Some((role, file)) = role() {
        let cache = std::fs::read(&file).expect("the cache's file");
        let warm = device(&sink, cache);
        let copy = the_set(&warm);
        assert_eq!(stats(&warm), (CacheStart::Loaded, SET_STAGES, 0), "the set, in {role}");
        copies(&warm, copy);
        specialised(&warm, 8);
        let expected = match role.as_str() {
            "second" => (CacheStart::Loaded, SET_STAGES, 1),
            _ => (CacheStart::Loaded, SET_STAGES + 1, 0),
        };
        let found = stats(&warm);
        assert_eq!(found, expected, "the pipeline the first archive lacks, in {role}");
        eprintln!("{role}: {} hits, {} misses", found.1, found.2);
        std::fs::write(file, warm.pipeline_cache().expect("the cache")).expect("its file");
        assert_eq!(left(), [""; 0]);
        drop(warm);
        assert_eq!(sink.count(), 0, "{:?}", sink.texts());
        eprintln!("{}", finished(&role));
        return;
    }
    let scratch = Scratch::new("lactose-archive-process");
    let file = scratch.0.join("cache");
    let cold = device(&sink, Vec::new());
    the_set(&cold);
    assert_eq!(stats(&cold), (CacheStart::Empty, 0, 0), "a cold start counts no stage");
    let sealed = cold.pipeline_cache().expect("the cache");
    drop(cold);
    std::fs::write(&file, &sealed).expect("the cache's file");
    finishes("second", again(test, "second", &file).env("TMPDIR", &scratch.0));
    let second = std::fs::read(&file).expect("the second's cache");
    assert!(second != sealed, "the second process's archive gained nothing");
    finishes("third", again(test, "third", &file).env("TMPDIR", &scratch.0));
    // The third added nothing, so it gives back what it was given.
    assert!(std::fs::read(&file).expect("the third's cache") == second);
    assert_eq!(left(), [""; 0]);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
    println!("{test}: passed");
}

/// A cache that was in a file is written again after it gains a draw that shares a stage with one
/// it holds, by the device that loaded it and by the same one a second time, and every pipeline
/// is found in what was written. Metal cannot be relied on to serialise the loaded archive then:
/// it failed on the M1 for each of these draws, where the archive held the set. A draw into
/// `Bgra8Unorm` is not among them, since Metal writes that one until a process with no validator
/// has compiled its code.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn a_draw_that_shares_a_stage_is_written_with_the_archive_it_was_added_to() {
    let test = "a_draw_that_shares_a_stage_is_written_with_the_archive_it_was_added_to";
    if shader_validation() {
        println!("{test}: skipped, no archive is made under shader validation");
        return;
    }
    let (vertex, fragment) = TRIANGLES;
    let rows = [
        ("another vertex stage", "wide.vs_main", Format::Rgba8Unorm, WriteMask::ALL),
        ("another format", vertex, Format::Rgba16Float, WriteMask::ALL),
        ("another write mask", vertex, Format::Rgba8Unorm, WriteMask::NONE),
    ];
    let add = |device: &MetalDevice, row: usize| {
        let (_, vertex, format, write_mask) = rows[row];
        draw(device, vertex, Some(fragment), &[ColourTargetDesc { format, write_mask }], None);
    };
    let sink = Arc::new(Counting::default());
    let cold = device(&sink, Vec::new());
    the_set(&cold);
    let sealed = cold.pipeline_cache().expect("the cache");
    drop(cold);
    let every = |sealed: Vec<u8>, added: &[usize], what: &str| {
        let next = device(&sink, sealed);
        the_set(&next);
        for &row in added {
            add(&next, row);
        }
        let stages = SET_STAGES + 2 * added.len() as u64;
        assert_eq!(stats(&next), (CacheStart::Loaded, stages, 0), "{what}");
        next
    };
    for (row, (what, ..)) in rows.iter().enumerate() {
        let warm = every(sealed.clone(), &[], what);
        add(&warm, row);
        assert_eq!(stats(&warm), (CacheStart::Loaded, SET_STAGES, 2), "{what}");
        let grown = warm.pipeline_cache().unwrap_or_else(|error| panic!("{what}: {error}"));
        every(grown, &[row], what);
        // The same device again, from the archive it made for that write.
        let more = (row + 1) % rows.len();
        add(&warm, more);
        let grown = warm.pipeline_cache().unwrap_or_else(|error| panic!("{what}, then: {error}"));
        every(grown, &[row, more], what);
    }

    // A draw with no fragment stage is one stage: found by the vertex stage the set holds, and
    // missed by one it lacks until that is written.
    let depth_only = |device: &MetalDevice, vertex| draw(device, vertex, None, &[], Some(DEPTH));
    let warm = every(sealed, &[], "the set");
    depth_only(&warm, vertex);
    assert_eq!(stats(&warm), (CacheStart::Loaded, SET_STAGES + 1, 0));
    depth_only(&warm, "wide.vs_main");
    assert_eq!(stats(&warm), (CacheStart::Loaded, SET_STAGES + 1, 1));
    let next = every(warm.pipeline_cache().expect("the cache"), &[], "the set");
    depth_only(&next, vertex);
    depth_only(&next, "wide.vs_main");
    assert_eq!(stats(&next), (CacheStart::Loaded, SET_STAGES + 2, 0));
    drop((warm, next));
    assert_eq!(left(), [""; 0]);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
    println!("{test}: passed");
}

/// Bytes that fail a check of the seal start the cache empty, with no message, and every
/// pipeline is made from its Metal library: a byte flipped, a file cut short, and an archive of
/// this device's under another backend's, another system's or another device's identity.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn a_damaged_foreign_or_truncated_cache_leaves_the_pipelines_built_from_the_metallib() {
    let sink = Arc::new(Counting::default());
    let cold = device(&sink, Vec::new());
    the_set(&cold);
    let sealed = cold.pipeline_cache().expect("the cache");
    let adapter = cold.info().adapter.clone();
    drop(cold);
    let (identity, payload) = opened(&sealed);
    assert_eq!(payload.is_empty(), shader_validation(), "{} bytes of payload", payload.len());
    let parts: Vec<&[u8]> = identity.split(|&byte| byte == 0).collect();
    let [tag, system, name, family, architecture] = parts[..] else {
        panic!("an identity of {} parts", parts.len());
    };
    let text = |part: &[u8]| String::from_utf8(part.to_vec()).expect("UTF-8");
    eprintln!("identity: {:?}", parts.iter().map(|part| text(part)).collect::<Vec<_>>());
    assert_eq!(text(tag), "lactose-rhi-metal");
    assert!(text(system).starts_with("Version "), "{}", text(system));
    assert_eq!(text(name), adapter);
    assert!(text(family).parse::<u32>().is_ok_and(|family| family > 0), "{}", text(family));
    assert!(!architecture.is_empty(), "no architecture");

    let mut spoiled = Vec::new();
    // The payload is before the checksum's eight bytes, and empty under shader validation,
    // where the bytes flipped are its length's and the checksum's.
    let end = sealed.len() - 8;
    let begin = (end - payload.len()).min(end - 1);
    for at in [begin, usize::midpoint(begin, end - 1), end - 1] {
        let mut flipped = sealed.clone();
        flipped[at] ^= 1;
        spoiled.push((format!("byte {at} of {} flipped", sealed.len()), flipped));
    }
    for length in [16, sealed.len() / 2, sealed.len() - 1] {
        spoiled.push((format!("cut to {length} bytes"), sealed[..length].to_vec()));
    }
    let foreign: [[&[u8]; 5]; 5] = [
        [b"lactose-rhi-other", system, name, family, architecture],
        [tag, b"Version 1.0 (Build 1A1)", name, family, architecture],
        [tag, system, b"Another GPU", family, architecture],
        [tag, system, name, b"99", architecture],
        [tag, system, name, family, b"another"],
    ];
    for parts in foreign {
        let identity = parts.join(&0);
        let bytes = seal_cache(CacheIdentity(&identity), &payload).expect("sealed");
        spoiled.push((format!("under {}", text(&identity).replace('\0', ", ")), bytes));
    }
    for (what, bytes) in spoiled {
        let device = device(&sink, bytes);
        assert_eq!(stats(&device), (CacheStart::Rejected, 0, 0), "{what}");
        let copy = the_set(&device);
        assert_eq!(stats(&device), (CacheStart::Rejected, 0, 0), "{what}: a stage is counted");
        assert_eq!(device.pipeline_stats().pipelines, 6, "{what}");
        copies(&device, copy);
        assert_eq!(left(), [""; 0], "{what}");
    }
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
    println!(
        "a_damaged_foreign_or_truncated_cache_leaves_the_pipelines_built_from_the_metallib: passed"
    );
}

/// An archive the checks pass and Metal refuses, the first 1,000 bytes of one sealed again as
/// the Metal spike's control was, starts the cache empty: the device looks in none, and its own
/// archive is whole. In a child, since nothing promises that Metal's parse survives it.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn an_archive_metal_refuses_starts_the_cache_empty() {
    let test = "an_archive_metal_refuses_starts_the_cache_empty";
    if shader_validation() {
        println!("{test}: skipped, no archive is made under shader validation");
        return;
    }
    let sink = Arc::new(Counting::default());
    if let Some((role, file)) = role() {
        let refused = device(&sink, std::fs::read(&file).expect("the cache's file"));
        let copy = the_set(&refused);
        assert_eq!(stats(&refused), (CacheStart::Rejected, 0, 0));
        copies(&refused, copy);
        assert_eq!(left(), [""; 0]);
        std::fs::write(file, refused.pipeline_cache().expect("the cache")).expect("its file");
        eprintln!("{}", finished(&role));
        return;
    }
    let scratch = Scratch::new("lactose-archive-refused");
    let file = scratch.0.join("cache");
    let cold = device(&sink, Vec::new());
    the_set(&cold);
    let (identity, payload) = opened(&cold.pipeline_cache().expect("the cache"));
    let cut = seal_cache(CacheIdentity(&identity), &payload[..1000]).expect("sealed");
    std::fs::write(&file, cut).expect("the cache's file");
    finishes("refused", &mut again(test, "refused", &file));
    let warm = device(&sink, std::fs::read(&file).expect("the child's cache"));
    the_set(&warm);
    assert_eq!(stats(&warm), (CacheStart::Loaded, SET_STAGES, 0));
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
    println!("{test}: passed");
}

/// A real archive, made by a process with no shader validation, given to a device of this one,
/// under it: the archive is not opened, which crashes Metal, and none is written.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn an_archive_is_neither_opened_nor_serialised_under_shader_validation() {
    let test = "an_archive_is_neither_opened_nor_serialised_under_shader_validation";
    let sink = Arc::new(Counting::default());
    if let Some((role, file)) = role() {
        assert!(!shader_validation(), "the writer inherited shader validation");
        let cold = device(&sink, Vec::new());
        the_set(&cold);
        std::fs::write(file, cold.pipeline_cache().expect("the cache")).expect("its file");
        eprintln!("{}", finished(&role));
        return;
    }
    if !shader_validation() {
        println!("{test}: skipped, shader validation is off");
        return;
    }
    let scratch = Scratch::new("lactose-archive-validated");
    let file = scratch.0.join("cache");
    let mut writer = again(test, "writer", &file);
    for name in [
        "MTL_SHADER_VALIDATION",
        "MTL_SHADER_VALIDATION_REPORT_TO_STDERR",
        "METAL_DEVICE_WRAPPER_TYPE",
    ] {
        writer.env_remove(OsStr::new(name));
    }
    finishes("writer", &mut writer);
    let sealed = std::fs::read(&file).expect("the writer's cache");
    let (identity, payload) = opened(&sealed);
    assert!(!payload.is_empty(), "the writer's archive holds nothing");
    let validated = device(&sink, sealed);
    assert_eq!(stats(&validated).0, CacheStart::Rejected);
    let copy = the_set(&validated);
    assert_eq!(stats(&validated), (CacheStart::Rejected, 0, 0));
    copies(&validated, copy);
    let kept = opened(&validated.pipeline_cache().expect("the cache"));
    assert_eq!(kept, (identity, Vec::new()), "an archive was serialised");
    assert_eq!(left(), [""; 0]);
    drop(validated);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
    println!("{test}: passed");
}

/// Threads that make pipelines of one device, some of them the same, while another serialises
/// its archive over and over: no call fails, and the last cache holds every one.
#[test]
#[ignore = "needs a Metal device: cargo xtask gpu"]
fn threads_make_pipelines_while_another_serialises_the_archive() {
    let test = "threads_make_pipelines_while_another_serialises_the_archive";
    if shader_validation() {
        println!("{test}: skipped, no archive is made under shader validation");
        return;
    }
    const THREADS: u32 = 4;
    const EACH: u32 = 8;
    let sink = Arc::new(Counting::default());
    let shared = device(&sink, Vec::new());
    std::thread::scope(|scope| {
        let making: Vec<_> = (0..THREADS)
            .map(|thread| {
                let shared = &shared;
                scope.spawn(move || {
                    for at in 0..EACH {
                        // One of the thread's own, then one every thread makes.
                        specialised(shared, 1000 + thread * EACH + at);
                        specialised(shared, 500 + at);
                    }
                })
            })
            .collect();
        while !making.iter().all(std::thread::ScopedJoinHandle::is_finished) {
            shared.pipeline_cache().expect("the cache while pipelines are made");
        }
    });
    let sealed = shared.pipeline_cache().expect("the cache");
    drop(shared);
    let warm = device(&sink, sealed);
    for value in (500..500 + EACH).chain(1000..1000 + THREADS * EACH) {
        specialised(&warm, value);
    }
    let all = u64::from(EACH + THREADS * EACH);
    assert_eq!(stats(&warm), (CacheStart::Loaded, all, 0));
    assert_eq!(left(), [""; 0]);
    drop(warm);
    assert_eq!(sink.count(), 0, "{:?}", sink.texts());
    println!("{test}: passed");
}
