#!/usr/bin/env python3
"""The renderer's barrier mutations (docs/verification.md, the rows of the barrier between
dispatches, the scatter-to-vertex barrier and the barrier across frames), and the fifteen of
the cull chain's eighteen hazards (crates/renderer/README.md, "The cull chain's hazards"), and
the lighting's (the same README, "The G-buffer's concurrency" and "The G-buffer's calls").

Every dependency between the scatter and the draw passes through device addresses, which the
Khronos layer's synchronisation validation does not track, and lavapipe runs each dispatch to
completion, so neither shows a dropped barrier. Each run here copies this checkout (no target,
no .git) into a fresh directory, drops one barrier in `lactose-rhi-vulkan`'s encoder, adds to
the scatter shader the lag it needs where it needs one, and runs `cargo xtask gpu --only
vulkan` there, which cooks the copy's `shaders/` and runs every device test. A mutant is
caught where the test named for it fails, its process dropped the barrier, and its control
passed. Each mutant's control runs before it: its lag alone, or the checkout unpatched where
it adds no lag. A control keeps every barrier and passes where every test its mutants name
passes and no canary of the report fails: another test's failure, such as a driver's flaky
one, says nothing of those barriers. `--run` of a mutant runs its control too. The checkout
is never touched.

Each patched branch that drops a barrier writes a mark the first time it does, into
`<out>/marks/<run>/`, emptied before each run: a file named by the process's id, holding the
driver's manifest and the process's arguments, which name the test the gate runs. A mutant
whose named test left no mark under a driver never dropped its barrier there, and its pass or
failure shows nothing of it.

The verdict is read from the gate's report under the copies' target directory,
`<out>/target/gpu/<driver>-vulkan[-gpu-assisted].txt`, removed before each run, under each
driver the run took: `caught` on the named test's `FAILED` line alone, `MISSED` on its
`passed` line, `KILLED` where the test ran past its deadline, which shows nothing of the
barrier, `NOT BITTEN` where its process left no mark, `NOT JUDGED` where its control did not
pass under that driver, and `NOT RUN` on no such line (its `skipped` line, or no report). The
gate prints no passing test's line to the console, so its log says nothing of a mutant that
was missed.

The barrier between dispatches is the one that matters: nothing else orders two dispatches of
the scatter. On the M1 it is missed under MoltenVK, whose serial compute encoder orders the
dispatches, and caught under KosmicKrisp. The other two cannot fail as the frame is declared
(reviewer-gpu's round-1 G5 of `renderer-impl`): dropping the streams' transitions
leaves other imports' transitions from `Undefined` before the same pass, each a full execution
dependency; across frames, a write after a read is all the hazard needs, so that mutation is
correct by the specification, and before the triangle pass it drops only the memory dependency
on the streams, which desktop drivers carry out as a global cache operation. They run
to record that; their survival does not show the barriers unneeded.

The cull chain's runs are named `hazard-<row>` for the row of the README's table each drops
the barrier of. Rows 1, 2 and 16 are one build, rhi-api's barrier between two dispatches,
run with the reset, the cull and the vacate lagging in turn, row 16 named for a scene's
first frame, the only one that vacates; rows 6 and 8 are one, the
arguments' transition to `Indirect`. A transition that other rows share its two states with
is dropped for the buffers the row names alone, which the mutant tells by the label the
renderer made each with: the patch keeps each buffer's label in `lactose-rhi-vulkan`'s
object. Rows 17 and 18, the binning's, drop the whole call the row's transition is in, since
another import's transition from `Undefined` in that call hides the row's alone. The README's
last column says which can fail: a run marked review or null there is recorded and its
survival shows nothing.

Usage, from anywhere, under the GPU lock the host uses:

    python3 -B tools/xtask/barrier-mutations.py <out dir> [--run <name>]... [-- <gpu args>...]
    py -3 -B tools\\xtask\\barrier-mutations.py <out dir> [--run <name>]... [-- <gpu args>...]

with `<out dir>` a directory outside the checkout (or under its `target` or `.scratchpad`),
made if it is not there, and the gpu arguments what `cargo xtask gpu` takes, such as
`--driver system --adapter "<the GPU's name>"`; with none on macOS the gate runs KosmicKrisp
alone. A mutant that MoltenVK alone catches, `lighting-local-read`, is run with `--driver
moltenvk`. `--run` runs the named runs and their controls alone, in the order below. It
writes each run's log, `<out>/<run>.log`, and the verdicts as lines of tab-separated values to
standard output and to `<out>/barrier-mutations.tsv`: the run, its control, the driver, the
gate's exit status, the verdict and what the report says of it. It exits 1 where a control
failed or a mutant was killed, not bitten, not judged or not run, 2 where a patch does not
apply, and 0 otherwise: a mutant missed is the record, not a failure of the script.
"""

