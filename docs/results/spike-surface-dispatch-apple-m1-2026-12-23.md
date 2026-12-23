# A cooked switch of surfaces, Apple M1, 2026-12-23

The milestone 3 plan's `surface-dispatch` lane (section 3, decision 5.21;
`docs/proposals/artist-surfaces.md`; the row "Artist-defined surfaces behind fixed pipelines" of
`docs/verification.md`). It reads two figures: what the presence of a cooked `switch` of 16 and of
128 surfaces costs a frame that draws the standard surface alone, and what 1, 16, 64 and 128
surfaces add to the pipelines' creation. The rules of the outcome were committed before the first
run, in the module documentation of `tools/xtask/src/measure/dispatch.rs`. This file states each
outcome in their words. It adopts nothing, declines nothing and recommends nothing.

Read on an Apple M1 (macOS 27.2.1) on mains power, on native Metal and under MoltenVK 1.4.2.
KosmicKrisp was not timed. The cooks ran at `4c9831d1` and everything after them at `9b33b8af`,
which differs from it in two READMEs alone, `tools/xtask/README.md` and
`crates/app-client/README.md`. A later run's files say so themselves, in the row "Builds cooked at",
which these were made before.

## Outcome

- **Nothing competes with the switch**, so no arm wins or loses: the emitted code, the proposal's
  rule and the plan's decision 5.21 give it the dispatch. The pinned Slang made no function table
  for either target (below).
- **The frame, on Metal**, from the second of two sets, the one with the smaller n; n = 0.048 ms:

  | Surfaces | Station | c(T), ms | The cost | Against 0.10 ms |
  |---|---|---|---|---|
  | 16 | `near` | 0.179 | real | over |
  | 16 | `far` | 0.342 | real | over |
  | 128 | `near` | 0.458 | real | over |
  | 128 | `far` | 0.788 | real | over |

- **The frame, under MoltenVK**: held to nothing. Its medians are below.
- **The creation of the 58 pipelines**, the mean of two processes in ms, against no bound: no
  document holds one, and none is proposed.

  | Surfaces | Metal cold | less 1's | Metal warm | less 1's | MoltenVK cold | less 1's | MoltenVK warm | less 1's |
  |---|---|---|---|---|---|---|---|---|
  | 1 | 1,064 | | 24.4 | | 989 | | 41.8 | |
  | 16 | 4,189 | 3,125 | 28.4 | 4.0 | 3,762 | 2,773 | 41.3 | -0.5 |
  | 64 | 13,346 | 12,282 | 33.9 | 9.5 | 12,005 | 11,017 | 51.4 | 9.6 |
  | 128 | 27,264 | 26,200 | 42.0 | 17.6 | 24,915 | 23,927 | 66.5 | 24.7 |

- **A build that cannot be made**: none. No process was killed, and no compiler refused a stage.
- **A set discarded, run again or not read**: none was discarded. Metal's first set stood with
  n = 0.079 ms, above 0.03 ms, so the set was run once more. The second's n is above 0.03 ms too;
  the rule runs a noisy set again once.

## What the frame's figure is

No generated surface is drawn: `Renderer::admit` refuses every surface but zero, and this lane
leaves that. The figure is for arithmetic cases, `SurfaceInput` as it is, and the drawn surface at
case 0. Cases that sample, a wider `SurfaceInput`, or a later case may cost more; none is read. What
a drawn surface costs is its own code's and is not read either. The figure can refuse a count. It
cannot show that a game's own set fits a frame.

A generated case, over the 127 of the build of 128 in its `gbuffer` fragment stage, is 52.5 lines of
MSL in the mean (14 to 83) and 228.1 SPIR-V instructions (119 to 313).

## The emitted code

A probe outside the repository, 18 lines, compiled with the pinned Slang: three surfaces behind an
interface, called through `createDynamicObject`, where a function table would appear if Slang made
one.

