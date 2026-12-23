# surface-dispatch, creation under metal, apple-m1, 2026-12-23 (a GPU of 8 cores and 16 GiB of memory; read against no criterion)

What a cooked `switch` of 16 and of 128 surfaces costs the frame of `field-500k`, which draws the standard surface alone, and what 1, 16, 64 and 128 surfaces add to the creation of its 58 pipelines, cold and warm, on native Metal and under MoltenVK, over generated surfaces cooked into the engine's shaders with the pinned Slang; and each cook's time and bytes. Threshold: none: the frame is set beside the bound of 0.10 ms by rules fixed before it was read (`tools/xtask/src/measure/dispatch.rs`), and a planner's decision follows the file (milestone 3 plan, section 3; `docs/proposals/artist-surfaces.md`).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | none: the pipelines are made on one thread |
| Commit | `9b33b8af6dd5` |
| Profile | release |
| Command | `cargo xtask measure surface-dispatch --part creation`, which ran `LACTOSE_GPU_SHADERS=target/measure/surface-dispatch/salted-metal-<surfaces>-<round>/shaders cargo nextest run --locked --cargo-profile release --package lactose-app-client --test integration --run-ignored only --retries 0 --no-capture --no-tests=fail -E 'test(=gpu::scene::the_fields_pipelines)'` |
| Load average | 1.92 3.45 7.33 before, 1.98 3.03 6.73 after |
| Device | unreported |
| Driver | Metal, macos 27.2.1's own, `--backend metal` |
| Validation | none: every variable that turns a validator of Metal's on is cleared |
| Machine's memory | 16 GiB |
| GPU's dedicated memory | none, unified |
| GPU's cores | 8 |
| Power source | mains, at each of 32 samples |
| Power and thermal caps | none, at each of 32 samples |
| Power and thermal state | low-power mode off, at each of 32 samples |
| Cold | a start from an empty pipeline cache, with the 32 fragment functions new to Metal and compiled from source, as the client does today: each cold process has a cook with a salt of its own, which reaches every case of the `gbuffer` and `forward` fragment stages. The other stages come from Metal's own per-user cache, which lies under both backends and which one process on the build of one surface fills first, its figures discarded. Architecture section 2 has a metallib and no source compiled at run time; a client built so is not what this reads |
| Warm | a second process of the same build, from the cache the first wrote. `cold.t<T>` and `warm.t<T>` are the means of the two rounds' totals, and `less_one_ms` their difference from 1's |
| Pipelines | 58, one after another on one thread; the switch is in 32 of their fragment functions, the G-buffer's sixteen and the forward's, made from two cooked stages |
| Read against | no bound: no document holds one, and none is proposed. A build that cannot be made is over the bound at its count |
| The cache | a serialised archive, past 64 MiB an error. Metal gives no stage's own time, so the total stands alone. Each archive written leaves at most one directory under the per-user cache's `com.apple.gpuarchiver`, never read or deleted here |
| Carried | to milestone 5: what surfaces that differ between neighbouring pixels cost, whether a sort by surface repays itself (on an RTX 3060-class GPU and on the M1), and this measurement on a discrete GPU under Vulkan |

## Figures