import glob
import os
import shutil
import subprocess
import sys
import tempfile

CHECKOUT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ENCODER = "crates/rhi-vulkan/src/encoder.rs"
SCATTER = "shaders/renderer/scatter.slang"
# The directory each mutant's process writes its mark into the first time its patched branch
# drops a barrier: a file named by the process's id, of the driver's manifest
# (`VK_DRIVER_FILES`, which the gate sets) and the process's arguments, a line each. A test
# run by the gate is named in its arguments (`--exact <test>`).
MARKS = "LACTOSE_BARRIER_MARKS"
MARK = f"""{{
                static MARKED: std::sync::atomic::AtomicBool =
                    std::sync::atomic::AtomicBool::new(false);
                if let Some(dir) = std::env::var_os("{MARKS}") {{
                    if !MARKED.swap(true, std::sync::atomic::Ordering::Relaxed) {{
                        let driver = std::env::var("VK_DRIVER_FILES").unwrap_or_default();
                        let args: Vec<String> = std::env::args().collect();
                        let name = std::process::id().to_string();
                        let mark = std::path::Path::new(&dir).join(name);
                        let text = format!("{{driver}}\\n{{}}\\n", args.join("\\n"));
                        let _ = std::fs::write(mark, text);
                    }}
                }}
            }}
"""
# The validators' canaries a control's report must hold and pass, by their report entries'
# exact names: another test whose name speaks of a canary, such as the renderer's capacity
# test, is not one.
CANARIES = frozenset(f"lactose-rhi-vulkan {test}" for test in (
    "canary::canary_thread_safety_validation_reports_a_queue_used_on_two_threads",
    "conformance::each_validator_reports_its_canary",
    "device::canary_core_validation_reports_a_wrong_layout",
    "device::canary_gpu_assisted_validation_reports_a_read_past_a_buffer",
    "device::canary_gpu_assisted_validation_reports_a_slot_past_the_heap",
    "device::canary_load_after_store_validation_reports_a_kept_target",
    "device::canary_metal_shader_validation_reports_a_read_past_a_buffer",
    "device::canary_synchronisation_validation_reports_a_race",
    "device::canary_synchronisation_validation_reports_a_race_across_queues",
    "device::canary_synchronisation_validation_reports_a_race_across_submits",
))
# What the copy leaves out, at any depth; an output directory under one of the first three is
# left out with it.
LEFT_OUT = ("target", ".scratchpad", ".claude", ".git")

# Rounds of a dependent multiply-add per invocation: tens of milliseconds on a desktop GPU,
# far past the draw that follows. Its result is written to the place line's skin only where
# the chain meets a value it is not expected to meet, so it cannot be removed, and a renderer
# without a scene reads no skin: the scatter leaves it to a tag, which such a renderer never
# writes. Only one invocation in 64 spins, so
# that a dispatch of 65,536 entries lags for tens of milliseconds and not for minutes.
LAG = "(id.x % 64u == 0u ? (1u << 22) : 0u)"
SPIN = f"""uint spin = id.x;
    for (uint k = 0; k < {LAG}; k++)
        spin = spin * 1664525u + 1013904223u;
"""

# The scatter's writes land late: a dropped scatter-to-vertex barrier lets the draw read the
# records before them.
LAG_SCATTER = (SCATTER, """    StagingRow row = push.rows[entry.row];
""", f"""    {SPIN}    StagingRow row = push.rows[entry.row];
""")
LAG_SCATTER_END = (SCATTER, """    place.flags = LIVE;
""", """    place.flags = LIVE;
    if (spin == 0x9e3779b9u)
        place.skin = 1u;
""")
# A `FREE` entry's write lands late: a dropped barrier between dispatches lets a later
# dispatch's write to the same slot land first, and the free then lands over it.
LAG_FREE = (SCATTER, """        place.flags = 0;
        return;
""", f"""        {SPIN}        place.flags = 0;
        if (spin == 0x9e3779b9u)
            place.skin = 1u;
        return;
""")