```slang
struct Input { float2 uv; float3 position; uint id; };
struct Sample { float4 base; float rough; };
interface ISurface { Sample eval(Input i); }
struct A : ISurface { float k; Sample eval(Input i) { Sample s; s.base = float4(sin(i.uv.x * k), i.uv, 1); s.rough = 0.25; return s; } }
struct B : ISurface { float k; Sample eval(Input i) { Sample s; s.base = float4(i.position * k, 1); s.rough = frac(i.uv.y); return s; } }
struct C : ISurface { float k; Sample eval(Input i) { Sample s; s.base = exp2(i.uv.xyxy) * k; s.rough = 0.75; return s; } }
struct Packed { uint type; float k; };
StructuredBuffer<Packed> table;
struct VOut { float4 pos : SV_Position; float2 uv; float3 world; nointerpolation uint id; };
[shader("fragment")]
float4 fragmentMain(VOut v) : SV_Target
{
    Packed p = table[v.id];
    ISurface s = createDynamicObject<ISurface, float>(p.type, p.k);
    Input i; i.uv = v.uv; i.position = v.world; i.id = v.id;
    Sample r = s.eval(i);
    return r.base * r.rough;
}
```

```text
slangc -warnings-as-errors all -line-directive-mode none -I modules probe.slang -entry fragmentMain -conformance A:ISurface=0 -conformance B:ISurface=1 -conformance C:ISurface=2 -target metal -o probe.metal
slangc -warnings-as-errors all -line-directive-mode none -I modules probe.slang -entry fragmentMain -conformance A:ISurface=0 -conformance B:ISurface=1 -conformance C:ISurface=2 -target spirv-asm -fvk-use-entrypoint-name -o probe.spirv-asm
```

The MSL has two switches, one that maps the type's number and one that calls each surface by its
name. It has no `[[visible]]` function and no `visible_function_table`. Shortened, `...` where text
is left out:

```text
uint _S3(uint _S4)
    switch(_S4)
    default: ... return 2U;
    case 1U: ... return 1U;
    case 2U: ... return 2U;
    case 0U: ... return 3U;
...
    uint _S13 = _S3(p_0.type_0);
...
        switch(_S13)
        default: ...
        case 1U: ... Sample_0 _S20 = B_eval_0(&_S18, &_S19);
        case 2U: ... Sample_0 _S25 = C_eval_0(&_S23, &_S24);
        case 3U: ... Sample_0 _S30 = A_eval_0(&_S28, &_S29);
```

The SPIR-V has one function, no `OpFunctionCall`, and the same two switches beside one with no case:

```text
%fragmentMain = OpFunction %void None %3
OpSwitch %uint_0 %270
OpSwitch %470 %274 1 %273 2 %272 0 %271
OpSwitch %279 %38 1 %39 2 %40 3 %41
```

The `gbuffer` fragment stage of the build of 128 surfaces: 7,851 lines of MSL with one `switch`, of
128 cases, and no function table:

```text
    switch(surface_2)
    case 0U:   ... standard_surface_1(input_129)
    case 1U:   ... Surface1_evaluate_0(input_129)
    ...
    case 127U: ... Surface127_evaluate_0(input_129)
    default:   ... standard_surface_1(input_129)
```

Its SPIR-V is one `OpFunction` with no `OpFunctionCall`, one `OpSwitch` of 128 cases and, beside it,
one with none.

## The proofs

- In the `gbuffer` and the `forward` fragment stage of every build of more than one surface, the
  largest `switch` has a case for each surface, in the MSL and in the SPIR-V. Every other cooked
  stage equals the engine's byte for byte in both. Each salted build's two stages differ from every
  earlier one's in both.
- `lactose-renderer`'s device tests on Metal, under API and shader validation, on the unsalted build
  of 128: 42 tests, 39 passed, 3 skipped (measurements, run by name), none failed. That is the
  second run. In the first, 37 passed and two ended "the test's job did not return", a slow compile
  under shader validation: `a_frame_past_its_capacities_keeps_the_canary_and_counts_what_it_drops`
  and `no_filler_overlaps_a_frame_of_the_filled_loop`, both of `device::cull`.

## The frames

`field-500k` at 2560 by 1440, read by `scene-500k`'s test as it is: the unlit GPU median of sixty
frames, in ms. The builds differ in the G-buffer's and the forward's fragment functions alone, and
no pass binds a forward pipeline at milestone 3, so a difference of two frames is the G-buffer
pass's. `away` draws no triangle, so a difference there is noise. A process takes 184 s.

