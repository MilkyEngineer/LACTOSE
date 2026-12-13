#!/usr/bin/env python3
"""The client's fault probe (docs/verification.md, the row of the client's fault probe): the
shipped client's present side and frame driven through what the shipped binary does not do on
its own. Each present call first sleeps 40 ms, so that the next frames find the call still out
and are held on a shared queue or dropped beside a present queue of its own; every 13th call
returns before it acquires, a call that makes no submit; and every 97th draw is torn after its
prepare, as a failed record tears it. Nothing else changes.

Each run copies this checkout (no target, no .git) into `<out dir>/tree-fault-probe`, made
afresh, patches it there, builds the release `lactose-app-client` into `<out dir>/target`, and
runs it paced on a window for `--seconds` (20 unless given) on the backend named, from `<out
dir>`, with its pipeline cache there; with `--no-run` it builds and stops, so that a host's
GPU lock is held for the run alone. The copy keeps its path and its files' times from run to
run, so a later run's build is the patched client's alone. The checkout is never touched. A
patch whose text is not in the copy exactly once removes the copy and exits 2.

The run's validators are set here: on the Vulkan backend the layer's core, synchronisation and
thread-safety validation, as `cargo xtask gpu` sets them, and Metal's API and shader validation
on the Metal backend and under a Vulkan driver whose manifest names MoltenVK, as the gate runs
them; under another driver Metal's are cleared. The driver and the layer are the caller's: on
the Vulkan backend `VK_DRIVER_FILES` names the driver, and the layer is found as the loader
finds it (`VK_IMPLICIT_LAYER_PATH`, as `cargo xtask gpu` loads it), so a hand run sets them as
`tools/xtask/README.md`, "Fault probe", says. The client counts every message its sinks hear
and exits 1 on any; that the layer was loaded is shown by the gate's canaries, run beside it.

It writes the run's whole output to `<out>/fault-probe-<label>.log`, and its counts as a line
of tab-separated values to standard output and appended to `<out>/fault-probe.tsv`: the
label, the backend, the driver (`metal`, or the manifest's file name), the exit status, the
frames, those queued, held, dropped and busy, the calls that made no submit, the torn draws,
the validators' messages, and the driver's or Metal's lines on standard error, those of
`cargo xtask gpu`'s rule (decision 5.10) and every line of the client's log at `WARN` or
above but the warning each of the probe's torn draws is logged with, which the run survives.
It exits 1 where the run failed, sent a message or wrote such a line, where Metal's validation
is on and did not print its banners, or where the probe reached none of its three cases (no
held or dropped frame, no call without a submit, no torn draw); 2 where a patch does not
apply; and 0 otherwise.

Usage, from anywhere, under the GPU lock the host uses, with the screen unlocked:

    python3 -B tools/xtask/fault-probe.py <out dir> --backend <metal|vulkan> --shaders <dir>
        [--seconds <n>] [--label <name>] [--no-run]
    py -3 -B tools\\xtask\\fault-probe.py <out dir> --backend vulkan --shaders <dir> ...

with `<out dir>` a directory outside the checkout (or under its `target`, `.scratchpad` or
`.claude`), made if it is not there, whose `target` is not the checkout's own target
directory; and `--shaders` the cooked shaders' directory, which `cargo xtask gpu` writes under
`target/gpu/shaders`.
"""