# The graph's transition of a buffer from `ShaderWrite` to `ShaderRead`: the scatter to the
# triangle pass's vertex stage, through the place and turn streams.
DROP_WRITE_TO_READ = (ENCODER, """            let Some(object) = self.buffer(transition.buffer) else { return };
""", """            let Some(object) = self.buffer(transition.buffer) else { return };
            if transition.from.state == BufferState::ShaderWrite
                && transition.to.state == BufferState::ShaderRead
            {
                """ + MARK + """                continue;
            }
""")
# The import's transition from `ShaderRead` to `ShaderWrite`: the frame before's draw to this
# frame's scatter.
DROP_READ_TO_WRITE = (ENCODER, """            let Some(object) = self.buffer(transition.buffer) else { return };
""", """            let Some(object) = self.buffer(transition.buffer) else { return };
            if transition.from.state == BufferState::ShaderRead
                && transition.to.state == BufferState::ShaderWrite
            {
                """ + MARK + """                continue;
            }
""")
# The barrier between two dispatches of a compute pass that declares a buffer `ShaderWrite`.
DROP_BETWEEN_DISPATCHES = (ENCODER, """        let ordered = pass.writes && pass.dispatched;
""", """        let ordered = pass.writes && pass.dispatched;
        if ordered """ + MARK + """        let ordered = false;
""")

# The cull chain's hazards (crates/renderer/README.md, "The cull chain's hazards").
DEVICE = "crates/rhi-vulkan/src/device.rs"
RESET = "shaders/renderer/reset.slang"
CULL = "shaders/renderer/cull.slang"
FINISH = "shaders/renderer/finish.slang"
COMPACT = "shaders/renderer/compact.slang"
VACATE = "shaders/renderer/vacate.slang"

# Each buffer's label kept in its object, for a drop of one buffer's transition.
KEEP_LABEL = [
    (DEVICE, """    mapping: Option<Mapping>,
}
""", """    mapping: Option<Mapping>,
    pub(crate) label: String,
}
"""),
    (DEVICE, """            exclusive: desc.sharing == Sharing::Exclusive,
            mapping: None,
        };
""", """            exclusive: desc.sharing == Sharing::Exclusive,
            mapping: None,
            label: desc.label.to_owned(),
        };
"""),
]


def drop_buffer(source, destination, labels=None):
    """The patches that drop each buffer transition from `source` to `destination`, of the
    buffers made with one of `labels` where it names any, and keep its declaration."""
    only = ""
    if labels is not None:
        names = ", ".join(f'"{label}"' for label in labels)
        only = f"\n                && [{names}].contains(&object.label.as_str())"
    drop = (ENCODER, """            let Some(object) = self.buffer(transition.buffer) else { return };
""", f"""            let Some(object) = self.buffer(transition.buffer) else {{ return }};
            if transition.from.state == BufferState::{source}
                && transition.to.state == BufferState::{destination}{only}
            {{
                {MARK}                continue;
            }}
""")
    return (KEEP_LABEL if labels is not None else []) + [drop]


def drop_call(source, destination):
    """The patch that drops each call of buffer transitions that holds one from `source` to
    `destination`, the call's other buffers' with it."""
    old = """        let mut changes = Vec::with_capacity(transitions.len());
        for (at, transition) in transitions.iter().enumerate() {
            let Some(object) = self.buffer(transition.buffer) else { return };
"""
    return (ENCODER, old, f"""        if transitions.iter().any(|t| {{
            t.from.state == BufferState::{source} && t.to.state == BufferState::{destination}
        }}) {{
            {MARK}            return;
        }}
{old}""")


# A texture's closing transition in the arrivals pass.
DROP_TEXTURE_CLOSE = (ENCODER, """            let Some(object) = self.image(transition.image) else { return };
""", """            let Some(object) = self.image(transition.image) else { return };
            if transition.from.state == ImageState::CopyDestination
                && transition.to.state == ImageState::SampledRead
            {
                """ + MARK + """                continue;
            }
""")