| Figure | Value |
|---|---|
| `cold.t1.creation_ms` | 1063.898 |
| `cold.t16.creation_ms` | 4188.976 |
| `cold.t16.less_one_ms` | 3125.079 |
| `cold.t64.creation_ms` | 13346.273 |
| `cold.t64.less_one_ms` | 12282.375 |
| `cold.t128.creation_ms` | 27264.191 |
| `cold.t128.less_one_ms` | 26200.293 |
| `warm.t1.creation_ms` | 24.411 |
| `warm.t16.creation_ms` | 28.393 |
| `warm.t16.less_one_ms` | 3.982 |
| `warm.t64.creation_ms` | 33.901 |
| `warm.t64.less_one_ms` | 9.490 |
| `warm.t128.creation_ms` | 41.964 |
| `warm.t128.less_one_ms` | 17.553 |
| `gpuarchiver_directories_at_most` | 8 |
| `t1.round1.pipelines.cold.count` | 58 |
| `t1.round1.pipelines.cold.creation_ms` | 1078.861 |
| `t1.round1.pipelines.cold.stage_hits` | 0 |
| `t1.round1.pipelines.cold.stage_misses` | 0 |
| `t1.round1.pipelines.cache_bytes` | 3817796 |
| `t1.round1.cold.seconds` | 1.9 |
| `t1.round1.cold.load_before` | 1.92 3.45 7.33 |
| `t1.round1.cold.load_after` | 1.92 3.45 7.33 |
| `t1.round1.cache_share_of_64_mib` | 5.7% |
| `t1.round1.pipelines.warm.count` | 58 |
| `t1.round1.pipelines.warm.creation_ms` | 23.665 |
| `t1.round1.pipelines.warm.stage_hits` | 100 |
| `t1.round1.pipelines.warm.stage_misses` | 0 |
| `t1.round1.warm.seconds` | 0.6 |
| `t1.round1.warm.load_before` | 1.92 3.45 7.33 |
| `t1.round1.warm.load_after` | 1.92 3.45 7.33 |
| `t16.round1.pipelines.cold.count` | 58 |
| `t16.round1.pipelines.cold.creation_ms` | 4164.835 |
| `t16.round1.pipelines.cold.stage_hits` | 0 |
| `t16.round1.pipelines.cold.stage_misses` | 0 |
| `t16.round1.pipelines.cache_bytes` | 6609172 |
| `t16.round1.cold.seconds` | 5.0 |
| `t16.round1.cold.load_before` | 1.92 3.45 7.33 |
| `t16.round1.cold.load_after` | 1.93 3.43 7.29 |
| `t16.round1.cache_share_of_64_mib` | 9.8% |
| `t16.round1.pipelines.warm.count` | 58 |
| `t16.round1.pipelines.warm.creation_ms` | 31.014 |
| `t16.round1.pipelines.warm.stage_hits` | 100 |
| `t16.round1.pipelines.warm.stage_misses` | 0 |
| `t16.round1.warm.seconds` | 0.6 |
| `t16.round1.warm.load_before` | 1.93 3.43 7.29 |
| `t16.round1.warm.load_after` | 1.93 3.43 7.29 |
| `t64.round1.pipelines.cold.count` | 58 |
| `t64.round1.pipelines.cold.creation_ms` | 13430.862 |
| `t64.round1.pipelines.cold.stage_hits` | 0 |
| `t64.round1.pipelines.cold.stage_misses` | 0 |
| `t64.round1.pipelines.cache_bytes` | 14437076 |
| `t64.round1.cold.seconds` | 14.3 |
| `t64.round1.cold.load_before` | 1.93 3.43 7.29 |
| `t64.round1.cold.load_after` | 1.88 3.34 7.20 |
| `t64.round1.cache_share_of_64_mib` | 21.5% |
| `t64.round1.pipelines.warm.count` | 58 |
| `t64.round1.pipelines.warm.creation_ms` | 34.144 |
| `t64.round1.pipelines.warm.stage_hits` | 100 |
| `t64.round1.pipelines.warm.stage_misses` | 0 |
| `t64.round1.warm.seconds` | 0.6 |
| `t64.round1.warm.load_before` | 1.88 3.34 7.20 |
| `t64.round1.warm.load_after` | 1.88 3.34 7.20 |
| `t128.round1.pipelines.cold.count` | 58 |
| `t128.round1.pipelines.cold.creation_ms` | 27204.012 |
| `t128.round1.pipelines.cold.stage_hits` | 0 |
| `t128.round1.pipelines.cold.stage_misses` | 0 |
| `t128.round1.pipelines.cache_bytes` | 25752548 |
| `t128.round1.cold.seconds` | 28.1 |
| `t128.round1.cold.load_before` | 1.88 3.34 7.20 |
| `t128.round1.cold.load_after` | 1.91 3.21 7.01 |
| `t128.round1.cache_share_of_64_mib` | 38.4% |
| `t128.round1.pipelines.warm.count` | 58 |
| `t128.round1.pipelines.warm.creation_ms` | 42.152 |
| `t128.round1.pipelines.warm.stage_hits` | 100 |
| `t128.round1.pipelines.warm.stage_misses` | 0 |
| `t128.round1.warm.seconds` | 0.6 |
| `t128.round1.warm.load_before` | 1.91 3.21 7.01 |
| `t128.round1.warm.load_after` | 1.91 3.21 7.01 |
| `t1.round2.pipelines.cold.count` | 58 |
| `t1.round2.pipelines.cold.creation_ms` | 1048.934 |
| `t1.round2.pipelines.cold.stage_hits` | 0 |
| `t1.round2.pipelines.cold.stage_misses` | 0 |
| `t1.round2.pipelines.cache_bytes` | 3817796 |
| `t1.round2.cold.seconds` | 1.8 |
| `t1.round2.cold.load_before` | 1.91 3.21 7.01 |
| `t1.round2.cold.load_after` | 1.91 3.21 7.01 |
| `t1.round2.cache_share_of_64_mib` | 5.7% |
| `t1.round2.pipelines.warm.count` | 58 |
| `t1.round2.pipelines.warm.creation_ms` | 25.157 |
| `t1.round2.pipelines.warm.stage_hits` | 100 |
| `t1.round2.pipelines.warm.stage_misses` | 0 |
| `t1.round2.warm.seconds` | 0.5 |
| `t1.round2.warm.load_before` | 1.91 3.21 7.01 |
| `t1.round2.warm.load_after` | 1.91 3.19 6.98 |
| `t16.round2.pipelines.cold.count` | 58 |
| `t16.round2.pipelines.cold.creation_ms` | 4213.118 |
| `t16.round2.pipelines.cold.stage_hits` | 0 |
| `t16.round2.pipelines.cold.stage_misses` | 0 |
| `t16.round2.pipelines.cache_bytes` | 6609172 |
| `t16.round2.cold.seconds` | 5.0 |
| `t16.round2.cold.load_before` | 1.91 3.19 6.98 |
| `t16.round2.cold.load_after` | 1.92 3.17 6.95 |
| `t16.round2.cache_share_of_64_mib` | 9.8% |
| `t16.round2.pipelines.warm.count` | 58 |
| `t16.round2.pipelines.warm.creation_ms` | 25.773 |
| `t16.round2.pipelines.warm.stage_hits` | 100 |
| `t16.round2.pipelines.warm.stage_misses` | 0 |
| `t16.round2.warm.seconds` | 0.5 |
| `t16.round2.warm.load_before` | 1.92 3.17 6.95 |
| `t16.round2.warm.load_after` | 1.92 3.17 6.95 |
| `t64.round2.pipelines.cold.count` | 58 |
| `t64.round2.pipelines.cold.creation_ms` | 13261.684 |
| `t64.round2.pipelines.cold.stage_hits` | 0 |
| `t64.round2.pipelines.cold.stage_misses` | 0 |
| `t64.round2.pipelines.cache_bytes` | 14437076 |
| `t64.round2.cold.seconds` | 14.1 |
| `t64.round2.cold.load_before` | 1.92 3.17 6.95 |
| `t64.round2.cold.load_after` | 1.93 3.13 6.90 |
| `t64.round2.cache_share_of_64_mib` | 21.5% |
| `t64.round2.pipelines.warm.count` | 58 |
| `t64.round2.pipelines.warm.creation_ms` | 33.659 |
| `t64.round2.pipelines.warm.stage_hits` | 100 |
| `t64.round2.pipelines.warm.stage_misses` | 0 |
| `t64.round2.warm.seconds` | 0.6 |
| `t64.round2.warm.load_before` | 2.02 3.13 6.87 |
| `t64.round2.warm.load_after` | 2.02 3.13 6.87 |
| `t128.round2.pipelines.cold.count` | 58 |
| `t128.round2.pipelines.cold.creation_ms` | 27324.369 |
| `t128.round2.pipelines.cold.stage_hits` | 0 |
| `t128.round2.pipelines.cold.stage_misses` | 0 |
| `t128.round2.pipelines.cache_bytes` | 25752548 |
| `t128.round2.cold.seconds` | 28.2 |
| `t128.round2.cold.load_before` | 2.02 3.13 6.87 |
| `t128.round2.cold.load_after` | 1.98 3.03 6.73 |
| `t128.round2.cache_share_of_64_mib` | 38.4% |
| `t128.round2.pipelines.warm.count` | 58 |
| `t128.round2.pipelines.warm.creation_ms` | 41.776 |
| `t128.round2.pipelines.warm.stage_hits` | 100 |
| `t128.round2.pipelines.warm.stage_misses` | 0 |
| `t128.round2.warm.seconds` | 0.6 |
| `t128.round2.warm.load_before` | 1.98 3.03 6.73 |
| `t128.round2.warm.load_after` | 1.98 3.03 6.73 |