import importlib.util
import os
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def mutations():
    """`barrier-mutations.py`, whose copy's and out directory's rules this script shares."""
    path = os.path.join(HERE, "barrier-mutations.py")
    spec = importlib.util.spec_from_file_location("barrier_mutations", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


SHARED = mutations()
CHECKOUT = SHARED.CHECKOUT
CLIENT = "lactose-app-client"

PRESENT = "crates/app-client/src/present.rs"
PRESENT_AT = """    fn present(&mut self, finished: Finished) -> Result<PresentReport> {
"""
PRESENT_PROBE = """    fn present(&mut self, finished: Finished) -> Result<PresentReport> {
        static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        std::thread::sleep(Duration::from_millis(40));
        let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if call % 13 == 12 {
            tracing::info!(target: "probe", "call {call} makes no submit");
            return Ok(NOTHING);
        }
"""
RENDER = "crates/app-client/src/render.rs"
RENDER_AT = """        let at = draw.target.index();
"""
RENDER_PROBE = """        static DRAWS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let drawn = DRAWS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if drawn % 97 == 96 {
            tracing::info!(target: "probe", "draw {drawn} is torn");
            self.renderer.torn();
            return Err(Error::new(ErrorKind::Platform, "the probe's torn frame"));
        }
        let at = draw.target.index();
"""
PATCHES = [(PRESENT, PRESENT_AT, PRESENT_PROBE), (RENDER, RENDER_AT, RENDER_PROBE)]

# Metal's API and shader validation, as `METAL_VALIDATION` in `src/vulkan.rs` sets them, and
# the banners each prints on loading.
METAL_VALIDATION = [
    ("MTL_DEBUG_LAYER", "1"),
    ("MTL_DEBUG_LAYER_WARNING_MODE", "nslog"),
    ("MTL_SHADER_VALIDATION", "1"),
    ("MTL_SHADER_VALIDATION_REPORT_TO_STDERR", "1"),
]
METAL_BANNERS = ["Metal API Validation Enabled", "Metal GPU Validation Enabled"]
# The layer's core, synchronisation and thread-safety validation, as `Validators::Plain` in
# `src/vulkan.rs` sets them.
LAYER_VALIDATION = [
    ("VK_KHRONOS_VALIDATION_VALIDATE_CORE", "true"),
    ("VK_KHRONOS_VALIDATION_VALIDATE_SYNC", "true"),
    ("VK_KHRONOS_VALIDATION_SYNCVAL_LOAD_OP_AFTER_STORE_OP_VALIDATION", "true"),
    ("VK_KHRONOS_VALIDATION_THREAD_SAFETY", "true"),
    ("VK_KHRONOS_VALIDATION_OBJECT_LIFETIME", "true"),
    ("VK_KHRONOS_VALIDATION_STATELESS_PARAM", "true"),
    ("VK_KHRONOS_VALIDATION_GPUAV_ENABLE", "false"),
]
# The lines of a driver's or of Metal's errors and warnings, as `DRIVER_LINES` and
# `METAL_LINES` in `src/vulkan.rs` mark them; the system log's lines are Metal's too, but its
# banners. A line of the client's own log at `WARN` or above counts as well, but the warning
# each torn draw of the probe's own is logged with, which the run survives.
DRIVER_LINES = ["[mvk-error]", "[mvk-warn]", "MESA: error", "MESA: warning", "WARNING: "]
METAL_LINES = ["Invalid Metal usage", "failed assertion"]
SYSTEM_LOG = re.compile(r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d{3} \S+\]")
LOG_WARNING = re.compile(r"^\S+Z\s+(WARN|ERROR) ")
TORN_WARNING = "error=Platform: the probe's torn frame"
OUTCOME = re.compile(r"Outcome \{([^}]*)")

COLUMNS = ["label", "backend", "driver", "status", "frames", "queued", "held", "dropped", "busy",
           "no-submit", "torn", "messages", "lines"]


class PatchMiss(Exception):
    pass


def parse(argv):
    if not argv or argv[0].startswith("-"):
        sys.exit(__doc__)
    out, rest = argv[0], argv[1:]
    build_only = "--no-run" in rest
    if build_only:
        rest.remove("--no-run")
    options = {"--backend": None, "--shaders": None, "--seconds": "20", "--label": None}
    given = set()
    while rest:
        if len(rest) < 2 or rest[0] not in options or rest[0] in given:
            sys.exit(f"fault-probe: unrecognised, repeated or incomplete `{rest[0]}`\n\n{__doc__}")
        given.add(rest[0])
        options[rest[0]] = rest[1]
        rest = rest[2:]
    backend, shaders = options["--backend"], options["--shaders"]
    if backend not in ("metal", "vulkan"):
        sys.exit("fault-probe: `--backend` is `metal` or `vulkan`")
    if backend == "metal" and sys.platform != "darwin":
        sys.exit("fault-probe: the Metal backend runs on macOS alone")
    if shaders is None or not os.path.isdir(shaders):
        sys.exit("fault-probe: `--shaders` names the cooked shaders' directory")
    if not options["--seconds"].isdigit() or int(options["--seconds"]) == 0:
        sys.exit("fault-probe: `--seconds` is a whole number of seconds above zero")
    out = os.path.abspath(out)
    under = SHARED.below(out, CHECKOUT)
    if under is not None and not (under and SHARED.left_out(under)):
        sys.exit("fault-probe: the output directory is inside the checkout, which the copy "
                 "would take in: give one outside it, or under its `target`, `.scratchpad` or "
                 "`.claude`")
    # The copy is made afresh at one path, whose last run's copy is removed first: a checkout
    # at or under it, such as a copy an interrupted run left and run from, would be deleted.
    if SHARED.below(CHECKOUT, os.path.join(out, "tree-fault-probe")) is not None:
        sys.exit("fault-probe: the checkout is `<out dir>/tree-fault-probe`, or inside it, "
                 "which the probe removes to make its copy: give another output directory")
    # Cargo names a workspace's crates by their paths within it and judges them fresh by their
    # sources' times, so the probe's client built into the checkout's own target directory is
    # what the checkout's next build runs, unrebuilt.
    target = os.path.join(out, "target")
    owns = [os.path.join(CHECKOUT, "target"), os.environ.get("CARGO_TARGET_DIR")]
    if any(own and SHARED.same(target, own) for own in owns):
        sys.exit("fault-probe: `<out dir>/target` is the checkout's own target directory, "
                 "which the probe's build would leave its client in: give an output directory "
                 "whose `target` is its own")
    driver = "metal" if backend == "metal" else driver_name()
    label = options["--label"] or f"{backend}-{driver}"
    return (out, backend, driver, os.path.abspath(shaders), int(options["--seconds"]), label,
            build_only)


def driver_name():
    """The Vulkan driver the loader is given, by its manifest's file name, or `system`."""
    files = os.environ.get("VK_DRIVER_FILES", "")
    first = files.split(os.pathsep)[0] if files else ""
    return os.path.splitext(os.path.basename(first))[0] if first else "system"


def copy(out):
    """A copy of the checkout at one path, made afresh. Cargo names a workspace's crates by
    their paths and judges them fresh by their sources' times, which `copytree` keeps: so a
    later run rebuilds only the client the patches touch."""
    tree = os.path.join(out, "tree-fault-probe")
    shutil.rmtree(tree, ignore_errors=True)
    if os.path.exists(tree):
        sys.exit(f"fault-probe: the last run's copy {tree} could not be removed")
    shutil.copytree(CHECKOUT, tree, ignore=shutil.ignore_patterns(*SHARED.LEFT_OUT))
    return tree


def patch(tree):
    # The patched files are written after the copy, so cargo judges them newer than any
    # earlier build in the out directory's target.
    for path, old, new in PATCHES:
        full = os.path.join(tree, *path.split("/"))
        text = SHARED.read(full)
        if text.count(old) != 1:
            raise PatchMiss(f"the text to patch is not once in {path}")
        SHARED.write(full, text.replace(old, new))


def environment(backend, driver):
    """The client's environment: the caller's, with the run's validators set."""
    env = dict(os.environ)
    metal = backend == "metal" or "moltenvk" in driver.casefold()
    for name, value in METAL_VALIDATION:
        if metal:
            env[name] = value
        else:
            env.pop(name, None)
    if backend == "vulkan":
        env.update(LAYER_VALIDATION)
    return env, metal


def counts(text, metal):
    """The run's counts from its output `text`, and the lines of errors and warnings."""
    found = OUTCOME.search(text)
    fields = dict(re.findall(r"(\w+): (\d+)", found.group(1))) if found else {}
    lines = [line for line in text.splitlines()
             if any(mark in line for mark in DRIVER_LINES)
             or LOG_WARNING.match(line) and not line.endswith(TORN_WARNING)
             or (metal and (any(mark in line for mark in METAL_LINES)
                            or SYSTEM_LOG.match(line)
                            and not any(line.endswith(banner) for banner in METAL_BANNERS)))]
    return {
        "frames": fields.get("frames"),
        "queued": fields.get("drew"),
        "held": fields.get("held"),
        "dropped": fields.get("dropped"),
        "busy": fields.get("busy"),
        "no-submit": str(text.count(" makes no submit")),
        "torn": str(text.count(" is torn")),
        "messages": fields.get("messages"),
        "lines": str(len(lines)),
    }, lines


def failures(code, row, text, metal):
    """Why the run fails, each a clause."""
    why = []
    if code != 0:
        why.append(f"it exited {code}")
    if row["frames"] is None:
        why.append("it printed no outcome")
    if row["messages"] not in (None, "0"):
        why.append(f"{row['messages']} messages")
    if row["lines"] != "0":
        why.append(f"{row['lines']} lines of errors or warnings")
    if metal:
        unheard = [banner for banner in METAL_BANNERS if banner not in text]
        if unheard:
            why.append(f"Metal's validation did not print `{'`, `'.join(unheard)}`")
    if row["frames"] is not None:
        if row["held"] == "0" and row["dropped"] == "0":
            why.append("no frame was held or dropped")
        if row["no-submit"] == "0":
            why.append("no call made no submit")
        if row["torn"] == "0":
            why.append("no draw was torn")
    return why


def main():
    out, backend, driver, shaders, seconds, label, build_only = parse(sys.argv[1:])
    os.makedirs(out, exist_ok=True)
    target = os.path.join(out, "target")
    tree = copy(out)
    try:
        patch(tree)
    except PatchMiss as miss:
        shutil.rmtree(tree, ignore_errors=True)
        print(f"fault-probe: {miss}", file=sys.stderr)
        sys.exit(2)
    log = os.path.join(out, f"fault-probe-{label}.log")
    build_env = dict(os.environ, CARGO_TARGET_DIR=target)
    print(f"fault-probe: building the patched {CLIENT} in {tree}", file=sys.stderr, flush=True)
    with open(log, "wb") as sink:
        built = subprocess.run(["cargo", "build", "--locked", "--release", "-p", CLIENT, "--bin",
                                CLIENT], cwd=tree, env=build_env, stdout=sink,
                               stderr=subprocess.STDOUT).returncode
    shutil.rmtree(tree, ignore_errors=True)
    if built != 0:
        sys.exit(f"fault-probe: the build failed with {built}: see {log}")
    if build_only:
        return
    suffix = ".exe" if sys.platform == "win32" else ""
    binary = os.path.join(target, "release", CLIENT + suffix)
    env, metal = environment(backend, driver)
    cache = os.path.join(out, f"fault-probe-{backend}.cache")
    args = [binary, "--shaders", shaders, "--cache", cache, "--backend", backend,
            "--seconds", str(seconds)]
    print(f"fault-probe: {label}, {seconds} s on {backend} under {driver}", file=sys.stderr,
          flush=True)
    ran = subprocess.run(args, cwd=out, env=env, stdin=subprocess.DEVNULL,
                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                         timeout=seconds + 120)
    text = ran.stdout.decode("utf-8", errors="replace")
    with open(log, "a", encoding="utf-8", newline="") as sink:
        sink.write(text)
    row, lines = counts(text, metal)
    row.update(label=label, backend=backend, driver=driver, status=str(ran.returncode))
    values = [row[column] if row[column] is not None else "-" for column in COLUMNS]
    print("\t".join(values), flush=True)
    tsv = os.path.join(out, "fault-probe.tsv")
    fresh = not os.path.exists(tsv)
    with open(tsv, "a", encoding="utf-8", newline="") as table:
        if fresh:
            table.write("\t".join(COLUMNS) + "\n")
        table.write("\t".join(values) + "\n")
    why = failures(ran.returncode, row, text, metal)
    for line in lines:
        print(f"fault-probe: {line}", file=sys.stderr)
    if why:
        print(f"fault-probe: {label} fails: {'; '.join(why)}; see {log}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