# The lags of the cull chain's producers, spun as the scatter's is, whose result reaches a
# write only where it meets a value it is not expected to meet. The reset and the finish are
# one invocation each; of the cull, the compaction and the vacate one invocation in 4,096
# spins, since a dispatch of them covers every slot or entry of a field of half a million.
SPIN_ONE = """uint spin = 1u;
    for (uint k = 0; k < (1u << 22); k++)
        spin = spin * 1664525u + 1013904223u;
"""
SPIN_FEW = """uint spin = id.x;
    for (uint k = 0; k < (id.x % 4096u == 0u ? (1u << 22) : 0u); k++)
        spin = spin * 1664525u + 1013904223u;
"""
LAG_RESET = (RESET, """    for (uint word = 0; word < COUNTS_WORDS; word++)
        push.counters[word] = 0;
""", f"""    {SPIN_ONE}    for (uint word = 0; word < COUNTS_WORDS; word++)
        push.counters[word] = spin == 0x9e3779b9u ? 1u : 0u;
""")
LAG_CULL = (CULL, """    uint lane = local.x;
    uint slot = push.first + id.x;
""", f"""    uint lane = local.x;
    {SPIN_FEW}    uint slot = push.first + id.x + (spin == 0x9e3779b9u ? 1u : 0u);
""")
LAG_FINISH = (FINISH, """    push.arguments[0] = COMPACT_ROW;
""", f"""    {SPIN_ONE}    push.arguments[0] = COMPACT_ROW + (spin == 0x9e3779b9u ? 1u : 0u);
""")
LAG_COMPACT = (COMPACT, """    uint entry = group.y * COMPACT_ROW + group.x;
""", """    uint entry = group.y * COMPACT_ROW + group.x;
    uint spin = entry;
    for (uint k = 0; k < (entry % 4096u == 0u && local.x == 0u ? (1u << 22) : 0u); k++)
        spin = spin * 1664525u + 1013904223u;
    if (spin == 0x9e3779b9u)
        return;
""")
LAG_VACATE = (VACATE, """    InstancePlace* place = push.places + (push.first + i);
    place.flags = 0;
""", """    uint spin = i;
    for (uint k = 0; k < (i % 4096u == 0u ? (1u << 22) : 0u); k++)
        spin = spin * 1664525u + 1013904223u;
    InstancePlace* place = push.places + (push.first + i);
    place.flags = spin == 0x9e3779b9u ? LIVE : 0u;
""")

# The lighting's hazards. The binning's writes land late: a dropped transition of the bin
# table from `ShaderWrite` to `ShaderRead` lets the lighting read the table before them. One
# invocation in 64 spins, as the scatter's lag does; its result reaches the count only where it
# meets a value it is not expected to meet.
BIN = "shaders/renderer/bin.slang"
LAG_BIN = (BIN, """    uint bin = id.x;
    if (bin >= BIN_COUNT)
        return;
""", f"""    uint bin = id.x;
    if (bin >= BIN_COUNT)
        return;
    {SPIN}""")
LAG_BIN_END = (BIN, """    push.bins[bin].count = listed;
""", """    push.bins[bin].count = listed + (spin == 0x9e3779b9u ? 1u : 0u);
""")
# The local read's barrier: the lighting's draw then reads the five without it.
DROP_LOCAL_READ = (ENCODER, """        let barrier = [vk::MemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
""", """        """ + MARK + f"""        if std::env::var_os("{MARKS}").is_some() {{
            return;
        }}
        let barrier = [vk::MemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
""")

STREAMS = ["cheddar::places", "cheddar::turns"]
OUTPUTS = ["cheddar::counters", "cheddar::entry-table", "cheddar::arguments", "cheddar::compacted"]

PACKAGE = "lactose-renderer"
STATION = "device::cull::each_station_draws_the_references_triangles"
TARGETS = "device::gbuffer::each_target_holds_the_stage_s_sample_packed"
WORLD = "device::a_world_stepped_and_extracted_renders_as_the_reference"
GIVEN = "device::slots_freed_by_one_run_and_given_by_the_next_hold_the_new_instances"
MOVED = "device::a_held_frame_draws_its_own_records_though_the_next_frame_moves_them"
LIT = "device::lighting::the_lit_image_of_16_lights_is_the_reference_s"
REPORTED = "device::lighting::each_frame_reports_its_own_bins_past_31_lights"
# A renderer with scene stages, whose first frame vacates every line: `GIVEN`'s has none.
VACATED = "device::scene::a_scenes_first_frame_places_after_vacating_every_line"