## Output

```text
---- t1.round1, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 1078.861
measure: pipelines.cold.stage_hits 0
measure: pipelines.cold.stage_misses 0
measure: pipelines.cache_bytes 3817796
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 1.40s


---- t1.round1, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 23.665
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.07s


---- t16.round1, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 4164.835
measure: pipelines.cold.stage_hits 0
measure: pipelines.cold.stage_misses 0
measure: pipelines.cache_bytes 6609172
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 4.52s


---- t16.round1, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 31.014
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.09s


---- t64.round1, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 13430.862
measure: pipelines.cold.stage_hits 0
measure: pipelines.cold.stage_misses 0
measure: pipelines.cache_bytes 14437076
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 13.83s


---- t64.round1, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 34.144
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.10s


---- t128.round1, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 27204.012
measure: pipelines.cold.stage_hits 0
measure: pipelines.cold.stage_misses 0
measure: pipelines.cache_bytes 25752548
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 27.62s


---- t128.round1, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 42.152
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.11s


---- t1.round2, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 1048.934
measure: pipelines.cold.stage_hits 0
measure: pipelines.cold.stage_misses 0
measure: pipelines.cache_bytes 3817796
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 1.37s


---- t1.round2, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 25.157
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.08s


---- t16.round2, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 4213.118
measure: pipelines.cold.stage_hits 0
measure: pipelines.cold.stage_misses 0
measure: pipelines.cache_bytes 6609172
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 4.55s


---- t16.round2, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 25.773
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.08s


---- t64.round2, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 13261.684
measure: pipelines.cold.stage_hits 0
measure: pipelines.cold.stage_misses 0
measure: pipelines.cache_bytes 14437076
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 13.64s


---- t64.round2, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 33.659
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.10s


---- t128.round2, cold

running 1 test
measure: pipelines.cold.count 58
measure: pipelines.cold.creation_ms 27324.369
measure: pipelines.cold.stage_hits 0
measure: pipelines.cold.stage_misses 0
measure: pipelines.cache_bytes 25752548
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 27.73s


---- t128.round2, warm

running 1 test
measure: pipelines.warm.count 58
measure: pipelines.warm.creation_ms 41.776
measure: pipelines.warm.stage_hits 100
measure: pipelines.warm.stage_misses 0
test gpu::scene::the_fields_pipelines ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.11s
```
