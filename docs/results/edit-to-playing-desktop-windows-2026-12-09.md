# edit-to-playing, desktop-windows, 2026-12-09

Criterion 9: from saving a one-line change to the headless binary's report line, both edits of decision 5.9. Threshold: architecture section 22; milestone 1 plan, section 4 and decision 5.9.

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 15 frame workers, the default executor's |
| Commit | `dfd276d15577` |
| Profile | dev |
| Command | `cargo xtask measure --all --no-device`, which ran `cargo run --locked --target-dir ../target -p lactose-app-headless -- 1` |
| Processor idle | 78.2% over the run |
| Local changes | not measured: the loop runs on `HEAD` as committed |
| Loop | in a detached worktree of `HEAD` at `measure/edit-to-playing/tree` under the target directory: one warm build before each site, then 5 one-line edits there, each timed from its save to the report line |
| Edit `sketch_system` | `game/game-sim/src/sketch.rs`, after `counter.0 = counter.0.wrapping_add(1);` |
| Edit `app_function` | `crates/app/src/runtime.rs`, after `let mut builder = Executor::builder();` |
| Copy | the worktree is removed after the run; its target directory, `measure/edit-to-playing/target` under the workspace's, 2.1 GiB, is kept for the next run's warm build |

## Figures

| Figure | Value |
|---|---|
| `sketch_system.runs_s` | 1.70, 2.00, 1.79, 1.74, 2.11 |
| `sketch_system.median_s` | 1.79 |
| `app_function.runs_s` | 2.16, 2.15, 2.19, 2.13, 2.14 |
| `app_function.median_s` | 2.15 |
| `slower_median_s` | 2.15 |
| `copy_target_gib` | 2.1 |