# (name, patches, the test that must fail, or None for a control, which must pass every
# test; its control, run before it; whether G5 says it cannot fail)
RUNS = [
    ("control-unpatched", [], None, None, False),
    ("control-lag-scatter", [LAG_SCATTER, LAG_SCATTER_END], None, None, False),
    ("control-lag-free", [LAG_FREE], None, None, False),
    ("between-dispatches", [DROP_BETWEEN_DISPATCHES, LAG_FREE], GIVEN, "control-lag-free", False),
    ("scatter-to-vertex", [DROP_WRITE_TO_READ, LAG_SCATTER, LAG_SCATTER_END], WORLD,
     "control-lag-scatter", True),
    # The lag is the gate the test holds frame 1 behind, so the checkout unpatched is its
    # control.
    ("across-frames", [DROP_READ_TO_WRITE], MOVED, "control-unpatched", True),
    # The cull chain's hazards: fifteen builds, the last two, the binning's, after the
    # lighting's. A lagged row's control is its lag alone.
    ("control-lag-reset", [LAG_RESET], None, None, False),
    ("control-lag-cull", [LAG_CULL], None, None, False),
    ("control-lag-vacate", [LAG_VACATE], None, None, False),
    ("control-lag-finish", [LAG_FINISH], None, None, False),
    ("control-lag-compact", [LAG_COMPACT], None, None, False),
    ("hazard-1", [DROP_BETWEEN_DISPATCHES, LAG_RESET], STATION, "control-lag-reset", False),
    ("hazard-2", [DROP_BETWEEN_DISPATCHES, LAG_CULL], STATION, "control-lag-cull", False),
    ("hazard-16", [DROP_BETWEEN_DISPATCHES, LAG_VACATE], VACATED, "control-lag-vacate", False),
    ("hazard-3", drop_buffer("ShaderWrite", "ShaderRead", STREAMS), STATION,
     "control-unpatched", True),
    ("hazard-4", drop_buffer("CopyDestination", "ShaderRead",
                             ["cheddar::meshes", "cheddar::clusters", "cheddar::index-pool",
                              *STREAMS]), STATION, "control-unpatched", True),
    ("hazard-5", drop_buffer("ShaderWrite", "ShaderRead",
                             ["cheddar::counters", "cheddar::entry-table"]), STATION,
     "control-unpatched", True),
    ("hazard-6-8", [*drop_buffer("ShaderWrite", "Indirect"), LAG_FINISH], STATION,
     "control-lag-finish", False),
    ("hazard-7", [*drop_buffer("ShaderWrite", "Index"), LAG_COMPACT], TARGETS,
     "control-lag-compact", False),
    ("hazard-9", drop_buffer("ShaderWrite", "ShaderRead", ["cheddar::skinned"]), STATION,
     "control-unpatched", True),
    ("hazard-10", drop_buffer("Undefined", "ShaderWrite", OUTPUTS), STATION,
     "control-unpatched", True),
    ("hazard-11", drop_buffer("ShaderWrite", "CopyDestination", STREAMS), STATION,
     "control-unpatched", True),
    ("hazard-12", drop_buffer("CopyDestination", "ShaderRead",
                              ["cheddar::vertex-pool", "cheddar::skins"]), STATION,
     "control-unpatched", True),
    ("hazard-13", drop_buffer("CopyDestination", "ShaderRead", ["cheddar::materials"]),
     TARGETS, "control-unpatched", True),
    ("hazard-14", [DROP_TEXTURE_CLOSE], TARGETS, "control-unpatched", True),
    ("hazard-15", drop_buffer("ShaderWrite", "CopySource", ["cheddar::counters"]), STATION,
     "control-unpatched", True),
    # The lighting's. One can fail: the local read's barrier, which on the M1 only MoltenVK's
    # readback can show ("The G-buffer's calls"). Three are recorded only, as G5 rules. The
    # bin table between the binning and the lighting, lagged: the transients' and the depth's
    # imports from `Undefined` ride in the same call and leave the binning a full execution
    # dependency before the fragment stage, so the dropped entry loses only the write's
    # visibility to that stage's read, which no driver on the M1 nor lavapipe carries out
    # apart; its declaration is held on null. And the bin table's and the light buffer's
    # imports from `Undefined`, which are hazard 10's class and the host's write before the
    # submit.
    ("control-lag-bin", [LAG_BIN, LAG_BIN_END], None, None, False),
    ("lighting-bins", [*drop_buffer("ShaderWrite", "ShaderRead", ["cheddar::bins"]), LAG_BIN,
                       LAG_BIN_END], LIT, "control-lag-bin", True),
    ("lighting-local-read", [DROP_LOCAL_READ], LIT, "control-unpatched", False),
    ("lighting-bins-across-frames", drop_buffer("Undefined", "ShaderWrite", ["cheddar::bins"]),
     LIT, "control-unpatched", True),
    ("lighting-lights", drop_buffer("Undefined", "ShaderRead", ["cheddar::lights"]), LIT,
     "control-unpatched", True),
    # The binning's adds to the cull's counters. Row 17 cannot fail: the compaction, which
    # reads the counters just before, reads other words of them than the binning adds to, and
    # row 1's barrier, which this run leaves, has the reset's zero before the reads and writes
    # of every later dispatch. The compaction's transition would not do for the zero: it makes
    # a write visible to reads alone.
    ("hazard-17", [drop_call("ShaderRead", "ShaderWrite"), LAG_BIN, LAG_BIN_END], REPORTED,
     "control-lag-bin", True),
    ("hazard-18", [drop_call("ShaderWrite", "CopySource"), LAG_BIN, LAG_BIN_END], REPORTED,
     "control-lag-bin", False),
]