Metal, six processes to a set, in their order. The one-minute load before and after a process was
1.6 to 3.2 in set 1 and 2.1 to 3.2 in set 2.

| Surfaces | Set 1 `near` | `far` | `away` | Set 2 `near` | `far` | `away` |
|---|---|---|---|---|---|---|
| 1 | 3.248 | 3.577 | 1.581 | 3.255 | 3.599 | 1.588 |
| 16 | 3.450 | 3.940 | 1.553 | 3.463 | 3.937 | 1.571 |
| 128 | 3.738 | 4.369 | 1.576 | 3.740 | 4.391 | 1.581 |
| 128 | 3.760 | 4.361 | 1.595 | 3.733 | 4.369 | 1.582 |
| 16 | 3.459 | 3.920 | 1.632 | 3.453 | 3.932 | 1.583 |
| 1 | 3.263 | 3.580 | 1.571 | 3.303 | 3.586 | 1.585 |

| | n | c(16) `near` | c(16) `far` | c(128) `near` | c(128) `far` | c(16), c(128) `away` |
|---|---|---|---|---|---|---|
| Set 1 | 0.079 | 0.199, not shown to be real, over | 0.352, real, over | 0.494, real, over | 0.787, real, over | 0.017, 0.010 |
| Set 2, read | 0.048 | 0.179, real, over | 0.342, real, over | 0.458, real, over | 0.788, real, over | -0.010, -0.005 |

Set 1's n is the build of 16's two processes at `away`; set 2's is the build of one's two at `near`.
In both sets the build of one is within a twentieth of `scene-500k`'s 3.25 ms and 3.60 ms.

MoltenVK, one process a build, at a one-minute load of 1.7 to 2.5, held to nothing.
Its `away` differs by 0.278 ms between two builds that draw nothing there.

| Surfaces | `near` | `far` | `away` | less 1's, `near` | `far` | `away` |
|---|---|---|---|---|---|---|
| 1 | 4.763 | 5.087 | 3.883 | | | |
| 16 | 4.961 | 5.402 | 3.887 | 0.198 | 0.315 | 0.004 |
| 128 | 5.189 | 5.963 | 4.161 | 0.426 | 0.876 | 0.278 |

## The review's control

The review of these files put surfaces of its own through the same frames, on native Metal in one
quiet hold of the same day. It is a shorter probe than the lane's: two sets of six short processes,
each with 4 s of warming before a reading and 8 s idle, sixty frames a reading, unlit alone, each
station read twice a process and the two medians averaged. The one-minute load was 2.4 to 3.4. A set
is the build of one, two others, and the three again in reverse, and c and n are worked out as
above. Its surfaces were written by hand for the review, but for the lane's sixteen, rebuilt from
the generator's text. They are not in the generator, and no command here makes them.

| Set | Build | c `near`, ms | c `far`, ms | The set's n |
|---|---|---|---|---|
| 1 | The lane's sixteen | 0.180 | 0.342 | 0.027 |
| 1 | Sixteen light cases, two one-line operations each and no loop | 0.273 | 0.304 | 0.027 |
| 2 | The lane's sixteen without their two kinds of fragment that loop | 0.225 | 0.268 | 0.044 |
| 2 | Two cases: the standard surface, and the longest of the lane's first fifteen generated ones | 0.053 | 0.039 | 0.044 |

What it shows, and no more:

- The short probe gives the lane's two figures at sixteen again, 0.179 and 0.342 ms.
- Three different sets of sixteen are each over the bound of 0.10 ms by more than n, at both
  stations.
- One heavy case alone is not shown to be real at either station.

What it does not show is whether the count of the cases or the size of the code makes the cost, or
what lies between two cases and sixteen. So neither a cost for each surface nor "lighter surfaces
fit" can be read from this file.

## The creation

58 pipelines, made on one thread; the switch is in 32 fragment functions, the G-buffer's sixteen and
the forward's. Two cold and two warm processes for each build and backend, at a one-minute load of
1.9 to 2.4.

