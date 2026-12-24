# Measured results

Bare-metal measurements that CI cannot make, checked in as the architecture requires (section
20). Each measurement writes a short summary and, where it has structured figures, a
machine-readable file, named by measurement, machine and UTC date:

```text
<measurement>-<machine>-<date>.md
<measurement>-<machine>-<date>.json
```

A second file of one measurement on one machine and UTC date keeps the first file's name and adds
a suffix after the date that says what it is: `-run2`, `-run3` and so on for a repeat at the same
commit, `-at-<commit>` for a run at another commit. A repeat of a run at another commit adds
`-run<n>` after its `-at-<commit>`, that file counting as the first. The tool writes every run
under the plain name, so a repeat is run with `--out` into a directory of its own and renamed
when it is checked in; its `Commit` and `Command` rows say what it ran. The row of
`docs/verification.md` that cites such a file says why it was taken.

## The milestone measurements

`cargo xtask measure --all` runs every measurement below and writes its files here;
`cargo xtask measure <name>…` runs the named ones. `--out <dir>` writes elsewhere inside the
repository. The machine is `LACTOSE_MEASURE_MACHINE` where it is set, else the CPU's model name
(`PROCESSOR_IDENTIFIER` on Windows) lower-cased with its other characters run together into
hyphens (the WHISK benchmark's rule, so `apple-m1`).

Every file opens with the header of `docs/plans/milestone-1.md`, section 4: the CPU and
operating system, the core topology the executor detected, the workers used, the commit (with
`-dirty` if a tracked file had changes), the build profile and the exact command, and the load
average before and after the run (on Windows, the processor's mean idle share over it, or why
it has none, for example a run shorter than Windows PowerShell's start and two samples; every
command but `edit-to-playing` builds what it runs before the window opens, so the window holds
the run and not its build). Times are printed and written, never asserted: a file states where
its threshold is, and the reader compares.

The tool cuts a machine's own paths in what a file quotes. The files of milestone 3's record, of 24
December 2026 at `40a579d7`, had two directories cut by hand after the run, `--out`'s to
`.../files` and the build's target directory to `.../target`, in their command, environment and path
lines; no line that holds a figure differs from what the tool wrote.

N, the frame workers of the plan's decision 5.1, follows its section 4: the performance cores
the platform reports or, on a part that reports no core types, its physical cores, at most
eight. `LACTOSE_MEASURE_WORKERS=<n>` sets it instead, and the file's header says so;
`spike-net`'s replays run on the spike's four workers whatever it says, as their header states.

A measurement that is a test is an ignored test of its package's one integration-test target,
`integration` (D150), selected by its module path and run in release by `cargo nextest run
--locked --cargo-profile release --package <package> --test integration --run-ignored only
--retries 0 --no-capture --no-tests=fail -E 'test(=<module>::<test>)'`; it prints each figure
as a line `measure: <name>
<value>`, once, which is what the files carry, so it can also be run by hand with the same
command. `--short` sets `LACTOSE_MEASURE_SHORT`, under which each test cuts its repetitions; a
short run's files end in `-short` and say that their numbers mean nothing.
`--short` cuts nothing of `headless-120` and `edit-to-playing`, whose files it leaves
unmarked. CI runs `--all --short --no-device` by hand only (`.github/workflows/measure.yml`) to
keep the command working on linux-x64 and windows-x64; it keeps the edit-to-playing files,
named for the runner, and discards the rest.

A measurement on a Vulkan device (`extract-50k`, `remote-upload-5k`, `gpu-cost`; `triangle` below)
runs under the driver `--driver` names (`moltenvk`, the default on macOS, `kosmickrisp`, `lavapipe`,
or `system`, the default elsewhere) on the adapter `--adapter` names or the loader's first, with no
layer: the loader's implicit and explicit layer paths are one empty directory, so that no layer the
machine registers loads, and no Metal validation is set. A name chooses the listed device whose
name alone contains it, or the one whose whole name it is where that device is listed before
every other whose name contains it, as a native device is before its D3D12-layered twin where
its driver reports `VK_MSFT_layered_driver`; one that chooses none, two GPUs of one name among
them, is refused before anything runs. A test whose `device.adapter` is not the device chosen,
or that prints none, fails, and its file is not written. Its header adds the device's
identity as `vulkaninfo` reports it under the same environment: the device's name and vendor
and device ids, the driver's name, information and version, the device's and the instance's
API versions, the loader (the pinned SDK's, or the system's with its instance version), the
validation (off), the presentation (none: the run makes no surface, so it has no present mode
or refresh rate), the memory type the ring's `MemoryClass::Upload` gets by
`lactose-rhi-vulkan`'s rule, and the variables set, paths written from the SDK's root or cut to
a file name. A test that hears a message from the device fails. `--no-device` leaves these out
of `--all`; `cargo xtask gpu` runs them short under its validators, figures discarded. With no
`--driver`, `gpu-cost` runs once under each of the host's drivers, MoltenVK and then KosmicKrisp
on macOS, each driver's files named and headed for it (`gpu-cost-moltenvk-<machine>-<date>`).

`triangle` is criterion 1's proof, not a measurement of time: it runs the client binary under
the validators `cargo xtask gpu` turns on, with the pinned layer, on the host's drivers as
`gpu-cost` does, and presents, so it needs an unlocked screen and a display held awake
(`caffeinate -d` on macOS). Its file records each canary's word, the run's `Outcome`, decision
5.10's verdict on the run's output and the criterion, `met` or why not; the measurement fails
where the criterion is not met, after its files are written. On Windows it runs under `--driver
system` with the SDK installed (`tools/xtask/vulkan-layer.toml`). `--short` cuts nothing of it.

`frame-pace` runs the client binary paced with its stamps, no validator on, on the host's
drivers as `gpu-cost` does, and presents as `triangle` does. `--short` cuts its runs to 12 s
and 20 s and marks its files short; its full runs are a minute each. Its reading is
`tools/xtask/README.md`, "frame-pace".

`triangle` and `frame-pace` give the client binary `--adapter <name>` where the command names one, and hold each run
to it: a run that logged no `DeviceInfo` line, or one naming another device, by a name that does
not contain the one asked or, for a whole name, by any other, fails the measurement, and no
figure of it is written: `triangle`'s file keeps that driver's canaries and the run's exit
status, and `frame-pace` writes no file.

`scene-frame` is the proof of milestone 3's criteria 1(c) and 5(b), not a measurement of time. It
cooks the scenes `reduced` and `walkers` and makes `cargo xtask gpu --client`'s two fixed-frame
runs over them, each held to that command's own judgment, under the backend's validators with
their canaries first. **A backend whose canaries were not all heard, or whose two comparisons did
not both hold, has no file**: its figures go to standard error and the command fails, unlike
`triangle`'s, which writes what failed. The binary runs `reduced`'s 600 frames once the region has
loaded; a run that shows no frame before the load is refused, since its frames were not counted
from it. It presents as `triangle` does, and `--short` cuts nothing of it.

It runs on native Metal as well as under the Vulkan drivers. With neither `--backend` nor
`--driver` it runs on macOS on Metal first, then under MoltenVK and KosmicKrisp, each backend's
files named and headed for it (`scene-frame-metal-<machine>-<date>`). `--backend metal` runs it
there alone, on the system's default device, and is refused off macOS, beside `--driver` or
`--adapter`, which name a Vulkan device, and for a measurement with no Metal run. `--adapter` alone
names a Vulkan device, so it leaves Metal out.

`scene-500k` reads the GPU's time for the frame of `field-500k` at each of three stations, on the
backends and in the order `scene-frame` runs on, with no validator. Before a Vulkan driver's frames,
`lactose-rhi-vulkan`'s timestamp tests give the driver's verdict (decision 5.17 of the milestone 3
plan): one that holds both writes inside a lagging dispatch's submit and inside a lagging render
pass's is read so, and any other in the bracket, each write in a submit of its own; `layout.*` holds
what each test said. An in-submit test fails a driver that reads any round of its work more than 3
ms short of the host's time, and says the most any round was short: a driver short by less in every
round holds, so a file read in-submit is read with that figure beside its threshold. The bracket's
tests hold a round to the wider band alone, which takes one of 100 ms up to 22 ms short, and the
file says `held` and no more: a file read in the bracket is read with the rounds those tests print
in the run's output. On Metal a time is the interval from the GPU's start on the frame's first
command buffer to its end on the last. A frame that clears the target and draws nothing is read in
the same layout beside a Vulkan driver's (`floor.*`), and is never subtracted. What a time holds,
and what an `idle` interval does, is the header's **Timed in** row. The field's pipelines are made
first, in two processes: with no cache, and from the cache the first wrote. Cold is cold in the
engine's cache alone: what the driver or the system keeps, such as Metal's per-user shader cache,
lies below it unseen, so a cold time may be a warm one. `<station>.<light>.gpu_ms` is every timed
frame's time in the frames' order. Under MoltenVK and KosmicKrisp a file's first line says that it
is read against no criterion.

**`scene-500k` writes no file where its reading can't be trusted**, and says why: a machine on
battery, a sample of its power or its heat that could not be read, a cap of power or heat the first
sample did not show (one there from the start, a low-power mode among them, is stated and not
refused, and so is the load), a machine that slept or whose clock was set during the run (the wall
clock and the steady one parting by more than 2 s), a frame that read no time (on Metal, one another
submit's interval overlapped), or a driver whose bracket does not hold either. A reading that misses
its threshold is written. A refusal leaves an earlier run's files of the same name where they are,
and names them.

The header of a milestone 3 file adds what a GPU's figure is read beside
(`docs/plans/milestone-3.md`, section 4): the machine's memory, the GPU's dedicated memory (none on
an Apple part, whose memory is unified), an Apple GPU's core count, a discrete GPU's power limits,
driver, maker's performance mode and which GPU drives the panel; and the state the run was made in,
the power source, the active caps of power and heat, the low-power mode, and a discrete GPU's draw,
power limit, clocks, performance state and temperature, sampled before and after it and, on a
discrete GPU, every five seconds through it. A fact that cannot be read is `unread`, never a guess.
The maker's mode is read in the maker's own tool alone, and `LACTOSE_MEASURE_MAKER_MODE=<name>`
gives it. The first line names an Apple part's core count and memory, or says that a discrete GPU is
a stand-in, with the part and its power limit. That limit was read before the run. One that moved
before the first sample, or at a sample that shows no power cap, refuses nothing and is in the
**Power and thermal state** row alone, so a criterion's file is read with that row's limits against
the first line's.

`surface-dispatch` is made in four parts, which `--part <name>` runs one at a time and which run in
this order without it: `cooks`, `warm-up`, `frames` and `creation`. On the M1 they fall in different
holds: the cooks load every core, and the frames want a quiet machine. Each part but the warm-up,
which prints and writes nothing, writes files named for it and for its backend
(`surface-dispatch-frames-metal-<machine>-<date>`). The frames are read on builds the warm-up has
had Metal compile, since their test makes its pipelines inside a job that 20 seconds abort, and each
cold creation needs a cook no process has had, so a second `creation` follows a second `cooks`.
**Unlike `scene-500k`'s, a set of frames that is no reading is written**, with `set.outcome` saying
that it is discarded and why, and the command then fails, before the creation where no `--part` was
given (`--part creation` then makes it from the same cooks): a repeat goes into a directory of its
own by `--out` and is checked in as a `-run<n>`. The frames' and the creation's files name the
commit their builds were cooked at (`Builds cooked at`). Not read: what surfaces that differ between
neighbouring pixels cost, whether a sort by surface repays itself, and this measurement on a
discrete GPU under Vulkan. The decision on `docs/proposals/artist-surfaces.md` says whether any is
owed.

`rhi-conformance` is criterion 2's record, not a measurement of time: it runs the gate's Vulkan
step, `cargo xtask gpu --only vulkan`, on the host's drivers as `gpu-cost` does, and again under
GPU-assisted validation on each driver that takes it (not MoltenVK), and writes each run's report
from the target directory as `rhi-conformance-<driver>[-gpu-assisted]-<machine>-<date>.md`, under a
header of its own, and a file of the same name an earlier run left is removed first. It fails where
the gate does, after its file is written, or with none where the gate wrote no report. `--short`
cuts nothing of it, and `--all` runs it last.

| Measurement | What | Run | Threshold |
|---|---|---|---|
| `tick-100k` | The median step of the 100k scene on one frame worker and on N (the performance cores, at most 8), S = (N·T_N − T₁)/(N − 1) and S + (T₁ − S)/8; the scene's parameters and the world hash after the last tick | `lactose-sim`, target `integration`, `cost::cost_of_a_tick_at_100k_rows` | Criterion 1: architecture section 22; `docs/plans/milestone-1.md`, section 4 and decision 5.1 |
| `physics-phase` | The sync, step and write-back spans of 100k rows with 2,000 awake bodies, a floor and 50,000 fixed boxes on Rapier, on N frame workers | `lactose-app`, target `integration`, `cost::cost_of_the_physics_phase_at_100k_rows` | Criterion 4: architecture section 22; the plan, section 4 |
| `composed-tick` | The `tick-100k` scene with the 2,000 bodies on Rapier beside it, on one frame worker and on N | `lactose-app`, target `integration`, `cost::composed::cost_of_the_composed_tick` | None: recorded beside criteria 1 and 4 (the plan, section 4) |
| `reload-100k` | The full diff of a 100k-row region reloaded in place, bodies on Rapier (D124): the reload tick's step and sync spans against a normal tick's | `lactose-app`, target `integration`, `cost::cost_of_a_100k_reload` | None: recorded (`docs/verification.md`) |
| `region-cycle` | One region of 100,000 cooked rows, each with the `Transform` and the `MeshInstance` a field scene's rows carry, unloaded and reloaded sixty times by an anchor that moves out past the release radius and back, in an `Anchored` headless world the test holds over the asset store, with fifteen pinned neighbours of 1,000 rows. A thousand rows have each change an unload writes a record of (`records.*`), a component changed counted apart from one added. Each cycle, each call alone on a background worker, over that cycle's own export: the unload's diff and its section (`unload.from_export`, `unload.encode_section`), the reload's decode, `stage` and `bundle` (`reload.*`), and the baseline's decode (`loader.region_baseline.*`); then the step that lets the region go and the one that takes it back, and each from the anchor's move to its end in whole ticks (`*.whole`), beside a step that does neither (`quiet_step`); the hash over every loaded region and over the one (`hash.*`). Each spread is the median, the P99, the worst and the first cycle's. The baseline's bytes cooked and resident; the overlay's bytes, whole-component as the unload wrote it and field-level as `SetField` records the test encodes, for one field of the component changed and for both, each compressed and not, the session keeping the records decoded, which is more than either and under no budget; the driver's longest `hold` and `release`; `pinned` alone; the lookups `newest`, `get` and `pinned` of two threads through twenty more cycles and through as many still steps (`lookup.*`); and each kind's longest loader's call with the cooked bytes it was given (`loader.*`) | `lactose-app`, target `integration`, `cycle::cost_of_a_region_cycle` | None: recorded (`docs/plans/milestone-3.md`, section 4; `docs/verification.md`) |
| `bone-bodies` | 200 characters with a Rapier body on each bone, against the same characters without | `lactose-app`, target `integration`, `cost::cost_of_bone_bodies_on_rapier` | None: recorded (the plan, section 4, "Bodies' cost per tick") |
| `prediction-slot` | The take and the restore of one prediction slot on the spike's thrown scene among 59 unclaimed bodies, so that five fixed colliders and 59 proxies make the 64 D139 admits, its bodies on Rapier, by part (world, physics, record; the criterion reads the world and physics snapshots, `snapshot_us`, and `restore_us`), and the slot's size. `restore_us` and `record_us` are each the median of 200 rounds; `snapshot_us` is the sum of the world and physics snapshots' medians, and `take_us` adds the record's; the `ring_bytes` times are one call each. The criterion is read at that sum, which bounds no single take | `lactose-app`, target `integration`, `spike::cost_of_a_prediction_slot` | Criterion 5: architecture section 22; the plan, section 4 |
| `rollback-seven-ticks` | A rollback that restores a slot and re-simulates seven ticks on the same scene | `lactose-app`, target `integration`, `spike::cost_of_a_seven_tick_rollback` | Criterion 7, recorded: architecture section 22; the plan, section 4 |
| `spike-net` | The netcode spike's four scenes, ten minutes of ticks each, under the clock script and on the server's clock: the correction rate, the largest absorbed difference per kind, rollback cost per tick, divergence and the rest of each replay's report, as `<scene>.<clock>.<key>`, and each replay's seconds from its first line of output to its report, `<scene>.<clock>.wall_s`. The claim on approach is not one of them. Each replay counts its server frames in which a loaded region is not `Simulated` or the spike's region is not loaded, `server_frozen_ticks`, and the most fixed colliders and proxies its prediction world held, `prediction_fixed_and_proxies`; the measurement fails, writing no file, unless every replay's first is 0, so that no rate counts a server-`Frozen` region's corrections (architecture section 9.4), and its second at most 64 (plan decision 5.5). The header states both. A short run replays the dynamic capsule alone, on each clock. Milestone 4's baseline is `spike-net-apple-m1-2026-11-16.md`, re-taken at `8941997`, not the file of 15 November, whose kinematic character's rollback figure under the clock script does not repeat (`docs/verification.md`, row 163) | `lactose-app`, target `integration`, the eight `spike::ten_minutes_of_` tests named for a scene and a clock, one `cargo nextest run` each, in turn | Criterion 7, recorded: architecture section 22; the plan, section 4 |
| `sim-skeleton` | The sim skeleton of 200 characters: (a) evaluation, (b) the stage with and without it, (c) bone bodies on the test backend | `lactose-anim`, target `integration`, `cost::the_sim_skeleton_budget` | Criterion 6, figure (b): architecture section 22; the plan, section 4 |
| `whisk` | Milestone 0's WHISK benchmark: `cargo bench -p lactose-task --bench whisk`, which writes its own `whisk-<machine>-<date>` pair, moved here | the benchmark | `crates/task/README.md` |
| `headless-120` | `cargo run -p lactose-app-headless -- 120`, dev profile, and the world hash it prints | the binary | None: its hash on x86-64 equals the M1's at the same commit (the plan, section 4) |
| `edit-to-playing` | From saving a one-line change to the report line of `cargo run -p lactose-app-headless -- 1`, dev profile, warm build, median of five edits, at each of decision 5.9's two sites: the sketch game's system in `game/game-sim/src/sketch.rs` (in the binary's own crate until lane `sketch` moved it, D152) and `start_executor` in `crates/app/src/runtime.rs`; the criterion reads the slower | `cargo` in a copy of the tree | Criterion 9: architecture section 22; the plan, section 4 and decision 5.9 |
| `extract-50k` | Extract's pass over 100,000 rows with a `Transform` and a mesh in four archetypes and sixteen regions, 50,000 moved by a kernel every tick and 5,000 presented with an `extracted` component, one in twenty of the moved and one in twenty of the rest, their keys alternating between the two presented archetypes so that no chunk order is key order (D157, D164): one tick, then `Simulation::run_passes` with extract alone, the median of 60 passes after a full one, on N workers, writing the device's ring and the snapshot (`device.pass_us`, criterion 4's figure), the ring alone and the snapshot alone (their parts by difference, signed, so noise larger than a part shows below zero), the first and the ring alone on one worker (`device.w1.pass_us`, `device.w1.ring_alone_us`), and the ring alone's time a moved row at one worker (`device.w1.dirty_row_ns`); the same on null (`null.*`). The count is D164's (`presented.chosen_by`). On null two arms are printed beside on N workers and not judged (`beside.judged`): the snapshot's part at 10,000 presented rows (`null.p10000.*`), and its part of a pass that sorts, one presented row that does not walk despawned and another spawned in its region every tick (`null.sorting.*`), each the pass less the ring alone over the same world; each pass is timed inside its bounded future. Each pass ends with an empty submit that signals its timeline value; a wait for a free region is outside the time and counted (`*.region_waits`) | `lactose-app-client`, target `integration`, `extract::cost_of_extract_at_50k_dirty_rows`, on a device | Criterion 4: the median on the device at most 1 ms (`docs/plans/milestone-2.md`, section 4); verification row 16 |
| `remote-upload-5k` | 5,000 slots of `lactose-net-host`'s interpolation buffer, a writer thread of class `Network` pushing every slot at 30 Hz; each frame, paced at 144 Hz by a timer for ten seconds, one job: `sample_batch` at two send intervals behind the newest state, the conversion to render space and the write to the device's ring through `lactose-presentation`'s `upload`, each part timed (`frame`, `batch`, `convert`, `write`: P50, P99, worst); then `prepare` and an empty submit. Each job first times a fixed chain of dependent multiply-adds (`calibration.chain_steps`, `calibration.*`), and each frame is classed by its chain against the run's fastest (`calibration.fastest_us`): `full` under 1.25 times it, `reduced` under twice, `half` at twice or over, bands relative to that chain and not to a core's rated clock; each band's frames, share and part medians (`band.<band>.*`). Each job reads the class of the core it began on and the one it ended on (`lactose_task::current_core_class`), and the frame's spread, the share and the bands are given again over the frames that began and ended on a performance core (`performance.*`) and over the rest (`rest.*`), with the frames in each placement (`placement.*`). After the runs a numbering probe, a `Background` thread on every logical CPU, times the chain beside them, and the fastest chain on each class of core is given with their ratio and whether the efficiency class's is at least 1.05 times the performance class's (`calibration.fastest_us.<class>`, `calibration.probe.*`, `calibration.numbering_ratio`, `calibration.numbering`): a check that catches a swap of the classes and a tie, not every wrong map. The test runs in the foreground task role, which its file reads back (`task_role`). The same frames run back to back with no timer as a control (`unpaced.*`), and a run whose control has under half its frames `full` is flagged (`calibration.flag`): a fastest chain the control cannot hold, not a run slowed throughout, which no band read against the run's own chains can tell. With the reads a write overlapped, so retried (each counted once), and their share of all reads, the buffer's bytes, and the frames started a period late | `lactose-app-client`, target `integration`, `upload::cost_of_the_remote_upload_of_5k`, on a device | Criterion 5: 1 ms for the median of the paced frames that began and ended on a performance core, every frame on a machine with one class of core, with their share, and no verdict with under a tenth of them or with the numbering flagged; their P99 over 2 ms a finding (`criterion.reads`, `criterion.judges`; `docs/plans/milestone-2.md`, section 4; D164); verification rows 19 and 102 |
| `record-stall` | The composed tick of `composed-tick` (100k rows, 2,000 awake bodies on Rapier) stepping on N workers beside the client binary's render side recording frame after frame on null, each record one `run_job` from its start to `draw`'s return, at a physics reservation of one frame worker and of two (the solver pool N less it): the record's P50, P99 and worst, and its start wait's from `run_job`'s call to the job's start (`*.start_wait_*`), beside the physics phase (from the first entry into `physics_api::sync`, `step` or `write_back`, read from the executor's node spans and `lactose-ecs`'s system spans by name, to the last exit), beside the rest of the tick, and with no tick, and the physics phase's and the tick's medians, the tick timed inside its bounded future. And the gate's wake, from `lactose-task`'s debug spans `open_gate` and `park` (D165, D162): for each frame worker parked across an opening of the gate at the step's `block_in_place`, in the idle protocol or on a scope's latch, the time from the opening's start to its `park` exit (`*.gate.wake.*`, with `*.gate.wakes_idle` and `*.gate.wakes_latch`), the opening's own length on the opener's side (`*.gate.opening.*`), which bounds no wake, for the openings after which a worker that was parked took the record's next job that job's start from the opening's start and its start wait, with their count, median and worst (`*.gate.parked_took*`; the first is mostly the test thread's own loop to its next `run_job` call, the second the gate's), and the count of the openings after which a worker that was awake took it (`*.gate.awake_took`); no figure of under 100 samples gives a P99. Every tick asserts an `open_gate` span and each reservation `park` spans. 360 ticks at each after 10 of warm-up. On Windows the gate's rows are the `SetEvent` item (D162), not yet taken there | `lactose-app-client`, target `integration`, `stall::the_record_beside_the_physics_phase` | None: recorded; `RECORD_RESERVATION` is read from it (`docs/plans/milestone-2.md`, section 4 and decision 5.16; verification row 21) |
| `io-pool` | The client's IO pool under `memory-m3`'s first walk: `field-500k`, meshes and blocks alone, in one raw pack, one region pinned, a player who joins and crosses sixteen borders, the client's driver and render side on null, stepped at the tick's pace on N workers. Nine arms, run in order and again in reverse (`arm-<n>.pass-<p>.*`, both passes together `arm-<n>.*`), each with a pool, a store and a world of its own: 1 to 3, one, two and four threads over a fresh copy of the pack in no cache; 4 to 6, the same over the pack in memory; 7, four threads of no scheduling class, cold; 8, four of their class, cold, beside a process that reads another copy past the cache again and again; 9, as 8 with no class. The steps begun while a region was still to be drawn (`load_frame`) and the rest (`quiet_frame`), and those beside a pool thread's read (`read_frame`, its 90th percentile at the borders what the size's rule reads), the first and the last for the join and the borders apart; from the join and from each border to every region drawn (`drawn.*`), and from the join to every region in the driver's frames (`entered.join_us`, which the files of 23 December 2026 do not hold); each read's wait in the queue and its time on the thread (`read_wait`, `read`); one small read and one replace of 1 MiB by another caller behind the join's reads and on a quiet pool (`caller.*`); the reads and bytes of the join and of each border (`load.*`); whether a cold arm was shown cold (`pack`), its large reads at least three times the warm arm's at the median; and what the run answers to each rule of the test's text (`rule.*`), which stands only where two runs an hour apart agree. The cold arms are macOS's: elsewhere they say why they are not read | `lactose-app-client`, target `integration`, `io_pool::the_walks_reads_by_pool_and_class` | The rules of its test's own text (`docs/verification.md`, `Client IO pool size` and `Utility QoS and IO on Apple`; D173) |
| `triangle` | Milestone 2's criterion 1. Under each driver, first each canary of the layer's core, synchronisation and thread-safety validation in a process of its own (`canary.<test>`), and under MoltenVK Metal's shader validation's through the driver and API validation's through `tools/xtask/metal/pipelines.swift` (`canary.metal_api`); then the client binary, built in release, in its fixed-frame mode for 600 frames, seven instances, its last frame's offscreen target read back and held to the CPU reference, under the same environment (`run`, the exit status). The figures are the binary's `Outcome`: the frames, the split of those that drew between queued (`drew`), `held`, `shed` and `dropped`, which is one run's, `busy`, the validators' `messages`, the comparison's `counts.drawn`, `counts.clear` and `counts.margin`, and `surely`, each slot's pixels surely its colour; beside them the messages and driver lines decision 5.10's rule read (`validator_messages`, `driver_lines`) and `criterion` | `target/release/lactose-app-client --shaders <cooked> --cache <dir>/pipeline-cache.bin [--adapter <name>] --fixed 600 <dir>/dump`, once under each driver, beside the canaries' test binaries of `lactose-rhi-vulkan` | Criterion 1: exit 0, no pixel outside decision 5.1's margin wrong, each canary heard, no other message, nothing logged at warn or above, and under Metal's validation both banners (`docs/plans/milestone-2.md`, section 4; decision 5.10) |
| `gpu-cost` | Through `lactose-rhi-vulkan`, validators off: 10,000 indexed draws of one triangle each into a 512 × 512 target, as 10,000 draws, as one multi-draw of 10,000 records (where the device offers it) and as one indirect draw of one record over the compacted index buffer, the way architecture section "Draw submission" draws a pipeline; each way 50 rounds after one discarded, the record on a thread named `record` and the submit on the test's, each one's time (P50, P99, worst) and thread apart (`<way>.record_*`, `<way>.submit_*`, `<way>.record_thread`, `<way>.submit_thread`), and the GPU time between two timestamps, each in an encoder submitted alone on either side of the pass's submit and each submit waiting on the one before, the layout `lactose-rhi-vulkan`'s device test holds to a lagging render pass under both M1 drivers (`<way>.gpu_*`, with `<way>.gpu_past_host_rounds`, the rounds whose GPU time passed the host's round trip); the pair reads the pass with the queue's handoffs between the three submits, which `clear.*`, the render pass with its clear alone, reads by itself; read by the queue's valid bits (`timestamps.valid_bits`); a queue with none says so (`timestamps.gpu_time`) and gives host time alone. Then 96 pipelines three ways, each with its time per pipeline and the stage hits and misses the device counted (`<way>.stage_hits`, `<way>.stage_misses`): source-cold, 96 pairs of entries of one source the run writes and cooks before the test, each folding a link-time constant salted for the run (`source_cold.salt`) into its own literal; specialisation-cold, `shaders/measure/cost.slang` under 96 values of a specialisation constant salted for the run from 32 bits of `RandomState`'s hasher (`specialisation_cold.salt_source`), used whole by both stages; cold means cold in the Vulkan pipeline cache and new to Metal's per-user shader cache below it only as the values are unlikely to have been drawn before (`cold.means`); and from a reloaded cache, the second device started from the first's `pipeline_cache` bytes (`reloaded.cache_bytes`) making the second set again. The engine's shaders and the salted source are cooked before the run, each driver's source under its own salt | `lactose-app-client`, target `integration`, `gpu::cost_of_draws_and_pipelines`, on a device, once under each driver | None: recorded (`docs/plans/milestone-2.md`, section 4 and decision 5.7; verification rows 15 and 34) |
| `frame-pace` | The client binary shown and paced by its timer root, each frame and present call stamped (`crates/app-client/README.md`, "Stamps"): a real-time run, then where the swapchain reports display times and the display's rate is read (on macOS alone) the floor run, frames a thousandth slower than half the display's rate (rounded down to whole thousandths), swept across the refresh and made again from the fitted refresh where it swept fewer than twice, and on Windows the real-time run minimised. Each run's lateness of the first tick, split into the timer's wake and the engine's start and read at its P99, `Shown::frame`'s time, the outcomes and `behind`, the record, its width and longest job, the submit, those that began during a present's driver call, and the hold, the present call's parts at P50, P90 and P99 (its waits, none for its own submit, the acquire, the record, the driver's call and the rest), `waiting` and the count not yet displayed, and the latch's age at the return and at the display, with the latches' phase against the refresh; the display's rate and its source, the fitted refresh, the sweeps and D162's bounded grid test; the flag and D162's four readings (`tools/xtask/README.md`, "frame-pace") | `target/release/lactose-app-client --shaders <cooked> --cache <dir>/pipeline-cache.bin [--adapter <name>] --seconds 60 [--time-scale <n>] [--minimised] --stamps <dir>/<run>.stamps`, once under each driver | None: recorded; the lateness read against D144's 1 ms on Windows and D156's 50 µs on macOS (`docs/plans/milestone-2.md`, section 4, row `frame-pace`; D162) |
| `scene-500k` | Milestone 3's criteria 2 and 3. `field-500k`, 144 regions of 500,000 instances with 50,000 moving, cooked, packed and streamed through the asset store, drawn at 2560 × 1440 with the M1's profile. First, each station's frame read back and held to the host's (`<station>.triangles`, `.instances`, `.within_a_margin`, `.drawn_otherwise`, `.verdict`), with the light bins' largest count and those of more than 31 under 256 lights; the lit target's and the G-buffer's bytes a pixel, and each transient's memory (`memory.*`: memoryless, or its place in the frame's block). Then for each station with no light and lit by 256: ten seconds of frames, and the sixty after them, each frame's GPU time, the time from its submit to the next one's less that, and the host's preparation of each (`<station>.<unlit\|lit>.*`). On Metal a thread fills the interval between two frames with small dispatches, which hold the GPU's clock (`fillers.*`). After the last frame, the cull's high-water marks (`marks.*`): for the entry table, in entries, and for each pipeline with a range of the compacted buffer, in triangles, the capacity, the most any frame of the run drew, untimed ones too, and what was turned away; `pipeline_<n>` is `Pipeline::index`, 1 for alpha-tested plus 2 for two-sided. Beside them the pipelines cold and warm (`pipelines.*`) | `lactose-app-client`, target `integration`, `gpu::scene::the_fields_frame_at_each_station` and `gpu::scene::the_fields_pipelines`, on a device, once on each backend | Milestone 3's criteria 2 and 3: the median of the sixty frames with no light at each station, 4 ms on the M1 on Metal and 2 ms on an RTX 3060-class GPU on Vulkan (`docs/plans/milestone-3.md`, section 4) |
| `scene-frame` | Milestone 3's criteria 1(c) and 5(b). On each backend, first its validators' canaries (`canary.*`: the pinned layer's and, under MoltenVK, Metal's; on Metal, API and shader validation's); then the client binary, built in release, in its fixed-frame mode, once over the cooked scene `reduced` and once as the walk over `walkers`, whose 256 characters stand on cooked terrain, its last frame read back and held to the host's. For each run, under its scene's name: how it ended (`run`), the frames and those before and from the region's load (`frames_before_the_load`, `frames_from_the_load`) or from the join (`joined_at_frame`, `frames_from_the_join`), the packs mounted, the pixels compared and those within the margin of an edge, the greatest difference in a channel, the instances held or the characters and the vertices with the greatest difference in units of each one's bound, and the validators' messages | `lactose-app-client`, its binary | Milestone 3's criteria 1(c) and 5(b): both comparisons hold, or no file is written (`docs/plans/milestone-3.md`, section 4) |
| `memory-m3` | What the client holds of host and device memory in three worlds that stream from packs on disk, offscreen at 2560 × 1440, each in a process of its own that cooks nothing: `field-500k`, one region pinned, then a player who joins and crosses the sixteen region borders of a closed square; `walkers`, on the terrain, with all sixteen regions and the crowd walking; `streaming`, one border crossed, then a row whose move widens a region, which is released and admitted again. Read each time the driver is settled (`<world>.readings`): the allocator's bytes by `AllocTag` with a sampler's peak between readings (`tag.*`), and the quotient over the regions loaded and one more; the store's resident and in-flight bytes and its peaks (`asset.*`), and the cooked bytes of each kind held at `Asset`'s peak; each kind's longest loader's call in the run (`loader.*`) and its heap alone over its largest asset (`kind.*`); the renderer's pools and their peaks (`pool.*`, `compacted.*`), the terrain's (`terrain.*`), and the highest static slot a region ended at (`static_slots.highest`); one device's set, which no content changes (`device_set.*`); and the regions admitted, released, loaded and let go. On native Metal the process's footprint and most resident bytes, from the system's tool; elsewhere the file says why not. Each world runs under the budgets the client's binary sets, and its scene under the client's ceiling; nothing is refused, and each budget stands beside the figure it is read against (`<figure>.budget`) | `lactose-app-client`, target `memory`, `field_500k_streams_about_one_player`, `the_walkers_cross_their_terrain` and `a_migrant_widens_a_region_of_streaming`, on a device, once on each backend | None: recorded, for milestone 3's budgets (`docs/plans/milestone-3.md`, section 4; `docs/verification.md`) |
| `surface-dispatch` | The two figures the artist surfaces' dispatch turns on: what the presence of a cooked `switch` costs the frame of `field-500k`, which draws the standard surface alone, at 1, 16 and 128 surfaces, and what 1, 16, 64 and 128 add to the creation of its 58 pipelines. The surfaces are generated (`tools/xtask/src/measure/surfaces.rs`), seeded, each of three to six fragments of arithmetic in a sequence of its own, a smaller set the start of every larger one, and written into a copy of `shaders/` cooked with the pinned Slang. `cooks` holds each build's cook time (`<build>.cook_seconds`), its bytes in the three targets, the cases of the largest `switch` of the two stages that hold it, and a generated case's size in lines of MSL and in SPIR-V instructions; `frames` a backend's set, every process with its load and its unlit and lit medians (`p<n>.t<T>.*`), and on Metal each cost (`t<T>.<station>.cost_ms`), the noise and each outcome by the rules written into `tools/xtask/src/measure/dispatch.rs` before any figure was read; `creation` the totals cold and warm, the stages' hits and misses and the cache's bytes against Metal's 64 MiB. No generated surface is drawn, so what one costs is read by nothing here | `lactose-app-client`, target `integration`, `gpu::scene::the_fields_frame_at_each_station` and `gpu::scene::the_fields_pipelines`, each process given another build's cooked shaders, on native Metal and under MoltenVK (`system` off macOS; KosmicKrisp where `--driver` names it) | None: the frame's cost is set beside 0.10 ms, and a planner's decision follows the file (`docs/plans/milestone-3.md`, section 3; `docs/proposals/artist-surfaces.md`) |
| `rhi-conformance` | Milestone 2's criterion 2. Every device test of `lactose-rhi-vulkan`, `lactose-render-graph`, `lactose-renderer` and `lactose-app-client` in a process of its own under the pinned layer, the validators' canaries first, judged by decision 5.10's rule. The header names the adapter; the device, the driver and the API versions as `vulkaninfo` reports them under that driver's measured environment, with no layer, and the loader, the pinned SDK's by its version or the system's with the instance version `vulkaninfo` reports; the device as `DeviceInfo` reports it; and the layer's version with the validators' settings; then the cases run, each with its verdict, the capabilities the device reports, each canary's message, and the count of other messages by source (`Validation` and `Driver` through the debug messenger, and the driver's or Metal's own log). Paths are written from the SDK's root, relative to the repository, or from `~` | `cargo xtask gpu --driver <name> --only vulkan [--gpu-assisted]` | Criterion 2: every case passes or skips for a reason it names, each canary is heard, no other message (the plan, section 4; decision 5.10) |

`edit-to-playing` never touches the developer's tree: it registers a detached worktree of
`HEAD` under `target/measure/edit-to-playing/tree`, edits and builds there with its own target
directory beside it, and removes the worktree however the run ends (a killed run's is removed
by the next). The uncommitted changes of the developer's tree are not in the copy, so the
command measures `HEAD`. The copy's target directory is kept for the next run's warm build;
its size, a dev build of the headless binary, is the file's `copy_target_gib` figure, and
deleting it costs the next run one cold build.

Run on a quiet machine: the numbers are wall-clock.

## Other files

| Benchmark | Command | Thresholds |
|---|---|---|
| Scalar precision (`scalar-precision-<machine>-<date>.md`) | The probe crate the file carries (manifest and source; the lock file is not carried, so pin the versions the file lists), built outside the workspace: `cargo build --release --manifest-path <probe>/Cargo.toml` from the repository root, then `<probe>/target/release/scalar-probe` | Architecture section 16; `docs/plans/milestone-1.md`, decision 5.4 |
| The spike's wake (`spike-wake-<machine>-<date>.md`) | Milestone 0's spike, as the file says | The file |
| The RHI spike (`spike-rhi-<machine>-<date>.md`) | A throwaway program outside the repository, never committed; the file names its hash, the SDK, MoltenVK and macOS versions, the environment and the commands | `docs/plans/milestone-1.md`, decision 5.10; D139 |
| A cooked switch of surfaces (`spike-surface-dispatch-<machine>-<date>.md`) | Written by hand from `surface-dispatch`'s files, which it names: each outcome in the rules' words, both sets of frames, and the emitted code of a probe outside the repository, with the probe and its commands | None: read against no criterion; `docs/plans/milestone-3.md`, decision 5.21 |