class PatchMiss(Exception):
    """A patch whose text is not once in its file."""


def read(path):
    with open(path, encoding="utf-8", newline="") as source:
        return source.read()


def write(path, text):
    with open(path, "w", encoding="utf-8", newline="") as out:
        out.write(text)


# Whether a name that does not exist yet is the same name in another case: as the default
# file systems of macOS and Windows take it.
FOLDS_CASE = sys.platform in ("darwin", "win32")


def same_file(path, other):
    """Whether two existing paths are one file, asked of the file system, which on macOS
    and Windows takes a name in any case; never by their spelling."""
    try:
        return os.path.samefile(path, other)
    except OSError:
        return False


def existing(path):
    """`path` with its links resolved, as its nearest part that exists and the names below
    that part that do not."""
    path, tail = os.path.realpath(os.path.abspath(path)), []
    while not os.path.exists(path):
        parent, name = os.path.split(path)
        if parent == path:
            break
        path, tail = parent, [name, *tail]
    return path, tail


def same_name(name, other):
    return name.casefold() == other.casefold() if FOLDS_CASE else name == other


def same(path, other):
    """Whether two paths name one directory: their existing parts one file and the names
    below them the same."""
    (path, tail), (other, other_tail) = existing(path), existing(other)
    return (same_file(path, other) and len(tail) == len(other_tail)
            and all(map(same_name, tail, other_tail)))


def below(path, root):
    """The name of the entry of `root` that `path` is in, `""` for `root` itself, or `None`
    where `path` is not inside `root`; asked of the file system at each existing parent, so
    that neither a link nor another case or spelling hides the checkout."""
    path, tail = existing(path)
    child = tail[0] if tail else ""
    while True:
        if same_file(path, root):
            return child
        parent, name = os.path.split(path)
        if parent == path:
            return None
        path, child = parent, name


def left_out(name):
    """Whether the checkout's entry `name` is one the copies leave out: `target`,
    `.scratchpad` or `.claude`. The copy's ignore reads the name an entry has on disk, so one
    that exists is asked of the file system and one that does not yet is taken as spelt."""
    path = os.path.join(CHECKOUT, name)
    if os.path.exists(path):
        return any(same_file(path, os.path.join(CHECKOUT, kept)) for kept in LEFT_OUT[:3])
    return name in LEFT_OUT[:3]