Cold is a start from an empty pipeline cache, with the 32 fragment functions new to Metal and
compiled from source, as the client does today: each cold process has a cook with a salt of its own.
The other stages come from Metal's own per-user cache, which lies under both backends. Architecture
section 2 has a metallib and no source compiled at run time; a client built so is not what this
reads. Warm is a second process from the cache the first wrote.

| Surfaces | Metal's cache, bytes | of 64 MiB | MoltenVK's cache, bytes | MoltenVK's cold fragment feedback, ms |
|---|---|---|---|---|
| 1 | 3,817,796 | 5.7% | 207,927 | 436, 402 |
| 16 | 6,609,172 | 9.8% | 323,740 | 1,163, 1,144 |
| 64 | 14,437,076 | 21.5% | 701,017 | 3,247, 3,240 |
| 128 | 25,752,548 | 38.4% | 1,223,661 | 6,357, 6,372 |

Past 64 MiB a serialised archive is an error on Metal (`crates/rhi-metal/README.md`). Every warm
process hit its cache in full. The cold ones under MoltenVK counted 83 stage hits and 17 misses;
Metal gives no stages, so the total stands alone there. The run on Metal could have added at most
eight directories under `com.apple.gpuarchiver`; they were neither read nor deleted.

The warm-up, one process a build and backend before the frames, ran at one-minute loads of 14 to 18
and is no reading: 0.1, 8.2 and 53.5 s of creation on Metal for 1, 16 and 128 surfaces, and 0.1, 4.6
and 48.8 s under MoltenVK.

## The cooks

Every shader of the engine to three targets, with the cooker built. Another build was running on the
machine (one-minute load 13 to 14), so the times are disturbed, those of the later salted cooks
most. Bytes are of every stage, then of the two that hold the switch. There is no unsalted build of
64, so its bytes are a salted one's.

| Surfaces | Unsalted, s | Four salted, s | SPIR-V | MSL | metallib | The two: SPIR-V | MSL | metallib |
|---|---|---|---|---|---|---|---|---|
| 1 | 33.9 | 31.8 to 56.1 | 250,748 | 155,568 | 443,696 | 41,372 | 25,681 | 51,048 |
| 16 | 33.1 | 32.8 to 62.0 | 385,440 | 240,921 | 482,672 | 176,064 | 111,034 | 90,024 |
| 64 | | 34.9 to 56.2 | 809,948 | 518,680 | 592,800 | 600,572 | 388,793 | 200,152 |
| 128 | 37.9 | 38.2 to 72.3 | 1,378,416 | 882,029 | 744,816 | 1,169,040 | 752,142 | 352,168 |

The tests compile the MSL, so no run read a metallib.

## Not read

- What a drawn generated surface costs, a case that samples, a wider `SurfaceInput`, and a drawn
  surface at a later case.
- Creation from a metallib, and creation on more than one thread.
- A second run of the frames under MoltenVK, and any on KosmicKrisp.
- The device, in the creation's two files: `the_fields_pipelines` printed no adapter's name when
  they were made, so they say "unreported". The frames' files, of the same machine and day, name it.
- **Carried to milestone 5**: what surfaces that differ between neighbouring pixels cost, whether a
  sort by surface repays itself (on an RTX 3060-class GPU and on the M1), and this measurement on a
  discrete GPU under Vulkan.

## The files

Each has its command, commit, loads and every process's output, beside a JSON of its figures:

- `surface-dispatch-cooks-apple-m1-2026-12-23.md`;
- `surface-dispatch-frames-metal-apple-m1-2026-12-23.md`, set 1, and
  `surface-dispatch-frames-metal-apple-m1-2026-12-23-run2.md`, set 2;
- `surface-dispatch-frames-moltenvk-apple-m1-2026-12-23.md`;
- `surface-dispatch-creation-metal-apple-m1-2026-12-23.md` and
  `surface-dispatch-creation-moltenvk-apple-m1-2026-12-23.md`.

To read it again: `cargo xtask measure surface-dispatch`, with `--part` and `--backend metal` or
`--driver moltenvk` for one part alone (`docs/results/README.md`).