def copy(out, name):
    """A copy of the checkout in a directory made fresh for it, which no earlier run's files,
    nor a handle Windows still holds on one, can reach."""
    tree = tempfile.mkdtemp(prefix=f"tree-{name}-", dir=out)
    shutil.copytree(CHECKOUT, tree, ignore=shutil.ignore_patterns(*LEFT_OUT), dirs_exist_ok=True)
    # copytree keeps each file's time, and cargo judges a crate fresh by its sources' times
    # alone: the encoder is made newer than any earlier run's build, so that each run, a
    # control too, builds its own and never the last mutant's left in the target directory.
    os.utime(os.path.join(tree, *ENCODER.split("/")))
    return tree


def patch(tree, patches):
    for path, old, new in patches:
        full = os.path.join(tree, *path.split("/"))
        text = read(full)
        if text.count(old) != 1:
            raise PatchMiss(f"the text to patch is not once in {path}")
        write(full, text.replace(old, new))


def drivers(gpu_args):
    """The drivers the gate runs under, as it names its reports."""
    if "--driver" in gpu_args:
        at = gpu_args.index("--driver")
        if at + 1 < len(gpu_args):
            return [gpu_args[at + 1]]
    if sys.platform != "darwin":
        sys.exit("barrier-mutations: on this host the gate takes a driver: pass "
                 "`-- --driver system`")
    return ["kosmickrisp"]


def entry(report, test):
    """The named test's word in the gate's report, or `None` and why there is none."""
    if report is None:
        return None, "no report"
    prefix = f"{PACKAGE} {test}: "
    words = [line[len(prefix):] for line in report.splitlines() if line.startswith(prefix)]
    if len(words) != 1:
        return None, f"{len(words)} entries for {test}"
    return words[0], words[0]


def bitten(marks, test, driver, alone):
    """Whether a process of `test` under `driver` left a mark in `marks`: its patched branch
    dropped a barrier. A run of one driver takes any mark; one of several reads the driver
    from the manifest each mark names, which holds the driver's name on macOS."""
    for path in glob.glob(os.path.join(marks, "*")):
        lines = read(path).splitlines()
        if not lines or test not in lines[1:]:
            continue
        if alone or driver.casefold() in lines[0].casefold():
            return True
    return False


def verdict(report, test, masked, control_passed, bit):
    """The mutant's verdict on the named test's line in the gate's report, and that line."""
    word, detail = entry(report, test)
    if word is None:
        return "NOT RUN", detail
    if word.startswith("FAILED") and "past its deadline" in word:
        return "KILLED", detail
    if not bit:
        return "NOT BITTEN, its test's process dropped no barrier", detail
    if not control_passed:
        return "NOT JUDGED, its control did not pass", detail
    if word.startswith("FAILED"):
        return "caught", detail
    if word == "passed":
        return ("MISSED, as G5 expects" if masked else "MISSED"), detail
    return "NOT RUN", detail


def control_verdict(report, tests):
    """A control's verdict under one driver, and why: it passes where each of `tests`, the
    tests its mutants name, passed, and no canary of the report failed. Another test's
    failure, such as a flaky one of a driver's, says nothing of the barriers its mutants
    drop, and the gate's log names it."""
    if report is None:
        return False, "no report"
    failures = []
    for test in tests:
        word, detail = entry(report, test)
        if word != "passed":
            failures.append(f"{test}: {detail}")
    # A test's entry is `<package> <test>: <word>`, at the start of its line.
    canaries = [line for line in report.splitlines() if line.split(": ", 1)[0] in CANARIES]
    failures += [line for line in canaries if ": FAILED" in line]
    if not canaries:
        failures.append("no canary's entry")
    if failures:
        return False, "; ".join(failures)
    return True, f"{len(tests)} named and {len(canaries)} canaries' entries pass"


def parse(argv):
    if not argv or argv[0].startswith("-"):
        sys.exit(__doc__)
    out, rest, chosen = argv[0], argv[1:], []
    gpu_args = []
    while rest:
        first, rest = rest[0], rest[1:]
        if first == "--":
            gpu_args = rest
            break
        if first == "--run" and rest:
            if rest[0] not in [run[0] for run in RUNS]:
                sys.exit(f"barrier-mutations: no run is named `{rest[0]}`")
            chosen.append(rest[0])
            rest = rest[1:]
        else:
            sys.exit(f"barrier-mutations: unrecognised argument `{first}`\n\n{__doc__}")
    out = os.path.abspath(out)
    under = below(out, CHECKOUT)
    if under is not None and not (under and left_out(under)):
        sys.exit("barrier-mutations: the output directory is inside the checkout, which "
                 "each copy would take in: give one outside it, or under its `target`, "
                 "`.scratchpad` or `.claude`")
    # Cargo names a workspace's crates by their paths within it and judges them fresh by
    # their sources' times, so a mutant built into the checkout's own target directory is
    # what the checkout's next build runs, unrebuilt.
    target = os.path.join(out, "target")
    owns = [os.path.join(CHECKOUT, "target"), os.environ.get("CARGO_TARGET_DIR")]
    if any(own and same(target, own) for own in owns):
        sys.exit("barrier-mutations: `<out dir>/target` is the checkout's own target "
                 "directory, which a mutant's build would leave its crates in: give an "
                 "output directory whose `target` is its own")
    # A mutant's verdict stands on its control's pass, so a chosen mutant brings its control.
    controls = [run[3] for run in RUNS if run[0] in chosen and run[3]]
    runs = [run for run in RUNS if not chosen or run[0] in chosen or run[0] in controls]
    return out, runs, gpu_args


def main():
    out, runs, gpu_args = parse(sys.argv[1:])
    names = drivers(gpu_args)
    os.makedirs(out, exist_ok=True)
    target = os.path.join(out, "target")
    suffix = "-gpu-assisted" if "--gpu-assisted" in gpu_args else ""
    reports = {driver: os.path.join(target, "gpu", f"{driver}-vulkan{suffix}.txt")
               for driver in names}
    rows, failing, passed = [], False, set()
    for name, patches, must_fail, control, masked in runs:
        tree = copy(out, name)
        try:
            patch(tree, patches)
        except PatchMiss as miss:
            shutil.rmtree(tree, ignore_errors=True)
            print(f"barrier-mutations: {name}: {miss}", file=sys.stderr)
            sys.exit(2)
        # An earlier run's report would be read as this one's.
        for stale in glob.glob(os.path.join(target, "gpu", "*-vulkan*.txt")):
            os.remove(stale)
        # An earlier run's marks would be read as this one's.
        marks = os.path.join(out, "marks", name)
        shutil.rmtree(marks, ignore_errors=True)
        os.makedirs(marks)
        log = os.path.join(out, f"{name}.log")
        env = dict(os.environ, CARGO_TARGET_DIR=target, **{MARKS: marks})
        print(f"barrier-mutations: {name} in {tree}", file=sys.stderr, flush=True)
        with open(log, "wb") as sink:
            code = subprocess.run(["cargo", "xtask", "gpu", "--only", "vulkan", *gpu_args],
                                  cwd=tree, env=env, stdout=sink,
                                  stderr=subprocess.STDOUT).returncode
        shutil.rmtree(tree, ignore_errors=True)
        for driver in names:
            path = reports[driver]
            report = read(path) if os.path.isfile(path) else None
            if must_fail is None:
                # The exit status is the whole gate's, under every driver; the report is this
                # driver's. The control is judged on the tests its mutants name, of every run
                # whether chosen or not, so that its verdict does not hang on the choice.
                named = sorted({run[2] for run in RUNS if run[3] == name})
                passes, detail = control_verdict(report, named)
                said = "control passes" if passes else "CONTROL FAILED"
                failing |= not passes
                if passes:
                    passed.add((name, driver))
            else:
                bit = bitten(marks, must_fail, driver, len(names) == 1)
                said, detail = verdict(report, must_fail, masked, (control, driver) in passed,
                                       bit)
                failing |= not (said == "caught" or said.startswith("MISSED"))
            rows.append((name, control or "none", driver, str(code), said, detail))
            print("\t".join(rows[-1]), flush=True)
    with open(os.path.join(out, "barrier-mutations.tsv"), "w", encoding="utf-8",
              newline="") as tsv:
        for row in rows:
            tsv.write("\t".join(row) + "\n")
    sys.exit(1 if failing else 0)


if __name__ == "__main__":
    main()
