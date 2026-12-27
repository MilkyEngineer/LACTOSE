# lactose-xtask

The CI driver. Every rule that CI enforces and that is not a compiler, clippy or cargo-deny
diagnostic is a subcommand here, so it runs the same on a laptop as on a runner, except the
line-ending rule, which is a script beside it (below).

| | |
|---|---|
| Tier | leaf |
| Determinism boundary | outside |
| Unsafe | none, `#![forbid(unsafe_code)]` |

Run it as `cargo xtask <command>` from anywhere inside the repository. The alias and every
cargo command the tool runs are `--locked`: a check never rewrites `Cargo.lock` and fails if
it is out of date. The one exception is the online step of `vendor`, which resolves the lock
of a manifest it writes under the target directory.

| Command | Enforces |
|---|---|
| `tiers` | `crate-tiers.toml` against the workspace (architecture section 3) |
| `boundary` | the file facts of the determinism boundary and the unsafe policy, the nightly Miri job's split of a package, one test binary per package, a build script named by its manifest, and one check group per package, run by the workflow's check job (sections 8.2, 8.3, 20, 21; D150, D201) |
| `group` | nothing: it prints the packages of a CI check job's groups as cargo arguments, once the groups divide the workspace (under `boundary`) |
| `features` | identical boundary feature trees across shipped binaries, and the same features for every package two roots share where one is a harness package (section 8.3) |
| `vendor` | each crate built from `vendor/` is its patch applied to its record, the patch is within the rule, the record is the crates.io archive's, and the advisory check covers the upstream versions (sections 8.2, 8.3) |
| `sour run`, `sour compare`, `sour self-test`, `sour matrix` | SOUR, the determinism harness (section 8.3) |
| `heavy` | nothing: it bounds how many heavy commands run at once on one machine (below) |
| `measure` | nothing: it runs the milestone measurements and writes their result files (below) |
| `slang` | nothing: it installs the pinned Slang release under the target directory and prints its `slangc` (below) |
| `scene <name> <dir>` | nothing: it writes the sources of the test scene `<name>` under `<dir>` by running `lactose-scene-gen`'s binary, `scene-gen`, through `cargo run`, so the driver links none of the generator (D178; `tools/scene-gen/README.md`) |
| `gpu [--driver <name>] [--adapter <name>] [--only <metal\|vulkan>] [--gpu-assisted] [--cooked <dir>] [--client]` | the GPU run's rule of decision 5.10 of the milestone 2 plan: the Metal step on macOS and the Vulkan step (below); with no `--driver`, the M1's gate: the Metal step, and the Vulkan step under KosmicKrisp; with `--client`, the release client on a window in each step, on the Metal backend in the Metal step and on the Vulkan backend under each driver, plain, lagged, given an adapter no device has, over a cooked scene, and walking over another |

Findings are printed to standard output as `path: message`, one per line, and nothing else
is printed there. The exit status is 0 for none, 1 for findings and 2 when a check could not
run. `heavy`, `measure`, `gpu` and `scene` are not checks and are outside this contract, except
that they too write nothing to standard output themselves. `slang` prints the path of `slangc`
there, and nothing else. Nor is `group`, which prints one line of cargo
arguments there, and nothing when it exits with 2.

## Where the rules live

| File | Holds |
|---|---|
| `crate-tiers.toml` | Every dependency rule: tiers, test-support crates, the boundary list, the boundary's dependency allowlists, the server denylist, exceptions |
| `tools/xtask/ci-policy.toml` | What is not a dependency rule: the unsafe list of section 21, the crates that carry the boundary lint file without being in the boundary, the shipped binaries, the harness packages, the tests that record hashes, the packages the nightly Miri job splits, the test targets that stay binaries of their own and the package groups of CI's check jobs |
| `deny.toml` | Licences, sources, advisories and duplicate versions, enforced by `cargo deny check` |
| `crates/core/clippy.toml` | The boundary lints; every boundary crate carries an identical copy |
| `.gitattributes` | The line-ending rule and its exceptions, which `line-endings.sh` checks (below) |

A new shipped binary goes into `[feature_roots]`, a package with simulation tests into
`[harness]` `packages`, each simulation test into `[harness]` `tests` and a test target
that must be a binary of its own into `[test_targets]`, and every new package into the group
of `[check_groups]` that the table's rule names, all in `ci-policy.toml`, in the commit that
adds them. Nothing in the code names a crate of the workspace except where a rule itself does:
`lactose-app-server` (the server denylist, which binds the `[assembly]` crates too, whether
or not the server exists), the `lactose-app-` prefix and `lactose-sim` (the two guards below),
and `lactose-task`, `lactose-input-host` and `lactose-net-host` (the loom rule).

## `tiers`

The header comments of `crate-tiers.toml` are the rules; `src/tiers.rs` implements them as
written. A crate the file lists but that does not exist yet is fine. A workspace crate the
file does not list, a path dependency that is not a workspace member, and an `[exceptions]`
entry that names anything but backend crates are findings. A dependency whose name is in the
file is held to the rules wherever it is fetched from. A feature in `[dev_only_features]`, or
a feature of its crate that turns it on, may be turned on by a dev-dependency edge alone: a
normal or build edge enabling it, a `[features]` value forwarding to it (`name/feature` or
`name?/feature`, under the dependency's rename if it has one), the crate's `default` turning it
on, and a listed feature the crate does not declare are findings. A `[server_denylist]` crate
that an `[assembly]` crate (today `lactose-app`) or `lactose-app-server` reaches through normal
or build edges, at any depth, is a finding naming the chain, whether or not the server exists;
a dev edge is not followed, and an assembly crate's chain that the server's own finding
already shows after its first step is not reported twice.

## `boundary`

- Each boundary crate, and each crate of `[lint_file_carriers]`, has a `clippy.toml`
  byte-identical to `crates/core/clippy.toml`. Every entry of that file is pinned in
  `src/boundary.rs`: it is a route to a thread outside an executor (`THREAD_ROUTES`; a unit
  test holds the list to the reference's entries that say a boundary crate creates no thread
  or cite section 16, so none can be dropped quietly behind `allow-invalid`), one of the few
  entries under `rayon::`, `rapier3d_f64::`, `parry3d_f64::` or `std::thread::` that start
  no thread (`NOT_THREAD_ROUTES`), or in `REQUIRED_LINT_PATHS`, the rest in the reference's
  order. Each is pinned with its table: `PINNED_TYPES` lists the entries that belong under
  `disallowed-types`, `PINNED_MACROS` the two of `disallowed-macros` (run-time CPU feature
  detection, `std::arch::is_x86_feature_detected` and `std::arch::is_aarch64_feature_detected`,
  section 8.2), every other one belongs under `disallowed-methods` (CPUID read directly,
  `core::arch::x86_64::__cpuid`, `__cpuid_count` and `__get_cpuid_max`, which returns
  CPUID's registers for the leaf it is given, among them, with `allow-invalid` for
  aarch64), and clippy applies a path
  only in its own table. An entry the file drops or moves to another table, and an entry it
  adds that none of the three lists holds, are findings, so the reference's banned set equals
  the union of the three, each entry in its table. `tests/boundary_lints.rs` runs clippy with
  the reference over a probe that calls each route D119 bans through the solver's math crates
  (simba, num-traits, num-complex, glam, glamx, approx), one line per route, and requires
  every line refused: each of those entries carries `allow-invalid`, which would otherwise
  hide a path that stopped resolving. The same probe calls the feature detection macro of the
  target it is built for (the x86 one by its root path, `std::is_x86_feature_detected!`) and
  requires it refused, and on x86-64 calls CPUID by its `core` path, its `std::arch`
  re-export and a renamed import, and `__get_cpuid_max`, each refused. Rapier's `RevoluteJoint::angle` and parry's `VectorExt::angle` are
  pinned but not in that probe, which does not compile Rapier.
- Each other crate of `[boundary_internal] any` compiles into every boundary crate and has a
  `clippy.toml` whose entries under the paths that reach files, the environment, a
  subprocess or the network, or create a thread through the standard library (`OUTSIDE_WORLD` in `src/boundary.rs`), are
  exactly those of `crates/core/clippy.toml`, compared entry by entry as parsed TOML. A
  thread the executor does not run is outside its determinism and chaos model wherever the
  code that starts it lives. The reference's float, executor, solver-pool and rayon entries are not
  required of it. A unit test holds `OUTSIDE_WORLD` to the
  reference's entries that cite section 8.2, so an entry added there is not missed.
- Nothing switches the boundary lints off. In a boundary crate, a crate of
  `[lint_file_carriers]` or a crate of `[boundary_internal] any`, `allow`, `expect` or
  `warn` of `clippy::disallowed_methods`, `clippy::disallowed_types`,
  `clippy::disallowed_macros`, the first two's old names
  `clippy::disallowed_method` and `clippy::disallowed_type`, `clippy::all`, `clippy::style`,
  `clippy::modulo_arithmetic`, its group `clippy::restriction` or `warnings` is a finding as an inner attribute anywhere or as an outer attribute on a
  `mod`, and `allow` or `warn` of them is a finding on any item, since only an `expect`
  fails once it is no longer needed. Comments inside an attribute are ignored.
  `#[expect(..., reason = "...")]` on one item that is not a module is the sanctioned form.
  Every `.rs` file of the package is read, and every file a `#[path]` in them names (also
  inside `cfg_attr`), resolved against the including file's directory, wherever it lives; a
  named file the check cannot read is a finding. Also findings: a `.clippy.toml` in the
  crate directory or above it, those lints weakened in `[lints]` or `[workspace.lints]`, and
  `CLIPPY_CONF_DIR` or an `-A` flag for those lints in a workflow, script or cargo
  configuration file.
- A float remainder is `lactose_math`'s (D149), since the primitive one calls the platform
  `fmod`. Every crate root of a boundary crate and of a `[lint_file_carriers]` crate, its tests'
  included, has `#![deny(clippy::modulo_arithmetic)]` before its first item, which refuses `%`
  and `%=` on `f32` and `f64`, and on signed integers with them: an integer's is written on an
  unsigned type or as `rem_euclid`. The lint file bans `Rem::rem` and `RemAssign::rem_assign`
  by path. Neither sees the operator on glam's vectors or simba's SIMD types, so a crate that
  carries the lint file and has a normal or build dependency on `glam`, `glamx`, `nalgebra`,
  `simba` or the solver (`VECTOR_MATH` in `src/boundary.rs`; today `lactose-physics-rapier`
  alone) ships no `%` or `%=` at all, its operands' types not being in the text. Shipped code
  is read as for D99 below; a `%` after `(`, `[`, `{`, `,`, `=` or `;` is `tracing`'s sigil.
  Left to review: a float `%` whose left operand is a reference, a generic `T: Rem` used at a
  float, and the operator on a vector in that crate's tests. `tests/boundary_lints.rs` holds
  what clippy refuses and what it does not see.
- `[unsafe_crates]` equals the table of architecture section 21 (found by its heading,
  `## <n>. Unsafe policy`): each backticked name in a row's first cell is a crate, its last
  path segment the role, so `tools/cook` is `lactose-cook`. A missing document, heading or
  table, or a row that names no crate, is a finding, not a pass.
- A crate on the unsafe list has a `SAFETY.md`. Every other crate has
  `#![forbid(unsafe_code)]` before the first item of every crate root: library, binaries,
  integration tests, benches, examples and `build.rs`.
- Every crate has a `README.md`.
- A boundary crate names only what the allowlists in `crate-tiers.toml` let it name, and
  every third-party crate it ends up compiling through normal and build edges is vetted
  there. Architecture section 8.2 says "directly or at any depth" and a boundary crate's
  tests run under SOUR, so a dev-dependency on a workspace crate is held to the same list,
  with two additions for tests only: a `[test_support]` crate and `[boundary_internal] dev`.
  Each name on a boundary crate's `normal` or `dev` list is one its manifest names; a crate
  it reaches only through others is vetted on `transitive`, so a list cannot grow
  permissions the manifest does not use.
- Every workspace crate a boundary crate reaches through normal and build edges, at any
  depth, through crates outside the boundary, is a boundary crate or one
  `[boundary_internal]` lets that crate name; the finding gives the chain. A boundary crate
  on the way is not passed through: its own reach is checked as its own, so `task`, which
  `ecs` alone may name, reaches every crate that depends on `ecs` without a finding. The
  same holds for what each workspace crate outside the boundary that its tests name reaches,
  against what a test may name. Cargo never compiles a dependency's dev-dependencies, so the
  crate's own dev edges are the only ones followed.
- The x86-64-v3 pin, as `rustflags` and as `rustdocflags` with the same flags (cargo passes
  `rustflags` to rustc only, so doctests need their own), is the only flag setting in any
  cargo configuration file, and no workflow, script or cargo configuration names
  `RUSTFLAGS` or `RUSTDOCFLAGS` or sets a target CPU or target feature (`target_cpu` and
  `target-cpu` are the same to rustc and to this check). Whole-line `#` comments are
  skipped; a trailing comment is scanned.
- The packages whose sources include the harness protocol (`src/harness/protocol.rs`) by
  `#[path]` are exactly `[harness]` `packages`: a package that records and is not listed
  is never launched, and one listed that does not record proves nothing.
- No source of a `[harness]` package but the protocol holds `LACTOSE_SOUR_`, `from_vars`,
  `ENV_WORKERS`, `ENV_LAYOUT` or `ENV_CHAOS`, comments included. A test reads its run
  configuration through `Session::from_env`, which tells the runner; one that read it by
  another way would be tried in one configuration by a push, and nothing would say so. A name
  put together from parts, or read by a crate that is not listed, is not seen.
- D99: outside the boundary, `impl SimulationAsset` and a `Loader` for a kind the
  simulation reads appear only in code compiled for tests, so a kind is declared, and
  decoded, where section 8.2 holds its loader. The kinds are the implementing types of the
  shipped `impl SimulationAsset`s of the boundary crates. A shipped `impl Loader` outside
  the boundary is a finding when its `type Asset` names a kind by its last path segment
  (`lactose_anim::Clip` is `Clip`, and `<lactose_anim::Clip as T>::Name` is `Clip`), names
  a type parameter of the impl (`T`, `Vec<T>`, `L::Asset`, `<L as Loader>::Asset`), or is
  not in its body as written. A shipped `impl MeshBuilder` outside the boundary is a
  finding whatever it builds (D174): the loader of a region's collision hands the decoded
  source to a builder, which is half of that kind's loader.
  Shipped code is read from the root of each library, proc-macro and binary target,
  wherever it lives, through every out-of-line `mod` (by `#[path]`, by the file layout, and
  inside inline modules, each of which adds its name, or the directory its own `#[path]`
  names, to the directory) and every `include!` of a string literal, placing each one's own
  modules where rustc does. An item under a `cfg`
  that holds only for `test` or a `[dev_only_features]` feature (or one that turns it on)
  is skipped, as are `tests/`, `benches/`, `examples/` and the build script. A file reached
  by a shipped route after a test-only one is read again as shipped, and a file under
  `src/` that no route reaches is read as shipped, unless its own inner `cfg` says
  otherwise. The scan reads tokens and compares names as written: an impl a macro writes is
  not seen, nor an `include!` whose path is not a literal (`concat!(env!(...))`), nor a
  trait or kind brought in under another name (`use ... as`, a type alias, a projection
  such as `<Self as Decodes>::Kind`); a type outside
  the boundary that shares a kind's name is reported; and an `impl ... for` header in a
  `macro_rules!` body is read as if it were an impl.
- What a world registers and runs is written under the boundary lint file (project review
  2, X1). A crate that is neither a boundary crate nor one of `[lint_file_carriers]` ships
  no `#[system]`, no `#[component]` or `#[resource]` whose arguments lack `derived`, and no
  `impl` of `SessionApplier`, `InputApplier` or `StagedState`, the traits through which the
  input sync point writes into the world, and no hand-written `impl Reflect`, which declares
  a component or a resource no attribute shows. Pass systems are `#[system]`s like any
  other. Shipped code is read as for D99, and attributes and traits are compared by their
  last path segment as written: one brought in under another name (`use ... as`), in
  code produced by a macro the crate's source does not spell out (another crate's macro or
  derive), or inside a `cfg_attr`, is not seen. `lactose-present-api` is a carrier for the presentation components and extract's pass system, and no binary is one: the headless binary's sketch game is `game-sim`'s (D152).
- No cargo configuration file has an `include` key, and no `.cargo` directory or cargo
  configuration file is a symbolic link: cargo would read through either what no check
  reads. `vendor` refuses both through the same function.
- The nightly Miri job (`src/miri.rs`): for each package of `[miri_split]`, the entries of the
  `miri` job's matrix in `.github/workflows/nightly.yml` that name it run, together, each test
  of its library, of each integration test target `cargo metadata` lists and of its doc tests
  exactly once: one entry runs a target unfiltered, or exactly two divide it, one naming
  libtest filters after `--` and the other skipping each of them with `--skip`, which runs
  each test once whatever the tests are called. A finding names each target no entry runs, one
  entry runs only part of, or several entries run otherwise, with the entries. The check reads
  one shape of the job, today's, and refuses any other rather than reading it: a matrix of
  `include` alone (a key beside it folds the entries into its combinations), no `if` or
  `defaults` on the job and no `defaults` on the workflow, and one item of the job's one
  `steps` list that uses `matrix.args`,
  `run: cargo +$MIRI_TOOLCHAIN miri test --locked ${{ matrix.args }}`, with only `env` beside
  it, so that the words after an entry's `--` are libtest's and nothing follows them. The
  job's other steps are not read. The reader takes the YAML the job is written in (block
  mappings and sequences, plain, quoted and block scalars, LF or CRLF line breaks, space
  indentation) and refuses at its line what it does not read on the way to and inside the
  entries: another line break (a lone CR, NEL, LS or PS), a tab indent, a document marker or
  directive, a line of a mapping on the way that is not a plain or quoted `key:` (an explicit
  `? key`, or a list at the indent of its key, so that entries or steps written at the indent
  of `include:` or `steps:` are refused, as the real file never writes them), a key it follows
  (`jobs`, `miri`, `strategy`, `matrix`, `include`, `steps`) twice in its mapping, and a key
  twice in one entry. Every entry names exactly one workspace member with a plain `-p NAME` or
  `--package NAME`; `--workspace`, no `-p`, a second `-p`, `-p=`, `-pNAME`, `NAME@VERSION` and
  a glob are refused. Its `args` are split as the run step's bash splits them; an unquoted
  glob character, which bash would expand against the checkout, a line break, which ends the
  command, and other shell syntax are refused. Of cargo's options it reads `-p`, `--lib`,
  `--test` and `--doc`, and refuses any other; after the first `--`, filters and
  `--skip FILTER`, and it refuses a `--` with nothing after it, an empty filter, `--skip=`, a
  second `--` and every other libtest option (`--exact` would change what a filter matches).
  Each filter, named or skipped, is `<module>::`, where the root of a test target the entry
  selects declares the module (at its top, out-of-line or inline), and no `cfg` naming
  `miri` may compile it out: on its declaration (or a `cfg_attr` there that yields a `cfg`),
  at the top of its file or at the top of the root. A module renamed, removed or compiled out
  under Miri is reported, where the filter would otherwise select nothing, or move the
  module's tests to the entry that skips it; a test of the module may still be gated or
  ignored under Miri on its own. A package in `[miri_split]` must name its targets: an entry
  that names none is refused, since cargo's default run then follows the manifest's `test` and
  `required-features`, which the counts do not model. An explicit `--test` runs a
  `test = false` target and fails the job on one whose `required-features` it does not enable,
  so neither needs a rule. A package outside `[miri_split]` that two or more entries name by
  target or filter is reported as a split the policy does not list; an entry that runs the
  package whole and unfiltered drops none of its tests, so entries that do, as
  `lactose-task`'s two do under two environments, are no split, and neither is one of them
  beside one entry by target. An empty `[miri_split]` is reported. A binary, bench or example
  target of a split package whose `test` is on, which `cargo test` would run and the split
  cannot select, is reported in its manifest. A `--test` value with none of `*?[]` is a target
  name, and any other a pattern of the `glob` crate as cargo 1.99 and the job's
  `MIRI_TOOLCHAIN` (nightly-2026-10-04, cargo 1.101.0-nightly) build it: case-sensitive, `?`,
  `*`, `**` only alone, `[...]` and `[!...]` with ranges and a leading `]`, no escape. The
  unit tests' cases are cargo's own selections and refusals, run through
  `cargo test --no-run --test` on cargo 1.99.0, and a set of them on both cargos. A value that
  selects nothing, which cargo refuses, is reported, as is a pattern with a path separator,
  which the check does not read.
- One test binary per package (`src/test_targets.rs`, D150): a package with more than one
  integration test file builds them as one target, `integration`, whose root
  `tests/integration.rs` declares every other file of `tests/` as a module, with
  `autotests = false` in the manifest; a package of one test file may leave it a target under
  its own name. The module is named after the file, except where the file's name holds a
  codename of `CLAUDE.md`'s Names table, which no module may carry: then the file is declared
  under a name for what it holds, with `#[path]` (`#[path = "sour.rs"] mod recorded;`). Shared
  support (`common`, `glue`) is declared once in the root, and a file reaches it as
  `crate::common`. The tests of one binary share a process under `cargo test` and
  `cargo miri test` (nextest alone gives each test its own), so a test file that installs what
  a process has one of (a `#[global_allocator]`, the tracing subscriber), measures what is one
  per process (its CPU time, rayon's global pool) or asserts when a file lock is let go (which
  a process another test spawns holds until its exec), stays a binary of its own, as does a
  target a tool builds alone; each is listed in `[test_targets]` `separate` as
  `package::target` under its reason. The check walks each test target's module tree from its
  root as rustc resolves it (out-of-line and inline modules and literal `include!`s, each file
  relative to the one that declares it). Findings: a package with more than one test target
  outside that list, an entry that names no test target, a file cargo would make a target of
  by itself (`tests/*.rs`, `tests/*/main.rs`) that no test target compiles, and a module of a
  test target whose name holds a codename (each `_`-separated word, lower-cased). Whether a
  file needs a process of its own is not checked: the list holds what review found. A test
  that runs its own binary again names itself by its path in the binary, `module_path!()`
  below the crate root, not by its bare name.
- Build scripts (`src/build_scripts.rs`, D201): a member that holds a `build.rs` names it in
  its manifest, `build = "build.rs"` under `[package]`, since the boundary build ID covers a
  member's build script where the manifest names one (`crates/app/README.md`, "The session",
  *A build script is named*). Findings: a member with the file whose manifest leaves the key
  out, turns it off or names another file, and one whose manifest does not parse.
- Check groups (`src/check_groups.rs`, milestone 2 plan decision 5.15): each workspace package
  is in exactly one group of `[check_groups]`, which CI's check jobs build, lint and test
  between them on each platform. Findings: a package in no group, which no check job would
  build or test; a package in two groups, or twice in one; an entry that names no workspace
  package; and a group that names none, which as cargo arguments would select the whole
  workspace. The group names, `base`, `net`, `physics`, `app` and `client`, are
  fixed in `src/policy.rs`. `boundary` also holds the `check` job of `.github/workflows/ci.yml` to the
  table, so the policy job reports a workflow that leaves a group untested on a platform,
  whichever groups the check jobs run. The job's matrix lists each platform's jobs, one a line,
  as `{ os: <platform>, group: <group> }`, with `, with: <groups>` for others in the same job,
  and each group must be in one job of each platform: a platform whose job passes its time
  divides it in the workflow alone. The job's other keys, and its Packages, Clippy, Test and
  Doctests steps, which carry the groups' packages with no condition, are compared as whole
  text, after whole-line comments are dropped, so an `exclude`, a condition or any key added in
  one is a finding; an edit to those lines of the workflow is an edit to `src/check_groups.rs`.
  `cargo xtask group <name>…` prints the groups' packages as one line of cargo arguments,
  `-p <package>` each, those of a group in the table's order, which the check job passes to
  clippy, nextest and the doc tests; it prints nothing and exits with 2 when the groups do not
  divide the workspace, so a job never tests a division that leaves a package out.

The scanner reads source text. It does not expand macros, so an attribute a macro writes is
not seen. In the lint check it resolves a `#[path]` inside an inline `mod` block as if it
stood outside it, where rustc adds the block's name to the directory, and reports a
`#[path]` on an inline block, which names a directory, as naming no source file; no such
attribute exists today. A plain
`mod name;` in a file reached only through `#[path]` from outside the package is not
followed.

## `features`

For each root package and each platform CI builds for, `cargo tree --target <triple>` gives
the resolved features of every package. The check keeps the boundary crates and everything
below them, tells packages compiled for the host (build-dependencies, proc macros and what
they pull in) from packages compiled for the target, and requires the results to agree.
The roots are `[feature_roots]` and `[harness]`; a harness package's tree includes its
dev-dependencies. The shipped binaries' trees must be identical: the same packages with the
same features. A harness package that is not a shipped binary is compared with every other
root on the package names both trees hold, each of which must have the same versions and
features (a version split is a finding); it may hold packages another root lacks (itself,
its own dev-dependencies) and lack packages another holds, since two harness packages
always differ that way. `--package <name>` (repeatable) compares the named packages
instead. A workspace package named `lactose-app-*` that is not in `[feature_roots]` is a
finding.

Every root's tree compiles glam for the target with its `scalar-math` feature (D119):
without it, glam's `Vec3A` and `Vec4` `min` and `max` are the target's SIMD instructions,
which treat NaN differently on x86-64 and aarch64. It also compiles glam with `libm`, so
glam's transcendentals are the pinned `libm` crate's rather than the platform's float
library (D105).

No workspace package but `lactose-task` names loom, read from `cargo metadata`: no
dependency on it under any rename, no dependency declaration or `[features]` value that turns
on loom or a feature named `loom`, and no feature named `loom`. Features unify across a
build, so one package turning on `lactose-task/loom` would make every executor in that build
loom's model. The one exception is the packages that build loom models of a lock they ship,
`lactose-input-host` and `lactose-net-host`: each may have an optional dependency on loom
and the feature `loom = ["dep:loom"]`, and nothing more.

## `vendor`

- Every `[patch.crates-io]` entry of the root manifest names `vendor/<name>-<version>`; no
  other `[patch]` table exists, and no cargo configuration file sets `[patch]`, `[source]`
  or `paths`. No cargo configuration file has an `include` key, and no `.cargo` directory or
  cargo configuration file is a symbolic link or tracked by git beneath a directory the
  file walk skips (`target/`, a nested checkout, the root's `.scratchpad/`). No config alias
  passes `--config` or `-Z`, no workflow or script passes `--config` at all, and none of
  them sets `CARGO_HOME`. Every resolved package with no source that is not a member lives at
  `vendor/<name>-<version>/` and is named by such an entry; every directory under `vendor/`
  is such a package, holds that name and version, and the name resolves at no other version
  with every feature on. Nothing else lives directly under `vendor/` but those directories,
  their patches and `README.md`.
- Each directory holds the `.cargo-checksum.json` that `cargo vendor --versioned-dirs`
  writes, `.gitattributes` marks `vendor/**` `-text`, and `vendor/<name>-<version>.patch`
  beside it is a unified diff of at most fifty changed lines, comments included, and no
  added line over 200 characters, that never names `Cargo.toml`, `Cargo.toml.orig`,
  `Cargo.lock` or `.cargo_vcs_info.json`, and marks every file it changes with a `LACTOSE
  patch:` comment. It never touches a file that holds `unsafe` before or after it, and
  never creates a build script (`build.rs` or the manifest's `package.build`), though it
  may change one. Its added lines hold none of `unsafe`, `no_mangle`, `export_name`,
  `link_section`, `link_name`, `naked`, `asm`, `global_asm`, `naked_asm`, `include`,
  `include_str` or `include_bytes` as a whole identifier, comments included, and each
  hunk's added lines, read joined as written and with their comments, and the brackets in
  their literals, blanked, hold no `path` attribute, no `path = "..."` anywhere else, since a
  context line can open its attribute, and no out-of-line `mod <name>;` or `mod $name;`. The
  context lines are not lexed, so review reads an added line that closes a literal or a
  comment a context line opened, and a `mod` whose `;` a macro or a context line supplies.
  The files and the counts are git's (`git apply --numstat -z`), and the check's own reading
  must agree with git's file by file.
- Reversing the patch on a copy under `target/vendor/` gives exactly the files and sha256
  hashes the record holds: nothing changed, added or missing. Applying it forward to that
  tree gives the copy byte for byte. Each hunk must apply where it says, in both
  directions: git placing one at an offset or with fuzz is a finding.
- `vendor/README.md` has a section per directory and none for a directory that is gone.
- Online, over a manifest under `target/vendor/upstream/` that pins each upstream version as
  the root `[workspace.dependencies]` entry does: `cargo vendor` re-derives each record and
  it must equal the committed one, and `cargo deny check advisories` reports nothing;
  `cargo-deny` skips a path source, so the workspace run cannot see these. This step
  resolves the shadow's lock without `--locked`; `--offline` passes through to both.

The token scan reads the patch's added lines only, and a word in a comment counts, so a
notice does not name them. It cannot see unsafe code reached through a macro the crate
already has, or through a build script's output; review covers those.

## Line endings

`bash tools/xtask/line-endings.sh` checks the line-ending rule of architecture section 20
(D148) against git's own account of every tracked file: its line endings in the index and in
the working tree, and the attribute that governs them, from `git ls-files --format` (git
2.38 or later). It lists the whole tree, with paths from the root, whatever directory it
runs in. It is a script and not a subcommand, so that a runner checks its checkout before
any build. `merger` runs it at every merge, where the index and the attributes read the same
on every host; each of CI's check jobs runs it first, on the three hosts, since each working
tree is its host's own.

It accepts a file in one of three shapes and refuses every other:

| Path | Attribute | Index | Working tree |
|---|---|---|---|
| outside `vendor/` | `text=auto eol=lf` | `lf` or `none` | `lf` or `none` |
| under `vendor/` | `-text` | any | any |
| outside `vendor/` | `-text` | `-text` | any |

`none` is a file with no line break, and `-text` in the index a file git reads as binary,
which outside `vendor/` passes only under a `-text` or `binary` line. Under `vendor/` the
script asks only for `-text`; that the root file's vendor line exists is `vendor`'s check as
well. A file of a kind named `binary` whose bytes git reads as text is refused,
and the change that adds it admits its path in the script.

Each refusal prints `path: i/<index> w/<worktree> attr/<attribute>` and, below it, every
remedy that applies, the attribute's first, since `git add --renormalize` stores LF only
under the rule:

- Attribute `-text` outside `vendor/` over an index that is not `-text`: a `-text` or
  `binary` line reaches a text file, and is narrowed or removed.
- A path under `vendor/` whose attribute is not `-text`: the vendor line is restored as the
  last line of the root `.gitattributes` that reaches it, and a `.gitattributes` under
  `vendor/` that sets an attribute on it is removed (D123). For a vendored file this remedy
  is printed alone.
- Any other attribute: a line takes the file out of the rule, or the rule's line is gone.
  On a host that converts, that is why its working tree is CRLF.
- Index `crlf` or `mixed`: `git add --renormalize -- <path>`, the path quoted for the shell;
  a plain `git add` keeps the CR. A name git printed quoted is not repeated as an argument,
  since its quoting is git's, not the shell's.
- Working tree `crlf` or `mixed` over an index `lf`, under the rule: the checkout predates
  the rule, or a CRLF edit was committed. With nothing uncommitted and no merge in progress,
  `git rm --cached -r -q :/` then `git reset --hard` refresh it; `git add --renormalize`,
  `git checkout`, `git checkout-index -f -a` and `git reset --hard` alone do not. In CI,
  whose checkout is fresh, the rule does not hold on that host, and the decision returns to
  the planner.
- Index `-text` under the rule: a stray CR or NUL is removed from a text file, or a kind that
  is not text is named `binary`.
- An empty index or working-tree field: a symbolic link or submodule, which the rule does not
  admit, or a file missing from the checkout, which is restored.
- Anything else, which is a working tree `-text` over an index `lf` or `none`, or `crlf` or
  `mixed` over an index `none`: the working file holds an uncommitted edit, which is
  reverted. Committed instead, it is refused again by the remedy its new line matches.

The last line is `line-endings: <n> files read, none refused` with exit status 0, or
`line-endings: <r> of <n> files refused` with 1. It exits 2, with a message on standard
error, when `git ls-files` fails or lists no file, or when it reads fewer lines than git
listed. A copy of the script checked out with CRLF runs itself again without the carriage
returns, so it still refuses what git lists; run through standard input, a pipe or a process
substitution, such a copy cannot read itself again and exits 2. It cannot see a file that
is not text and that git took for text, since `git add` rewrote it; the change that adds a
kind names it `binary`. A copy whose lines end in a lone carriage return is one line to
bash, a comment, and it exits 0 with no output and no last line. git takes such a file for
binary and stores it as it is, so only the review of its diff, where the script collapses to
one line, sees it.

## SOUR

SOUR runs every simulation test once per run configuration and requires the world hashes to
agree. `cargo xtask sour matrix` prints the modes; `src/harness/mod.rs` holds them as data.

| Mode | Configurations compared against the baseline | Pull request |
|---|---|---|
| workers | 1 worker (the baseline has 4) | yes |
| repeat | the baseline again | nightly |
| layout | 1, 7 and 64 rows and 16 KiB, each with seeded permutation | 7 rows; the rest nightly |
| chaos | three seeds | nightly |
| architecture | the baseline of another machine | linux-x64 against windows-x64 and linux-arm64; macos-arm64 nightly |

- `sour run --pr | --nightly | --mode <name>…` launches `cargo nextest run` over the
  packages of `[harness]` once per configuration and reports, per test, the first tick whose
  hash differs. It also reports a test whose stated configuration is not the one it was
  launched with, and a chaos test that left no execution log. The first configuration is the
  baseline. Under `--nightly` and a plain `--mode` every configuration runs every test of those
  packages. Under `--pr` the baseline does, and each later configuration runs the tests that
  opened a session in it, or every test if the baseline failed. A test that opens none has
  the same inputs under every configuration but not the same schedule, so repeating it can
  find a rare order: a push gives that repetition up for its time limit, and the nightly
  keeps it. No list holds the tests that open one. A session is a test's only way to its
  configuration, so a test that starts to read it is tried in every mode from the run in
  which it does, and one that a later run missed is a finding. The tests that recorded in
  the baseline run must be exactly `[harness]` `tests`: one listed that recorded nothing was
  renamed, ignored, deleted or stopped recording, and one that recorded unlisted was added
  without the list. `--emit <file>` writes the baseline hashes. `--release` builds the tests
  with the release profile (`--cargo-profile release`), which drops debug assertions and
  overflow checks, and writes to `target/sour-release`.
- `sour run --mode <name>… --recording-only` launches only the tests that record, in every
  configuration of the modes named, and its baseline hashes are those of the whole run. It is for
  a machine that has the other tests' results from elsewhere: the windows-x64 leg of a push,
  whose `check` jobs run every test, and a run under an emulator. `--pr` and `--nightly` refuse
  it. `[harness]` `tests` is the only list. It holds what is recorded and not which test records
  it, so the runner asks `cargo nextest list` for the tests and finds each stream's among them:
  the test whose name begins the stream's (`…::physics` and `…::a_last` are second streams of
  one test), under the stream's module or, for a file such as `tests/sour.rs` declared as
  `recorded`, under another; and for a stream with a name of its own, as `lactose-persist`'s
  are, every test of its module. A package with no listed test is not built. A stream that no
  test is found for fails the run before it launches anything, and one that a launched test did
  not record fails it after, as it fails any run. A run of every test, `--pr` among them, reports
  a stream it has recorded whose name fits no test that opened a session. It does not report a
  name that fits the wrong test, such as one that records nothing and has the stream's path in
  another module, or those of the module the name gives where a test elsewhere records it. So a
  merge runs, after its `--pr`,
  `cargo xtask sour run --mode architecture --recording-only --emit <file>`, whose file must
  equal the `--pr` run's byte for byte (`docs/agents.md`, section 4). Without that gate the push
  fails red at the stream that was not recorded, and never passes silently. What the narrower
  run cannot see is a test that records and is not listed: that takes a run of every test, which
  the Linux legs of the same push are.
- `sour compare <reference> <file>` compares two emitted files. Architecture mode is each
  machine emitting and one job comparing (`.github/workflows/sour.yml` on every push and pull
  request, `nightly.yml` over every platform). A missing file, or a reference with no hashes,
  fails, so a platform that was given no machine fails the comparison.
  Nightly also compares each platform's dev baseline with its release one, from
  `sour run --mode architecture --release` (project review 2, X5).
- `sour self-test` proves the runner through nextest on the stand-in simulations in
  `src/harness/stand_in.rs`: a sound one must pass every mode, one flawed stand-in per mode
  must be reported by that mode at the tick its flaw starts, and one that opens no session
  must run in every configuration of a nightly and in a push's baseline alone. The nested
  build uses its own target directory, `target/xtask-self-test`, so it never replaces the
  running binary.

While `[harness]` is empty, `sour run` and `sour compare` say so and exit 0. Once
`lactose-sim` exists in the workspace an empty `[harness]` is a finding.

Runs write to `target/sour/<mode>/<variant>/` (`target/sour-release/...` under `--release`):
`hashes.tsv`, and `logs/<test>.execlog` for
the execution logs of a chaos run, which are deleted if the run agreed with its reference.

### What a simulation test does

`src/harness/protocol.rs` is the contract, and its module documentation is the schema: six
`LACTOSE_SOUR_*` environment variables (schema version 1) and a tab-separated record file
(format version 3). A test:

1. calls `Session::from_env()` and builds its world and executor from `Session::config()`;
2. opens `Session::recorder(name, &applied)`, where `applied` is the configuration the
   builders report they were built with, not a copy of the session's;
3. calls `Recorder::record(tick, hash)` at every sync point it hashes;
4. under a chaos seed, calls `Session::write_execution_log(name, bytes)` on every run.

Outside the runner the session is the production configuration and records nothing, so the
same test runs under a plain `cargo nextest run`.

The protocol module depends only on `std` and on nothing else in this crate. It is written
to move, unchanged, into a foundation crate outside the boundary that the harness test crate
and the tests of `sim` and the game crates depend on; a leaf crate such as this one cannot
be depended on by any of them. Until that crate exists the module lives here.

## Heavy commands

Several agent worktrees share one machine, each with its own target directory, so cargo's
locks never make one wait for another. `cargo xtask heavy [--slots <n>] -- <program>
[<arg>…]` runs the program only while it holds one of `n` machine-wide slots (default 2):

```sh
cargo xtask heavy -- cargo nextest run --workspace --no-tests=pass
```

- A slot is an exclusive lock (`File::try_lock`: `flock` on Unix, `LockFileEx` on Windows)
  on `slot-<i>.lock` in `lactose-heavy/` under the temporary directory. The slots are tried
  in order; while all are held, `heavy` says so once on standard error, naming the holders'
  process IDs where their owner files can be read, and tries again every 200 ms. There is no queue: whichever caller tries first
  after a slot frees takes it, so a script that runs wrapped commands back to back tends to
  win the gap between them over a waiter that polls. When it takes a slot, `heavy` prints
  `heavy: slot <i> after <n>s` to standard error and writes its token, `<pid>-<nanoseconds>`,
  to `slot-<i>.owner`.
- To see who holds the slots: `lsof +D "$TMPDIR/lactose-heavy"` names the processes with a
  `slot-<i>.lock` open. A hung program holds its slot until it is stopped.
- The program inherits the standard streams and the working directory, and `heavy` exits
  with its status, or on Unix with 128 plus the signal that killed it. A command line
  `heavy` cannot parse, or a program it cannot start, exits 2, the same as a program that
  exits 2.
- The lock belongs to the `heavy` process, not to the program, and the operating system
  releases it when that process ends however it ends, so a killed agent never leaves a stale
  slot. The program never inherits the lock's handle, so killing `heavy` alone releases the
  slot while the program lives on; stop the whole process group instead.
- The program runs with `LACTOSE_HEAVY_SLOT=<i>:<token>`. A `heavy` that finds it set, the
  slot locked and the token in `slot-<i>.owner` runs its program at once without taking a
  second slot, so a wrapped script may call `heavy` again without deadlocking. Any other
  value, such as one left to a program whose `heavy` died, is reported and ignored, and
  that `heavy` takes a slot like any caller, except in the instant after another caller
  takes that slot and before it writes its token. A holder clears its owner file when it
  lets the slot go, which closes that instant for a program that outlives a `heavy` that
  ended normally; a `heavy` killed by a signal leaves its token, so on that route the
  instant remains.
- `--slots` is a per-machine convention, not a setting: the bound holds only while every
  caller passes the same count. The default is what the agent definitions use; a caller
  with a different count breaks the bound for everyone. Likewise every caller must see the
  same temporary directory (`TMPDIR` on Unix, `TMP` or `TEMP` on Windows); on macOS it is
  per user.
- The directory, the file names, the default count and the variable are a protocol between
  every worktree on the machine, each at its own commit, so none of them changes in one tree
  alone; a change needs a cut-over the coordinator announces.
- The files are never deleted: deleting a held lock file lets a second holder in. Taking a
  slot refreshes the lock file's times, since macOS deletes files in the temporary directory
  untouched for three days.

Wrap: the first build of a fresh worktree or copy, even of one crate; workspace clippy and
the cross-target clippy runs; workspace nextest and workspace doc tests; `cargo xtask sour
run` in any mode; Miri and loom runs; and any loop of repeated test runs, `--stress-count`
included. Run one wrapped command at a time per target directory, since cargo would run a
second one only after the first while both hold a slot; chain several in one `sh -c`. Never
wrap a command that waits on another. Do not wrap: `cargo fmt`, `cargo xtask tiers`,
`boundary`, `features` and `vendor`, `cargo deny`, or a single nextest run over one crate
whose build is done. CI never uses `heavy`: its runners are single-tenant.

## Measurements

`cargo xtask measure (--all | <name>…) [--short] [--no-device] [--backend metal | [--driver
<name>] [--adapter <name>]] [--part <name>] [--out <dir>]` runs the measurements the
milestone criteria rest on and writes each one's result files to `docs/results` (or
`<dir>`, which must be inside the repository), every line of them cut of the machine's paths
(`docs/results/README.md`), with the header of `docs/plans/milestone-1.md`, section 4. The names, what each
runs and where each threshold is stated are in `docs/results/README.md`; `--all` runs every
one in that order and, when one fails, still runs the rest and exits 2 at the end. It runs
`cargo nextest run`, `cargo bench` and `cargo run`, all `--locked`, and their output goes to
standard error as it comes.

- Before the measurements, an ignored test prints the core topology the platform reports
  and the default executor's frame workers, which every file's header carries.
- A measurement that is a test prints each figure as a line `measure: <name> <value>`. The
  files carry those figures, the `.json` with each value a number where it reads as one
  (`true`, `false`, `null` or an array where it reads as that), and the `.md` with the
  test's whole output. A test that prints no figure, a figure line that does not read, or a
  figure named twice fails its measurement. nextest runs it with `--retries 0`, so that no
  failed attempt's output or time is read.
- `io-pool` is such a test and needs no device. It keeps its packs, about 28 MB each, in cargo's
  directory for a test's files and removes each as its arm ends. Its arms over a pack in no cache
  are macOS's: elsewhere their figures say why they are not read.
- A measurement on a Vulkan device (`extract-50k`, `remote-upload-5k`, `gpu-cost`) runs under the
  driver `--driver` names, `moltenvk` by default on macOS and `system` elsewhere, on the adapter
  `--adapter` names or the loader's first, with no layer: the inherited variables `gpu`
  clears are cleared, the loader's implicit and explicit layer paths are both the empty
  `target/measure/no-layers` (`VK_IMPLICIT_LAYER_PATH` and `VK_LAYER_PATH`), so that it looks
  in no other place for a layer, the Windows registry's among them, and no Metal validation is
  set. A loader made to skip a layer by `VK_LOADER_LAYERS_DISABLE` warns of each, which a
  measured run hears as a message and fails on, so no run sets it. The loader is the pinned
  SDK's (`vulkan-layer.toml`) on macOS and for a driver the SDK ships, the system's otherwise,
  and the driver's manifest is pinned as `gpu` pins it. No loader settings file is in reach,
  as for a `gpu` run (the XDG directories and the refusal described under "GPU runs").
  `vulkaninfo` (the SDK's on macOS, the one on the path elsewhere) runs once under
  the same environment before the first of them, and the run is refused where it does not
  start, runs past its deadline, exits with a failure, lists an instance layer or prints no
  list this tool reads. It is refused too, before anything runs on the driver, where
  `--adapter <name>` chooses no listed device (`measure::adapter_choice`).
  `lactose-rhi-vulkan` takes the loader's first adapter whose name contains the one asked, and
  `vulkaninfo` lists them in the loader's order, so a name chooses the device whose name alone
  contains it, or the device whose whole name it is where that device is listed before every
  other whose name contains it. Where its driver reports `VK_MSFT_layered_driver`, the loader
  lists a D3D12-layered device, `Microsoft Direct3D12 (<name>)`, after its native one, so the
  native device's whole name chooses it; where the layered one is listed first, the native
  name is refused. On Windows that driver has been Mesa's Dozen, which a run under `system`
  has the loader disable (`VK_LOADER_DRIVERS_DISABLE`, under "GPU runs"), so the loader lists
  the native devices alone; the rule stands for a loader older than 1.3.234, which ignores the
  variable and lists Dozen's, and for another layered driver. A run given a whole name is held
  to it whole: the device it names must have that name, not one containing it. A part of two
  devices' names is refused, the refusal naming the whole names that would choose one. Two
  GPUs of one name, as MoltenVK's and KosmicKrisp's `Apple M1` under `--driver system` on the
  M1, are refused whatever part or whole of it is given. A run is given the chosen name alone, as
  `LACTOSE_GPU_ADAPTER` or the client's `--adapter`, and one that `--adapter` reached with no choice
  fails (`measure::held`). The backend takes the device chosen only where its loader enumerates in
  the order `vulkaninfo` listed, so each test's `device.adapter` is held to it as a client run is: a
  test that names another device, or none, fails, and its file is not written. Each file's header
  adds the rows of the device its test named in `device.adapter`: its name and vendor and device
  ids, the driver's name, information and version, the device's and the instance's API versions, the
  loader (the pinned SDK's by its version, or the system's with the instance version `vulkaninfo`
  reports), the validation (off), the presentation (none: no surface, so no present mode or refresh
  rate), the memory type `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the ring's, and the
  environment set, a path inside the SDK written from `<sdk>`, one inside the repository relative to
  its root, and any other cut to its file name. A test that hears a message from the device fails.
  `--no-device` leaves them out of `--all` and refuses one named; the `measure` workflow passes it,
  since its runners have no device. `cargo xtask gpu` runs them too, short, under its validators.
  With no `--driver`, `gpu-cost` runs once under each of the host's drivers (MoltenVK, then
  KosmicKrisp, on macOS), each file named for its driver; before it the engine's shaders are cooked
  with the pinned Slang into `target/measure/shaders`, once a run, and under each driver a source
  salted for that run (`salted_source`) is cooked before the test's window opens.
- `triangle` is criterion 1's file, not a test: under each of the host's drivers it runs each canary
  of `gpu`'s plain validators (`Validators::Plain`), and under MoltenVK Metal API validation's
  through the Metal script, each in a process of its own, then the client binary, built in release,
  `--fixed 600 --backend vulkan`, under the environment `gpu` gives its tests, with the pinned
  layer: the binary's default backend on macOS is Metal, which this file does not run. Each is
  judged by `vulkan::judge`; the run also fails without an `Outcome` line, with fewer than its 600
  frames run, without the comparison, with a slot of no pixel surely its colour, or with a line
  logged at warn or above. The file records each canary's word, the `Outcome`'s figures and the
  criterion, and the measurement fails after writing it where the criterion is not met. It
  presents: the screen must be unlocked and the display awake. On Windows it runs under `--driver
  system`, with the SDK the pin names installed. With `--adapter <name>` the binary is given
  `--adapter <name>`, which the canaries' tests take as `LACTOSE_GPU_ADAPTER`; the canaries log no
  device, so nothing holds them to it, and they take the device chosen where their loader
  enumerates in the order `vulkaninfo` listed. The listing and the canaries load one loader on
  macOS and Windows; on Linux under `--driver system` the listing loads the system's and the
  canaries the pinned SDK's, so there the order is assumed of two loaders. The run is held to it
  (`measure::adapter_refusal`): a run that
  logged a `DeviceInfo` line naming another device, by a name that does not contain `<name>` or,
  where `<name>` is the chosen device's whole name, by any other, is refused, and the file keeps
  that line and the run's exit status alone; one that ended with a failure before it
  logged its device, its exit status and its last lines, the binary's error among them; one
  that ended well and logged none, its exit status. A refused run's figures and output are
  not written, its header's device is the one listed device `<name>` names, the one the
  canaries ran on, whose words stand, and the criterion is not met; standard error has the
  run's exit status, the refusal and its whole output. With the refusal of a name that chooses
  no one device (above), no other adapter's figures are filed under the machine name given for
  this one.
- `frame-pace` is not a test either (section "frame-pace" below).
- `scene-500k`, `scene-frame` and `memory-m3` are milestone 3's, and run on native Metal as well as
  under the Vulkan drivers. With neither `--backend` nor `--driver` they run on each of the host's:
  Metal, MoltenVK and KosmicKrisp in that order on macOS, `system` elsewhere. A backend that fails
  keeps none after it from running, and the measurement then fails. `--backend metal` runs them
  there alone; it is refused off macOS, beside `--driver` or `--adapter`, which name a Vulkan
  device, and for a measurement with no Metal run. `--adapter` alone names a Vulkan device, so it
  leaves Metal out. A run on Metal clears every variable a Vulkan run clears, Metal's validators'
  among them.
- `scene-500k` (`src/measure/frame.rs`) is an ignored test,
  `gpu::scene::the_fields_frame_at_each_station`, with two readings before it, each in processes of
  their own. First a Vulkan driver's layout, by `lactose-rhi-vulkan`'s timestamp tests: the two that
  write both timestamps in the work's own submit print the driver's verdict, `in-submit verdict:
  <work>: held` or `failed` with the rounds outside and the most any round was short of the host,
  and where both held the frames are read so. Otherwise they are read in the bracket, whose two
  tests are then run: one that fails leaves the driver with no layout, and no file is written. A
  test that prints no verdict fails the measurement. The test is told the layout in
  `LACTOSE_MEASURE_LAYOUT`. Then its pipelines, by `gpu::scene::the_fields_pipelines` run twice with
  `LACTOSE_MEASURE_PIPELINE_CACHE` naming one file in `target/measure/scene-500k/`, removed first
  and after: cold, and from what the cold run wrote.
- `surface-dispatch` (`src/measure/dispatch.rs`) is no test of its own: it gives `scene-500k`'s two,
  `the_fields_pipelines` and `the_fields_frame_at_each_station`, the engine's shaders cooked again
  with a `switch` of 1, 16, 64 and 128 surfaces in place of the shipped one, through
  `LACTOSE_GPU_SHADERS`. `src/measure/surfaces.rs` writes the surfaces from a fixed seed into a copy
  of `shaders/`, and refuses a shipped module in which it does not find the switch once. Four parts,
  in order, or one under `--part <name>`, which no other measurement takes:
  - `cooks` cooks each build into `target/measure/surface-dispatch/`, eight salted ones a backend
    among them, since a cold creation needs functions that Metal's own cache has never had. A build
    is refused unless the largest `switch` of the forward and the G-buffer fragment stages has every
    surface's case in the MSL and in the SPIR-V, every other stage is the shipped one byte for byte,
    and a salt changed both stages that hold the switch. It empties that directory first, removes a
    build it refuses, and once every proof holds writes the commit to `cooked-at` there: the parts
    after it refuse to run without that file, and the frames' and the creation's files print it.
  - `warm-up` makes the pipelines of the builds of 1, 16 and 128 once on each backend and writes no
    file. The frames' test makes them inside a job that 20 seconds abort, which a first compile of
    128 surfaces may pass, so it is run after the last cook and before the frames, and the test
    binary is not built again between the two.
  - `frames` reads the frames: on Metal six processes, 1, 16, 128, 128, 16, 1, held to
    `condition::trusted` one by one and to the rules in `dispatch.rs`'s comment, which were committed
    before a figure was read; under a Vulkan driver one process a build, held to nothing. A discarded
    set's files are written, say why, and fail the run.
  - `creation` makes the pipelines of all four builds, two cold processes and two warm a build on each
    backend. A salted build is used once, so a second creation wants the cooks again. A process that is
    killed or refused is recorded and the rest go on, but for its build's larger counts.

  With neither `--backend` nor `--driver` it runs on Metal and MoltenVK, and KosmicKrisp only where
  `--driver` names it. It cooks 19 times, `--short` cuts nothing of the cooks or the creation, and
  nothing but the next `cooks` deletes the builds. Not read: what surfaces that differ between
  neighbouring pixels cost, whether a sort by surface repays itself, and this measurement on a
  discrete GPU under Vulkan. The decision on `docs/proposals/artist-surfaces.md` says whether any is
  owed.
- `scene-frame` is `gpu --client`'s two fixed-frame runs, started and judged by the code that command
  uses (`src/client.rs`), after the canaries of the backend's validators.
- `memory-m3` (`src/measure/memory.rs`) runs the ignored tests of `lactose-app-client`'s `memory`
  target one at a time, one for each world, and writes one file a backend with a section each. A
  test is the parent of the process it measures and starts it itself, under the system's `time -l`
  on native Metal alone; the tool drops the variables macOS finds the Vulkan loader by. A figure
  every world prints, the device's and the workers', is kept once, and one that differs between
  two worlds fails the measurement. Its figures are counts and bytes, so no state of the machine
  refuses its file.
- A milestone 3 file's header carries the machine's facts and its state before, during and after the
  run (`src/condition.rs`; the fields are in `docs/results/README.md`), and `scene-500k`'s is
  written only where `condition::trusted` finds nothing against the reading: no battery, no sample
  that could not be read, no cap of power or heat the first sample did not show (one there from the
  start, a low-power mode among them, is stated in the header and refuses nothing), no parting of
  the wall clock and the steady one by more than 2 s, which is a machine that slept or a clock that
  was set, no frame that read no time, no layout that did not hold. An NVIDIA GPU's power cap is
  named with the limit it holds the GPU to, so a limit that moves under it is a cap the first sample
  did not show, and one that moves with no cap active is stated for each sample. A refused run
  prints its figures, `not recorded`, and fails with every reason and the names of any files an
  earlier run left there. On Linux the state is not read, so every file is refused there.
- `rhi-conformance` is criterion 2's file, not a test: it runs this binary's own `gpu --driver
  <name> --only vulkan` (section "GPU runs" below) under each of the host's drivers, as
  `gpu-cost` does, and again with `--gpu-assisted` under each that takes it (not MoltenVK,
  whose SPIRV-Cross fails on the layer's instrumented shaders), `--adapter` passed on with
  `--driver system` alone. Each run's report, `target/gpu/<driver>-vulkan[-gpu-assisted].txt`,
  removed before the run so that no earlier one is read, is written out as
  `rhi-conformance-<driver>[-gpu-assisted]-<machine>-<date>.md`, under a header of its own,
  since the run is validated and no timed one: the CPU, the commit, the command and what it
  ran, the load, the adapter (`DeviceInfo`'s, and whether it is the device `--adapter` chose,
  which the gate fails where it is not), the device as
  `DeviceInfo` reports it, the driver, the shaders, and the Validation row, the layer's version
  and its library with the validators' and Metal's settings and the layer's wait, then the rest
  of the environment and the inherited variables cleared. Then the plan's four contents: the cases run, counted by
  verdict and each with its own; the capabilities the device reports, from `Capabilities`; each
  canary's verdict and every message it heard; and the count of every other message by source,
  `Validation` and `Driver` through the debug messenger and the lines of the driver's or
  Metal's own log. Every path is cut as a device file's is, and in a message's text the SDK's
  directory is `<sdk>`, the repository's `.` and the home directory `~`. A run whose gate
  fails writes its file and fails the measurement. `--short` cuts nothing of it, and `--all`
  runs it last.
- `spike-net` runs the netcode spike's ten-minute replays one `cargo nextest run` at a time;
  each prints its report as one JSON object, whose values the files carry under
  `<scene>.<clock>.` (nested keys joined by dots, an array as its JSON text), with the
  replay's seconds from its first line of output to its report, the build left out, as
  `<scene>.<clock>.wall_s`. A replay that prints no report, or two, or a
  line opening with `{` that is not one, fails the measurement, and so does one whose
  `server_frozen_ticks` is not 0 (a server frame with its region not `Simulated`) or whose
  `prediction_fixed_and_proxies` is over 64 (plan decision 5.5): no file is written then.
  The replays run on the spike's four workers whatever `LACTOSE_MEASURE_WORKERS` says, and
  the header's Workers row says so.
- The cost tests run on N frame workers: the performance cores the platform reports or, on
  a part that reports no core types, its physical cores, at most eight (the plan's section
  4). `LACTOSE_MEASURE_WORKERS=<n>` sets N instead: a count above zero, refused before
  anything builds otherwise, passed to the tests and recorded in the header (not to
  `spike-net`'s replays, above). Empty, it is unset, here and in the tests.
- `--short` sets `LACTOSE_MEASURE_SHORT=1` for the tests and `WHISK_BENCH_RUNS=100` for the
  benchmark, cuts `spike-net` to the dynamic capsule on each clock, since a replay is ten
  minutes of ticks however it runs, and names the files `…-short`. It cuts nothing of
  `headless-120`, which has no
  repetitions, or `edit-to-playing`, which keeps its five so that a runner's short run still
  yields the criterion's figure, and leaves their files unmarked.
- The machine in the file names is `LACTOSE_MEASURE_MACHINE` where it is set, else a slug
  of the CPU's model name, or of `PROCESSOR_IDENTIFIER` on Windows (the WHISK benchmark's
  rule, so that its files and these share the name). The benchmark's summary is prefaced
  with this command's rows: the command, the profile, the operating system and the load.
- The load is `uptime`'s averages before and after a run; on Windows, the processor's mean
  idle share over it, which Windows PowerShell samples every second from WMI's
  `Win32_PerfFormattedData_PerfOS_Processor` (`PercentIdleTime` of `_Total`), the first
  sample dropped. Where there is none the row says why: Windows PowerShell could not be
  started, or the run's seconds and that the sampler printed no sample, or only the first,
  in them, which a run shorter than PowerShell's start and two samples a second apart gets
  (the Windows laptop's `physics-phase` and `rollback-seven-ticks` files of 2026-11-15). Every
  command but `edit-to-playing`, whose builds are what it measures, first builds what it
  runs with cargo's `--no-run` form of the same command (`cargo build` for `headless-120`)
  before the window opens, so the window holds the run and not its build, on a cold tree
  too, though a load average taken just after that build still carries it; a failed build
  fails the measurement. The
  sampler wakes WMI once a second during a Windows run,
  a perturbation not measured. The Windows CPU row is the registry's
  `ProcessorNameString`. The Windows paths have not been run.
- `edit-to-playing` builds in a detached worktree of `HEAD` under
  `target/measure/edit-to-playing/`, removed again when it ends, with a target directory of
  its own that it keeps for the next run's warm build. Its Commit row is `HEAD` without
  `-dirty`: local changes are not measured.

It loads the machine for minutes: under other agents' load, wrap it in `heavy`, and read its
numbers as steering only. The numbers that prove a criterion come from a quiet machine.

### frame-pace

`frame-pace` is the milestone 2 plan's row of that name (D162): the client binary, built in release,
paced by its timer root with `--stamps` (`crates/app-client/README.md`, "Stamps"), under the
environment of the measurements on a device, no validator on, once under each of the host's drivers,
each driver's files named for it, each run given `--backend vulkan`. It presents: the screen must be
unlocked and the display awake (`caffeinate -d` on macOS).

- **The display's rate.** On macOS `tools/xtask/display/rate.swift` prints a line for each
  active display, the main one marked: its mode's rate (`CGDisplayModeGetRefreshRate`), its
  display link's nominal period as a rate, and its screen's `maximumFramesPerSecond`. The
  main display's mode's rate is the one used, its link's where the mode reports 0; the window
  opens on the main display, and the file names the source, the others beside it, and every
  other display's rate. MoltenVK reports a swapchain's refresh as 10^9 over the mode's rate of
  the screen its layer is on, truncated to whole nanoseconds, falling back to
  `maximumFramesPerSecond` only where the mode reports 0, and to 60 where that is 0 too.
  Elsewhere the rate is unread, and the file says so. `lactose-rhi-api`'s swapchain reports
  no refresh, so none is recorded from it.
- **The runs.** A real-time run, 60 s (12 s under `--short`), which is both the plan's shown
  run of ten seconds or more and its run of a minute at real time. Where any present call
  found a source of display times and the display's rate is read, the floor run, 60 s (20 s
  short), at the time scale `pace::floor_scale` gives from that rate: frames a thousandth
  slower than half the display's rate. The scale is whole thousandths (`TimeScale`), rounded
  down: at 60 Hz the plan's 0.4995 is 0.499, about 0.2% slower than half the rate, a sweep of
  the refresh in about 8.3 s. No floor run is made for either of two causes, which the file
  names: off macOS `lactose-rhi-vulkan` has no host clock to pair display times with, so its
  swapchain reports none and Windows and Linux record `no floor: the swapchain reports no
  display times`; on macOS, where the script fails, the file records `no floor: the
  display's rate is unread`, and no refresh is fitted from the real-time run instead: its
  frames are paced at the ticks, and on a display faster than them each gap between display
  times is a multiple of the refresh. A floor run that swept fewer than twice is recorded as
  no floor, nothing is read against it, and it is run again (`floor_again`) at the scale from
  its own fitted refresh. On Windows the real-time run is made again minimised
  (`--minimised`). With `--adapter <name>` each run gives the binary `--adapter <name>` and is
  held to it as `triangle`'s is: a run refused, for a `DeviceInfo` line that names another
  adapter or for none, fails the measurement, its output printed, and no file is written for
  that driver.
- **The reading** (`src/pace.rs`). A display report earlier than its present's return is no
  display and is dropped and counted (`display.dropped_before_return`); a present with no
  report kept is counted (`display.missing`), those dropped by order and the last calls' among them,
  whose reports no later call reads. The floor run's refresh is fitted freely to its display times
  from the reported refresh by least squares against each time's refresh index, the window doubling
  from 32 periods so a report off by a part in a hundred keeps each time on its own refresh
  (`fit.hz`, and `fit.from_reported_parts_per_10000`). The sweeps are the latches' phase
  against that refresh, unwrapped from one latch to the next. The grid test is D162's
  (`grid.*`): the reported period refined by that fit, moved five parts in 10,000 at most, and
  held where 99 in 100 of the display times lie within a tenth of the period of their
  circular mean phase; refused where they do not, or where the free fit lands past the bound.
  Each run's figures are prefixed `real.`, `floor.`, `floor_again.` or `minimised.`: the
  `info` stamps; the frames' lateness (the first tick's start against the deadline the root
  slept to), split into the timer's wake (`lateness.wake`, the deadline to `Shown::frame`'s
  call) and the engine's start (`lateness.start`, the call to the first tick), also by what
  the frame before did (`lateness.after_*`: what it deferred; `joined_at_limit` where its call
  returned at or after this frame's deadline less `JOIN_MARGIN`, its join having waited to its
  limit; `joined` where it returned sooner; `nothing_joined`; `first`), and `Shown::frame`'s
  time (`frame_call`); each outcome's count (`joined.*`, `deferred.*`) and `behind`; `stats`;
  the record (job start to `draw`'s return), its greatest width (`width.max`, and
  `width.at_frame_worker_count`, the records as wide as the frame-critical workers) and the
  longest closure (`longest_job`), both unread where `info recorders` reads `absent`; the
  submit, those that began during a present's driver call (`submit.began_during_driver`,
  `submit.began_during`) and the rest (`submit.began_outside`), and on a shared queue the
  hold
  (`draw`'s return to the submit's entry); each present call's parts with P90: its waits (for
  its last read, the resize and, where the present side holds its bound of four encoders,
  the oldest one's read; none waits for the present's own submit), the acquire, the record
  (the encoder's reset or creation and the blit's recording), the
  driver's call (the wait for the image's last-present fence, then the submit and the present
  under the queue's lock), the rest and the whole; `waiting`'s greatest and the share of calls
  that reported two or more, a count that includes presents displayed and not yet reported,
  and `undisplayed.*`, the same of the presents not yet displayed by their own display times;
  the image counts; the latch's age at the call's return and at the display, an age below
  half the floor's median dropped and counted, and the latches' phase against the refresh
  (`latch_phase`), on which the median age at the display depends. Each is P50, P99 and the
  greatest, in microseconds. Then the flag (`flag.waiting_stayed_low`) and D162's four
  readings (`reading.*`): reading 1 fires only on the submits that began during a driver
  call, a submit that began before one and ran into it being chosen by its own length and so
  its own cost: on a shared queue where their P99 is as long as the driver call's, and on two
  queues, where beginning during one is no wait by itself, where their P99 exceeds the P99 of
  the submits begun outside one (`submit.began_during.excess_p99_us`, negative where under)
  by more than the latter's own spread from P50 to P99, the submit's variation in the same
  run; a missing `info join_margin_ns` is written `unread: no join_margin_ns`, so that a file
  without it does not read as a run in which no join waited to its limit, and a missing `info
  shed_depth` is written `unread: no shed_depth`: it stops reading 3's comparison with
  `SHED_DEPTH`, and nothing more;
  the lateness is read at its P99 against D144's 1 ms on Windows and D156's 50 µs on macOS,
  the frames over it counted beside it (`lateness.over_limit`, and
  `lateness.over_limit_by_the_wake`).
- **What it cannot read.** Whether the window was occluded (`lactose-platform` forwards none
  of winit's `WindowEvent::Occluded`) and whether another client was drawing are not read;
  the header says so. `waiting` and `undisplayed` do not tell a covered run: MoltenVK reports a
  present the display never took as displayed (`crates/rhi-vulkan/README.md`), so both stay
  short, 3 at most while covered and 2 once in view in one run of the paced client, and
  KosmicKrisp reports none. Native Metal, on which no run here is made, reports no covered
  present: stamps taken there by hand (`--backend metal --stamps`) read a `waiting.max` of the
  client's bound, 64, with `display.kept` and `undisplayed.max` 0. Where the swapchain reports
  no display times the file says why:
  `lactose-rhi-vulkan` reads them from `VK_GOOGLE_display_timing` alone, and D162 admits
  `VK_EXT_present_timing` and `VK_KHR_present_wait`'s completions only once a run shows they
  follow the display. The record's width is counted by thread, each frame-critical worker
  being one. The stamps take a lock each while a run takes them.

## Slang

`cargo xtask slang` installs the Slang release that `tools/cook/slang.toml` pins (decision 5.8
of the milestone 2 plan) and prints its `slangc`, which `ricotta --slangc` takes. The pin is
the version and, for each of `linux-x86_64`, `macos-aarch64` and `windows-x86_64`, the
release archive's URL and SHA-256; the pin is refused if a host is missing or another is
named, a digest is not 64 lowercase hexadecimal digits, or a URL is not that version's and
host's archive.

- The archive is fetched with the host's `curl` into `target/slang/download/` and refused,
  and deleted, unless its SHA-256 is the pin's. A download whose digest is already the pin's
  is not fetched again.
- It is unpacked with the host's `tar` into `target/slang/<version>.partial/`, its `slangc`
  must report the pinned version, and the directory is then renamed to
  `target/slang/<version>/`: an interrupted install leaves nothing that passes for one.
- With the pinned release already installed it does nothing but print the path.
- On Windows `curl` and `tar` are the copies in `System32`, since a `tar` found first on the
  path (Git's) reads `C:` as a remote host.

The cook's own copy of the pin is the same file, read at build time: a `slangc` that reports
another version, the SDK's among them, is refused by the cook too.

## GPU runs

`cargo xtask gpu [--driver <lavapipe|moltenvk|kosmickrisp|system>] [--adapter <name>] [--only
<metal|vulkan>] [--gpu-assisted] [--cooked <dir>] [--client]` is the command decision 5.10 of the
milestone 2 plan names. It cooks, then runs the Metal step on macOS and the Vulkan step on
every host the layer's pin names; `--only` runs one of them, and the Metal step asked for on
another host than macOS exits 2. The Metal step is the same under each driver name, since the
driver selects a Vulkan loader's environment and the Metal step uses none.

With no `--driver`, on macOS, it is the M1's gate (the owner's ruling of 24 December 2026,
D154): the Metal step, then the Vulkan step under KosmicKrisp, and a failure of either fails
the run. `gpu --gpu-assisted` with no `--driver` runs the same two, the Vulkan step under
GPU-assisted validation. KosmicKrisp runs without Metal's validation because its queue aborts
under API validation and its heap's textures are not resident under shader validation, defects
of that driver. A measurement's drivers are a list of its own, which keeps both
("Measurements").

MoltenVK is run by hand, `gpu --driver moltenvk --only vulkan`, before the merge of a change to
any of these, and a failure there holds the merge as the gate's does:

- `lactose-rhi-vulkan`, its swapchain among it;
- `lactose-render-graph`;
- a pass or barrier `lactose-renderer` or `lactose-terrain` records.

Each of the two drivers catches a missing barrier the other misses: MoltenVK the local read's,
by its pixels, and KosmicKrisp the one between two dispatches, which Metal's serial compute
encoder hides under MoltenVK. MoltenVK also runs under Metal API and shader validation, and it
runs what KosmicKrisp skips, so the M1's gate runs none of it: the cases of two queues, since
KosmicKrisp has one for graphics and compute, and the 21 cases of a swapchain on a headless
surface (`VK_EXT_headless_surface`), 20 of `lactose-rhi-vulkan` and one of
`lactose-app-client`. The layer's instrumented shaders fail in its SPIRV-Cross, so it is not
run with `--gpu-assisted`.

On another host a run names its driver, and on Windows it is `system` alone. `--driver <name>`
runs one driver, and `--adapter` goes with `--driver system` alone, given once and not empty. Before anything runs, the Vulkan
step's `--adapter <name>` is held to the devices `vulkaninfo` lists under the driver with no
layer, by the rule a measurement's is held to (`measure::listed_choice`, "Measurements"): a
name that chooses no device, a part of none's name or of two's that is neither's whole name
listed first, exits 2 having run nothing. Each test and client run is given the chosen name
alone, and a step that `--adapter` reached with no choice fails (`measure::held`). A client run
is held to the device chosen, whole where a whole name was given. The device tests are held
through one of them, `device_reports_its_driver_and_sends_nothing_when_clean`, whose
`DeviceInfo` line the report keeps: where it names another device, or the test logs none or
does not run, the step fails (`measure::logged_refusal`). Each device test makes its own
device in a process of its own under the step's one environment, so the others are held to
the same device only by the loader enumerating alike in each, as one loader with the same
drivers and the validation layer does. Two GPUs of one name are refused whatever part or whole
of it is given; on the M1 under `--driver system` MoltenVK's and KosmicKrisp's devices are both
`Apple M1`, so there `--adapter` chooses none. Every step runs before a failure fails the run,
so each writes its report.

1. It installs the pinned Slang as `slang` does, and cooks `shaders/` with `ricotta --slangc
   <it> --code target/gpu/code --shaders target/gpu/shaders` into
   `target/gpu/shaders.pack`, removing the code and shaders of an earlier run first. With
   `--cooked <dir>` it cooks nothing and takes the code in `<dir>`, which `ricotta --code`
   wrote on another runner; that is the Metal step's alone, so it needs `--only metal`.
2. It runs `swift tools/xtask/metal/pipelines.swift`, the command-line tools' `swift`, under
   Metal API validation (`MTL_DEBUG_LAYER=1`, warnings to the log) and Metal shader validation
   (`MTL_SHADER_VALIDATION=1`, reports to standard error), as the Metal spike set them:
   - first each validator's canary, in a process of its own: an unbound buffer, which API
     validation must abort on with `missing Buffer binding at index 0`, and the `canary`
     kernel's store past a buffer's end, at offset 4194304, which shader validation must
     report and let the process complete. The wording differs between Xcodes, so `CANARIES`
     in `src/main.rs` lists each phrasing seen, compared without regard to ASCII case (Xcode
     16.4 writes `buffer`): for the store, `Invalid store in 'device' or 'constant' address
     space at offset 4194304, executing compute function: "canary"` (Xcode 27.2) and `Invalid
     device store at offset 4194304, executing kernel function: "canary"` (Xcode 26.6). A
     canary that is silent, or says only something else, fails the run;
   - then the step: the device is the first of `MTLCopyAllDevices`, and the run fails with
     none. It prints the device's facts: its name, its argument buffers tier, its highest
     Apple GPU family and whether it is of the Metal 3 family. Code that takes the heap
     needs argument buffers tier 2, for 1024 textures in one argument buffer, and fragment
     code that reads a colour needs an Apple GPU family, for framebuffer fetch: the step
     fails naming each one the device lacks, before it makes any pipeline state;
   - each cooked MSL is compiled at run time as MSL 3.1 and each metallib loaded, and each
     makes a pipeline state with every function constant given the zero of its type, the
     `MTLDataType` of its MSL type, which the cook holds to the cooked format's
     `ConstantType` (the step reads the code alone, which `--cooked` takes from another
     runner, and not the pack the format is encoded in): a
     source's fragment entries each with its one vertex entry, a vertex entry alone as a
     depth-only pipeline, a kernel as a compute pipeline. No pipeline is run, so shader
     validation is loaded, as its canary shows, and sees no execution of the engine's code.
3. Every line the step writes on standard error counts, except the two validators' banners,
   and one fails the run. It writes `target/gpu/<driver>-metal.txt`: the driver, the Slang
   version or the directory the code was taken from, the validators and what each canary
   was heard to say, as the validator wrote it, so a run shows a runner's wording, the
   device's facts, the system's version, one line per pipeline state, and the messages
   counted.

   Then it runs the device tests on native Metal, where the step cooked the code itself and
   the device's facts show `lactose-rhi-metal`'s required set (argument buffers tier 2, an
   Apple GPU family, the Metal 3 family): every ignored test of `lactose-rhi-metal`'s
   `integration` binary, then of its library, then those of the render graph's and the
   renderer's `integration` binaries in their `device` modules, of `lactose-app-client`'s
   in its `recovery::metal::` module, of `lactose-terrain`'s in its `device` module and of
   `lactose-app-client`'s in its `gpu::scene::` module, `scene-500k` run short with its figures
   discarded (`LACTOSE_MEASURE_SHORT=1`, set for every test of the step)
   (`METAL_TESTS` in `src/main.rs`), each in a process of its own on the system's default
   Metal device, with `LACTOSE_GPU_SHADERS` naming the cooked shaders,
   `LACTOSE_GPU_BACKEND=metal`, by which the
   render crates' tests make a `MetalDevice` and read the cooked MSL, and an inherited
   `LACTOSE_GPU_ADAPTER` cleared, under both validators set as above. The Vulkan step clears
   `LACTOSE_GPU_BACKEND`, so the same tests run there on the driver's device. API validation's
   canary goes first, `canary_metal_api_validation_asserts_on_a_buffer_never_bound`, a dispatch of a
   kernel that reads a buffer at an index no call binds: it must end on `SIGABRT` with API
   validation's assertion (`missing Buffer binding at index 2`, in either case), which is its
   report. Shader validation's canary goes second,
   `canary_metal_shader_validation_reports_a_read_past_a_buffer`, a read past a buffer through an
   address in push bytes, whose report (`Invalid load in 'device' or 'constant' address space`) the
   run must hear; a canary the binary does not hold fails the step. Each test is judged as the
   Vulkan step judges one under Metal's validation (5.): no report of shader validation's but the
   canary's, no assertion of API validation's, no other line of the system log, and both banners
   unless it says it skipped. The entries are appended to the report under `tests:`, with the count
   failed. On another device, such as the hosted runners' paravirtual one (`Metal 3 no`,
   verification row 188), or with `--cooked`, which brings no cooked shaders, it runs none and the
   report says why. An entry of `METAL_TESTS` whose binary and prefix hold no ignored test fails the
   step, named, as does an entry of the Vulkan step's `DEVICE_TESTS` (`taken` in `src/main.rs`), so
   that a renamed module or binary is not a step that runs nothing and passes. A test that
   `METAL_API_ALONE` names runs a second time, after the pass under both, under API validation
   alone, with shader validation's variables cleared from what it inherits: there API validation's
   banner alone is asked for, and shader validation's counts as a line. Shader validation serialises
   the GPU's work, which hides a hazard that a dropped fence or wait leaves, and slows what a test
   times; so the named are the readbacks of decision 5.18 of the milestone 3 plan whose writer lags
   (a declared reader after a lagging writer, an indexed indirect draw after a lagging dispatch, the
   same draw after a dispatch of its own submit, as a frame's cull and draw are, the aliases of one
   block, a heap slot under a pending frame), a point signalled after lagging work, the GPU time of
   work of a known length, and the GPU time of a frame another queue's lagging submit overlaps, all
   of `lactose-rhi-metal`'s `integration` binary; and of the renderer's, the cull at each station,
   whose workgroup memory a compiler that moves a read past a barrier races, which shader
   validation hides (`crates/renderer/README.md`, "The scene's shader interface"), and the band's
   loop on Metal, in which no filler may overlap a frame, an overlap shader validation's
   serialising cannot show (`crates/renderer/README.md`, "The frame's cost by stage"); and a
   held frame's skinning, which reads its own region's palettes while the host writes the next
   region's, a slot rewritten while a pending frame reads it (`crates/renderer/README.md`,
   "Skinning"). Each is named
   with the index in `METAL_TESTS` of its binary, runs after that binary's pass, and fails the step
   where that binary does not hold it.
   Of `lactose-terrain`'s `integration` binary it names the held frame, whose copy reads a
   staging slot the host would write again were the slot freed before the frame's point
   (`crates/terrain/README.md`, "Proof").
   And it names the tests that have something to show of a binary archive, which
   `lactose-rhi-metal` neither opens nor writes under shader validation
   (`crates/rhi-metal/README.md`, "The pipeline cache"): the suite's three cases of the pipeline
   cache, that crate's five of the archive in its `integration` binary and six of it in its
   library, and the renderer's pipelines made cold and warm. A test that says it skipped fails in
   this pass, which is there for what it shows. Every process of the step is run with
   `METAL_DEVICE_WRAPPER_TYPE` cleared, which turns Metal's validators on beside the settings.

   Every test binary of the Metal and Vulkan steps, and of `measure`'s canaries, is run from
   a hard link (a copy where the file system cannot link) in `target/gpu/bin/`
   (`target/measure/bin/`), not from cargo's `deps` directory: a process that makes a Metal
   device lists its binary's directory, since `MTLCreateSystemDefaultDevice` asks IOSurface
   for the GPU's policies, which reads the main bundle's info dictionary, which for a binary
   outside a bundle looks through that directory for localisations (macOS 27.2; `test_binary`
   in `src/vulkan.rs`). A `deps` directory gathers every build's files: on the M1 one of
   685,550 entries cost each test 4 to 10 s before its device, and the Metal step 18 minutes.
4. The Vulkan step runs every device test: each ignored test of the test targets
   `DEVICE_TESTS` in `src/main.rs` lists, which are `lactose-rhi-vulkan`'s library's unit
   tests, of its `canary` and `swapchain` modules alone, so that no other ignored unit test
   runs as a device test, its `integration` binary, the `device` modules of
   `lactose-render-graph`'s and `lactose-renderer`'s `integration` binaries, the
   `extract`, `upload` and `gpu` modules of `lactose-app-client`'s, the measurements on a device,
   whose figures are discarded (every device test runs with `LACTOSE_MEASURE_SHORT=1`,
   which only they read), and its `recovery::vulkan::` module, and the `device` module of
   `lactose-terrain`'s, whose draw's time runs short, its figures discarded, unless
   `LACTOSE_GPU_TERRAIN_TIME` is set, which no step sets, each in a
   process of its own, built with `cargo test --no-run` and run by its exact name. Under each driver it sets the loader's environment for its children:
   - the layer is the Khronos validation layer of the Vulkan SDK that
     `tools/xtask/vulkan-layer.toml` pins, refused unless its manifest names the pinned layer at
     the pinned version and then unless its library's SHA-256 is the pin's: the manifest first,
     so that another SDK, which the installer's `VULKAN_SDK` names once a later one is installed,
     is refused as that SDK and not as a digest. On Linux the SDK's archive is fetched into
     `target/vulkan-sdk/`, refused unless its SHA-256 is the pin's (LunarG's published
     digest), and its loader, layer and manifest unpacked; on the Mac the SDK is the one the
     installer put at `VULKAN_SDK`, or at `~/VulkanSDK/<version>/macOS`; on Windows the one
     LunarG's installer, run as administrator, put at `VULKAN_SDK`, or at
     `C:\VulkanSDK\<version>`, its layer `Bin\VkLayer_khronos_validation.dll` and its manifest
     `Bin\VkLayer_khronos_validation.json`, and an SDK that is not there is an error that names
     the installer's url and SHA-256, which the tool never fetches (section "The Windows pin"
     below). The loader is the SDK's (`LD_LIBRARY_PATH`, or on macOS
     `DYLD_FALLBACK_LIBRARY_PATH`, since `DYLD_LIBRARY_PATH` would also load the SDK's copy of a
     driver the loader opens by its absolute path, and the loader reports the difference); on
     Windows the system's, which the GPU's driver installs, with no library path set;
   - the layer is loaded as an implicit layer, from a copy of its manifest under
     `target/gpu/layers/` that names its library by its absolute path. `VK_IMPLICIT_LAYER_PATH`
     is that directory, which the loader then reads in place of every other place it looks for
     an implicit layer: no layer the machine registers joins the run, the Windows registry's
     `ImplicitLayers` (a capture tool's hook and the GPU driver's own layer, on a Windows
     desktop) and Linux's `/usr/share/vulkan/implicit_layer.d` (Mesa's device-select layer, on
     the CI runner) among them. `VK_LAYER_PATH` is an empty directory, which hides the explicit
     layers, the SDK's own registry entry among them; a measured run sets both paths to it. On
     Windows the second is needed even where no explicit layer is installed: with the implicit
     path alone the loader still reads the registry's `ExplicitLayers` key, and where the key is
     absent it sends "Registry lookup failed to get layer manifest files" as a warning through
     the debug messenger, which failed a clean device test on loader 1.4.357 and would fail a
     measured run. `VK_ADD_IMPLICIT_LAYER_PATH` would add the directory beside
     the machine's layers, and no run sets it. A layer forced through `VK_INSTANCE_LAYERS` or
     `VK_LOADER_LAYERS_ENABLE`, or found twice, makes the loader warn, and the warning reaches
     the debug messenger, which counts it. In an elevated process the loader ignores the
     layer and driver path variables, `VK_LOADER_LAYERS_DISABLE` and the filters
     (`VK_LOADER_LAYERS_ENABLE` and the like), which it reads through `loader_secure_getenv`,
     though it still reads `VK_INSTANCE_LAYERS` (loader 1.4.363, `loader.c` and
     `loader_environment.c`): on Windows a run is refused where `whoami /groups` lists an
     integrity level of high (`S-1-16-12288`) or above. A loader settings file, which Vulkan
     Configurator writes, names the layers the loader loads, and the loader reads it before
     these variables: off Windows every run sets `XDG_CONFIG_HOME`, `XDG_DATA_HOME`,
     `XDG_CONFIG_DIRS` and, but under `system`, whose drivers are in the system's data
     directories, `XDG_DATA_DIRS` to the empty directory, and a run is refused, naming the
     file, where `vulkan/loader_settings.d/vk_loader_settings.json` is under any directory the
     loader would still look in (those variables, `/etc` and `/usr/local/etc`, in the
     loader's order); on Windows where the registry's `SOFTWARE\Khronos\Vulkan\LoaderSettings`
     key holds a value under `HKEY_CURRENT_USER` or `HKEY_LOCAL_MACHINE`. A validated run is
     refused too where the layer's own settings file is in reach, which would set what the run
     does not: under `Software\Khronos\Vulkan\Settings` of either hive on Windows, at
     `vulkan/settings.d/vk_layer_settings.txt` under `XDG_DATA_HOME` (else
     `~/.local/share`) elsewhere, and as `vk_layer_settings.txt` in the test's working
     directory on every host. The refusal is checked where each process starts, the gate's
     tests from the repository's root and the client and the triangle from their own
     directories. Before the run sets its own, it removes these
     inherited variables (`CLEARED` and `CLEARED_PREFIXES` in `src/vulkan.rs`): the
     families `VK_KHRONOS_VALIDATION_*` and `VK_LAYER_*` (the layer's settings under both
     the names its manifest gives, and the layer paths), `VK_LOADER_*`, MoltenVK's `MVK_*`,
     Mesa's `MESA_*` (KosmicKrisp's and lavapipe's) and Metal's `MTL_*`, and by name
     `VK_INSTANCE_LAYERS`, `VK_ICD_FILENAMES`, `VK_DRIVER_FILES`, `VK_ADD_DRIVER_FILES`,
     `VK_ADD_LAYER_PATH`, `VK_IMPLICIT_LAYER_PATH`, `VK_ADD_IMPLICIT_LAYER_PATH`,
     `DYLD_LIBRARY_PATH`,
     `METAL_DEVICE_WRAPPER_TYPE` (which turns Metal's validators on, as `MTL_DEBUG_LAYER`
     does), `LACTOSE_VALIDATION_OFF`, `LACTOSE_GPU_ADAPTER`, `LACTOSE_GPU_SHADERS` and
     `LACTOSE_LAG_FIRST_ROUNDS` (which starts every lag's timing elsewhere, for a run by
     hand) and `VK_QUEUE_THREAD_DEFAULT_TIMEOUT` (the layer's wait, below). It
     names each it removed in its file. A driver's other variables are not cleared. What a
     run needs of them it takes as an argument, or sets itself after the removal;
   - the driver is `VK_DRIVER_FILES`: lavapipe's manifest in `/usr/share/vulkan/icd.d/`,
     MoltenVK's or KosmicKrisp's in the SDK's `share/vulkan/icd.d/`; under `system`, on Windows
     the only driver a run takes, the loader's own search, which every process of a Windows
     run, `vulkaninfo`'s among them, narrows by `VK_LOADER_DRIVERS_DISABLE=*dzn_icd.*`:
     the loader then loads no Mesa Dozen, the Vulkan driver on Direct3D 12 that it finds in
     Microsoft's Direct3D mapping layers package, which lists a D3D12 device of each adapter
     and of WARP, and wrote `MESA: error: ID3D12DeviceFactory::CreateDevice failed` into a
     laptop's device test that passed. The loader compares the glob, ignoring case, with each
     driver manifest's file name, `dzn_icd.<arch>.json` on every architecture; it honours the
     variable from 1.3.234, and warns of each manifest it disables through the debug
     messenger chained at instance creation (loader 1.4.363, `loader_icd_scan`).
     `lactose-rhi-vulkan`'s messenger passes that one notice to no sink (D168), so the run
     hears nothing of it. Under
     `system` `--adapter <name>` selects the device by a part of its name
     (`LACTOSE_GPU_ADAPTER`, which the tests' request reads, and the client's own `--adapter`,
     step 7);
   - the validators are core, synchronisation (with its check of a load after a store) and
     thread-safety validation; with `--gpu-assisted`, GPU-assisted validation and
     thread-safety validation, with core and synchronisation validation off, as the layer
     advises beside it, and its note of the features it turns on for its instrumentation
     filtered (`WARNING-Setting-Limit-Adjusted`). Its safe mode is on, which skips an access
     its instrumentation finds invalid and still reports it: without it the access is made,
     and under lavapipe, a CPU driver, the heap canary's slot past the heap is read as a host
     pointer and the process dies before the layer reads its report back (the nightly of 23
     November 2026). The sanitizer, which safe mode would also turn on, is off, so the run
     checks what it checked before. The layer's wait for its queue thread to retire a submit
     that a host's wait or read found complete is 60 seconds
     (`VK_QUEUE_THREAD_DEFAULT_TIMEOUT=60`, `LAYER_TIMEOUT` in `src/vulkan.rs`; the layer's
     `GetCondWaitTimeout`, 120 seconds from the wait in a release build by default): a test
     the layer holds there in its first minute fails with its
     `INTERNAL-ERROR-VkSemaphore-state-timeout` warning through the debug messenger, where at
     the default it was killed at its deadline saying nothing. The deadline counts from the
     process's start, the layer's wait from each wait. Two
     tests' processes take a setting of their own beyond the run's
     (`Validators::test_settings`): `conformance::submits_racing_on_one_queue_keep_their_order`
     and `lactose-renderer`'s `device::lighting::frames_in_flight_report_each_its_own_bins` run
     with the layer's post-processing of descriptor indexing off
     (`VK_KHRONOS_VALIDATION_GPUAV_POST_PROCESS_DESCRIPTOR_INDEXING=false`). On a device that
     is not integrated the layer returns a host's read of a completed submit, or its wait for
     one, only once every later submit of its queue has finished (`QueueSubState::Retire`,
     `Semaphore::RetireWait`), and each test reads the queue or waits on it while a later
     submit waits for a signal the same thread makes afterwards, so the layer deadlocks it
     (D165, the addendum of lane `ga-postprocess`): the first now and then, the second on every
     run. The first samples no heap slot, so it loses no check. The second's frames sample
     some, and `device::lighting::each_frame_reports_its_own_bins_past_31_lights`, which draws
     the same scene through the same passes under the run's settings, has them checked. No
     canary takes a setting of its own, and the plain run gives no test one;
   - MoltenVK writes its warnings and errors (`MVK_CONFIG_LOG_LEVEL=2`), and Mesa's banner for
     a driver that is not conformant is off (`MESA_VK_IGNORE_CONFORMANCE_WARNING=1`): it is
     no message about a call;
   - under MoltenVK, Metal API and shader validation, set as the Metal step sets them
     (`METAL_VALIDATION` in `src/vulkan.rs`); under any other driver, none.
5. Each binary's canaries go first. The canaries (`Run`'s `canaries` in `src/vulkan.rs`) are
   thread-safety validation's (the graphics queue waited idle through `ash` with no lock under
   a lagging dispatch while another thread submits to it,
   `UNASSIGNED-Threading-MultipleThreads-Write`; a unit test in `src/canary.rs`, since no
   safe call can race a queue), core validation's (an image declared in a state it is not in,
   `VUID-vkCmdDraw-None-09600`), synchronisation validation's (two copies into one range,
   `SYNC-HAZARD-WRITE-AFTER-WRITE`), its check of a load after a store (a target stored by
   one render pass and kept by the next with no transition, `SYNC-HAZARD-READ-AFTER-WRITE`,
   which the layer sends only with `syncval_load_op_after_store_op_validation` on), its
   hazard across queues (a target a lagging graphics submit stores and a compute submit takes
   from `Undefined` with no semaphore, `SYNC-HAZARD-WRITE-RACING-WRITE`, which says `skipped,
   compute shares the graphics queue` on a device with one queue), its hazard across two
   submits of one queue, which every device runs (a buffer a lagging submit copies into and
   a second submit takes from a state it is not in and copies into again,
   `SYNC-HAZARD-WRITE-AFTER-WRITE`), the suite's `each_validator_reports_its_canary`, which
   provokes core's and synchronisation's, and under Metal's validation Metal's shader
   validation's (`METAL_CANARY`: a dispatch's read past a buffer, which must write `Invalid
   load in 'device' or 'constant' address space` from the test's own process, and which the
   layer hears nothing of); with
   `--gpu-assisted`, GPU-assisted validation's alone (a shader's read across a buffer's end
   through its address, `VUID-RuntimeSpirv-PhysicalStorageBuffer64-11819`, whose read runs on
   every device and which, where nothing was heard on one device under one driver alone,
   says `skipped, not heard where the layer's check of a device address reports no read on
   <adapter> (vendor 0x1002 device 0x13c0) under AMD proprietary driver 26.11.2 (AMD
   proprietary shader compiler)` (D165, `crates/rhi-vulkan/README.md`), and a draw that
   samples slot `heap_slots`, one past the heap, by an index in push bytes,
   `VUID-vkCmdDraw-None-10068`). A canary passes when its test passes and every message it
   sent is one of its identifiers, each heard, or when it says why it is skipped, and sent
   nothing; a skipped canary is written with its reason on the report's `canaries:` line, is
   not counted in its `failed:`, and `rhi-conformance` writes its word as it said it. After every
   test, a listed canary that no binary holds fails the run, and so does a test given settings
   of its own that no binary holds. Every test but a canary passes when it
   passes, its sinks printed no message and the driver wrote no line of its errors or
   warnings: MoltenVK's `[mvk-error]` and `[mvk-warn]`, Mesa's `MESA: error`, `MESA:
   warning` and any `WARNING: ` line. Under Metal's validation Metal must also write no
   report of shader validation's (`Invalid Metal usage`) but the Metal canary's, no
   assertion of API validation's (`failed assertion`) and no other line of the system log,
   which is where API validation's warnings go; and every test, canaries included, must
   print both validators' banners to the system log (`Metal API Validation Enabled`, `Metal GPU Validation Enabled`), which
   shows them loaded in its process, unless it says it skipped: a case of the null backend's
   alone skips before it makes a device, so Metal never loads, and a case may skip after
   making one (14 of MoltenVK's 44 skips do). The Metal step's canaries show what the two
   report, and the Vulkan step's Metal canary that a report reaches the judge from a test's
   process. Each test's process has a deadline (`DEADLINE`, 120 seconds): one still running
   then is killed and recorded failed, `past its deadline of 120 s`, so that a hung driver
   ends the test and not the run. The thread-safety canary's race may hang a driver: its
   watchdog aborts its process after 30 seconds, inside the deadline, which the file
   records as the canary failed (`the test failed`); an abort, since an exit runs the
   layer's teardown of the live device, which hangs where a stuck thread holds the layer's
   lock.
6. It writes `target/gpu/<driver>-vulkan.txt`, or `<driver>-vulkan-gpu-assisted.txt`: the
   driver, the shaders' Slang, the layer, the inherited variables it cleared (`inherited and
   cleared:`, or `none`), every variable it set, the canaries heard or skipped, the
   device's `DeviceInfo` and `Capabilities`, and each test with `passed`, the suite's
   `skipped, <why>` or `FAILED, <why>`, under it each setting its process took beyond the
   run's (`set for it alone, NAME=value`, `SET_ALONE` in `src/vulkan.rs`, never read as a
   message, and written beside the case's verdict by `rhi-conformance`), each part of itself
   a case says it ran only in part (`skipped in part, <what>`, the conformance kit's `Ctx::skip_part`, kept
   beside a `passed` and never read as a skip of the case or as a message), and the
   messages and driver lines it printed, then
   each line of its output that ends in `retrying`, so that a test that passed only on a
   retry says so (the renderer's device tests print one where a held frame was reached
   before its release, `crates/renderer/README.md`, "Proof"), and each line that begins
   `a lag's rounds ` (`LAG_LINE` in `src/vulkan.rs`), the rate a device test timed its lag
   at and a lag the rounds a word holds capped, so that a run that passed records its
   device's rate (rhi-api's `conformance::LagRate`). Under a
   failed test it writes how its process ended, its exit status or on unix the signal that
   killed it, and the last lines of its standard output and of its standard error, 40 at
   most between them (`TAIL_LINES` in `src/vulkan.rs`), so a process that died silently still
   says how. It prints the same to standard error, the job's log, followed by the test's whole
   standard output and standard error, each under a heading of its own: the log keeps all of
   a failed test's output, the file its tail. A failed test fails the run, under every driver.
7. With `--client`, which is opt-in and needs a window, each step then runs the release
   `lactose-app-client`, built first with `cargo build --locked --release`, on a window, under
   its device tests' environment, each run naming its backend (`--backend`, since the binary's
   default on macOS is Metal): the Vulkan step `--backend vulkan`, under the layer, the driver
   and its validators, Metal's API and shader validation under MoltenVK among them; the Metal
   step `--backend metal`, under Metal's API and shader validation, after its device tests, and
   only where they ran (a device of the required set and shaders this host cooked, so `--client`
   is refused beside `--cooked`). `--only metal --client` runs the Metal step's alone. Its caches
   are `metal-<passes>.cache`, `metal-unnamed.cache`, `metal-streamed.cache` and
   `metal-walk.cache` in `target/gpu/client/`, and its entries are in the Metal step's report. No
   device test reaches the client's present side (`crates/app-client/README.md`, "What proves
   it"): these runs do. Each runs in a process of its own for `CLIENT_SECONDS` (5) from its first
   frame, the fourth for 600 frames and the fifth for 150 instead, in `target/gpu/client/`, with
   the deadline of a device test past them, and is judged as one is, the client exiting 1 on any
   validator's message. With `--adapter <name>` the client is given `--adapter <name>`, and a run refused
   as not that adapter's (`measure::adapter_refusal`) fails: one that logged a `DeviceInfo`
   line naming another device, as `triangle`'s is held, whose entry keeps that line and its exit
   status alone, and records no figure of it; one that ended with a failure before it
   logged its device, whose entry keeps its exit status and last lines; and one that ended well
   and logged none, whose entry keeps its exit status. Each driver's third run gives the client
   an adapter no device has, `--adapter 'no device is named this'`: it passes only where the binary
   exits 1 on the backend's `NotFound`, `no adapter named like` that name on Vulkan and `no Metal
   device's name contains` it on Metal, before its first frame, with no message from a validator or
   the driver, which shows on every gate that the binary's device is the one its `--adapter` names.
   Each driver's fourth run is criterion 1(c)'s of the milestone 3 plan: the client's fixed-frame
   mode over the scene `reduced`, `--packs target/gpu/client/packs --region <its region> --fixed
   600`, whose sources the command writes and cooks once, before it builds the client, for every
   step it runs. The client holds its last frame to its reference and exits 1 on a pixel that
   differs; the run passes where it ended well with a pack mounted, at least 600 frames run, those
   that waited for the region among them, a frame compared and a pixel surely of each of the scene's
   64 instances (`measure::streamed_failures`), and its entry keeps the `Outcome` line. How many of
   the frames were presented is not held, since a window may drop them.
   Its dump is `<driver>-streamed.dump` beside its cache. The present side's figure below is not
   read of it.
   Each driver's fifth run is criterion 5(b)'s: the walk over the scene `walkers`, `--packs
   target/gpu/client/walk/packs --region <the crowd's region> --walk --fixed 150`, at the walk's own
   extent. The directory holds two packs, both written before the client is built: the scene's, as
   `reduced`'s is written and cooked, and `scene-gen --pack`'s, of the walker's simulation assets,
   which no source holds. The client holds its last frame's skinned vertices to the host's within
   the pre-pass's bound, what its cull drew of the walkers to the host's counts and its image to
   its lit reference (`crates/app-client/README.md`, "The walk's picture"), and exits 1 on a
   difference; the run passes where it ended well with both packs mounted, at least 150 frames run
   from the join's tick on, beside those before it, a frame
   compared and 256 walkers held (`measure::walk_failures`), and its entry keeps the `Outcome` line,
   with the counts, the worst differences and `joined`, the join's tick within the crowd's schedule,
   from 1 to 1,200: 60, and the counts of the client's README with it, unless the machine took more
   steps than that to load the regions, which makes it another multiple of 60 and the picture
   another of twenty. Its dump is `<driver>-walk.dump`, and its present side's figure is not read.
   It runs `measure::WALK_FRAMES` frames, 150, where the others in that mode run 600, for two
   reasons. The comparison reads the last frame alone, and at 2048 by 1536 a frame costs about
   0.13 s under Metal's shader validation. And 600 frames take 146 s under MoltenVK with its
   validators, past the run's deadline of 125 s, so the arm would fail there. By hand on the M1 on
   22 December 2026 they took 86 s on Metal, and 9 s under KosmicKrisp, which runs without
   Metal's validation.
   The first two run under each driver: plain, as shipped, and lagged, with `--extra-present-passes`
   from `client_lag` in `src/main.rs` (`METAL_CLIENT_LAG` in the Metal step), which draws each
   present's image that many times more, so that the GPU runs behind the present thread. The present
   side logs at its close how many calls it took, how many of them found their oldest read unreached
   at their head, so that the call kept an encoder whose submit was pending, and how many resets of
   an encoder whose read it had read as reached the device refused; each run prints those figures
   and the file records them. A run that logs none fails; a run with a refused reset fails, since
   its side then reset an encoder before the device had seen its submit complete; and the lagged one
   fails where the pending figure is zero, since its lag then reached nothing it is for. The lag
   was set on the M1 under each driver's validators (26 November 2026, load averages near 9): 100
   passes under MoltenVK, where 31 of 136 calls found their oldest read unreached, and 200 under
   KosmicKrisp, where 45 of 217 did and 100 passes left 2 of 301; plain, 0 of 301 did under
   KosmicKrisp and, in the merger's run at `1c62676`, 1 of 301 under MoltenVK, so the plain run
   reaches a pending encoder seldom, and the gate holds it to no figure of them: a refused reset
   fails either run, and a pending figure of zero fails the lagged one alone. KosmicKrisp's figure
   at 200 is wide,
   17 to 81 of 209 to 247 calls over six runs, below a tenth of the calls in one, and more passes
   do not raise it: at 300, in three runs at load averages from 6.81 to 13.61, 2 of 165 to 170
   calls, and at 400, in three at 3.85 to 4.97, 2 of 110 to 121, the frame finding the GPU busy for
   129 to 188 of 301 frames. So it stays at 200, and a lagged run whose figure is zero fails as too
   light rather than passing. The other drivers take KosmicKrisp's. On the Metal backend, under
   both of Metal's validators, the lag is 100 (`METAL_CLIENT_LAG`), set on the M1 on 14 December
   2026 at load averages from 3 to 6: 31 to 35 of 135 or 136 calls found their oldest read
   unreached at 100 passes in four runs, 2 to 7 of 70 at 200 in three, and 11 of 47 at 300 in
   one; plain, 0 of 300 and 0 of 301. Against a present side that resets an encoder one read
   early, the lagged run fails under both Vulkan drivers: with
   `lactose-rhi-vulkan`'s refusal of a pending reset removed, by
   `VUID-vkResetCommandPool-commandPool-00040`, a reset of a pool whose command buffer is pending,
   and the begin and submit of that buffer; with it kept, by the resets the device refused. The
   plain run passes in both. Before it builds anything it reads the screen's state, the console
   session's `CGSSessionScreenIsLocked` in the registry's `IOConsoleUsers` (`ioreg -n Root -d1
   -a`), with no session on the console counting as locked: while the screen is locked no window
   presents, so it exits 3, having run nothing. It reads it again before each run: a run the lock
   keeps from running fails, unrun, with its driver's report written, and `gpu` exits 3, having run
   nothing more, only where such runs are its only failures, and otherwise 2, as for any failed
   run. It reads it once more after each run, and names a lock found then in the run's entry and in
   its failure. It never skips the runs in silence.

The `shaders` CI job runs `gpu --driver system --only metal` on the macOS runner that cooks,
and the `shaders-oldest` job runs `gpu --driver system --only metal --cooked` on the oldest
macOS image, on the code the first cooked: the same canaries and count on both. Neither runs
`lactose-rhi-metal`'s device tests: the runners' device lacks the Metal 3 family, and the
second brings no cooked shaders. The `gpu
(lavapipe)` job runs `gpu --driver lavapipe --only vulkan` on every pull request, and the
nightly runs `gpu --driver lavapipe --only vulkan --gpu-assisted`. On the M1, `gpu`,
`gpu --driver kosmickrisp --gpu-assisted` and, before a merge "GPU runs" names it for, `gpu
--driver moltenvk --only vulkan` are run by hand: no runner has the M1's drivers.

Before either, `bash tools/xtask/runner-facts.sh [--metal-optional] <file>` records the
runner's facts in `<file>` and in the job's summary: its system, and on macOS its Xcode, its
SDK, its `metal`, its `swift` and its Metal device's facts, as
`swift tools/xtask/metal/pipelines.swift --device` prints them. Each is recorded before any is
judged, and a missing one fails the step, naming it. `--metal-optional`, for a runner that
compiles no metallib, records a missing `metal` and does not fail on it.

### The Windows pin

On Windows the pin names the installer an owner runs, `[host.windows-x86_64]`'s `url` and
`sha256`, and the layer's library it installs, `library_sha256`; the tool fetches nothing
there. The library's digest was read on the Mac out of that installer, which was never run
(26 November 2026):

1. LunarG's list of files, `https://vulkan.lunarg.com/sdk/files.json`, fetched into a new,
   empty directory, gives under `windows`, `1.4.363.1`, the file
   `vulkansdk-windows-X64-1.4.363.1.exe`, 303,066,832 bytes, SHA-256
   `c02932bd9a968b22d404536108adaacac908c081cd6b0113f5bfefc523dd0a6a`, the pin's `sha256`.
2. The installer, fetched from the pin's `url` into another new, empty directory with `curl`,
   has that SHA-256 (`shasum -a 256`).
3. It is a Qt Installer Framework binary, whose payload is 7z archives. Each is cut out by its
   signature, `7z\xbc\xaf\x27\x1c`, and kept only where the CRC-32 of its start header and of
   its next header hold and it ends inside the file, by a script that reads the installer as
   bytes, run with `python3 -I`, into a third new directory: ten archives, of which the one at
   offset 34,765,651, 169,636,880 bytes, alone holds `Bin/VkLayer_khronos_validation.dll` and
   `Bin/VkLayer_khronos_validation.json`.
4. That archive is read by the system's `bsdtar` into a fourth new directory. The library's
   SHA-256 is `451ed11cbc799f858cbc0e843766d2990527c03f93f7a85f03bc1e67b605a435`, the pin's
   `library_sha256`, and the manifest names `VK_LAYER_KHRONOS_validation`, API version
   `1.4.363`, library `.\VkLayer_khronos_validation.dll`, as the check reads it.

A run on Windows is from a shell that is not elevated (the loader ignores its layer path
variables in an elevated process, and the tool refuses one), under `--driver system`, the SDK
installed as administrator once. The loader is the system's, not the SDK's: a measured
run's `Loader` row names it with the instance version `vulkaninfo` reports.

### Barrier mutations

`python3 -B tools/xtask/barrier-mutations.py <out dir> [--run <name>]... [-- <gpu args>...]`
(`py -3 -B` on Windows) runs the renderer's barrier mutations its docstring describes, the
records of `docs/verification.md`'s rows of the barrier between dispatches, the
scatter-to-vertex barrier and the barrier across frames: each run copies the checkout into a
fresh directory under `<out dir>`, patches one barrier out of `lactose-rhi-vulkan`'s encoder
and the lag it needs into the scatter shader, and runs `cargo xtask gpu --only vulkan` there.
The verdict is read from the gate's report under `<out dir>/target/gpu/`, never from its
console, which prints no passing test: `caught` on the named test's `FAILED` line alone, where its
control passed under that driver,
`MISSED` on its `passed` line, `KILLED` where it ran past its deadline, `NOT JUDGED` where
its control failed, and `NOT RUN` on neither line. Each mutant's control runs before it, `--run`
of a mutant included: its lag alone, or the checkout unpatched where it adds no lag, which must
pass every test. Each copy's encoder is touched after the copy, which keeps every other file's
time, so the copy's build recompiles `lactose-rhi-vulkan` and what depends on it even where the
same `<out dir>` held a mutant before. A patch that does not apply removes its copy and exits
2; a failed control or a mutant killed, not judged or not run exits 1. An `<out dir>` whose
`target` is the checkout's own target directory, through a link or `CARGO_TARGET_DIR`, is
refused: cargo names a workspace's crates by their paths within it and judges them by their
sources' times, so the checkout's next build would run the last mutant unrebuilt. An
`<out dir>` inside the checkout is refused too, since each copy would take it in, unless it is
under the checkout's `target`, `.scratchpad` or `.claude`. Both refusals ask the file system
whether two paths are one, so neither a link nor a spelling in another case passes them. On
macOS with no `--driver` it runs under KosmicKrisp alone, as the gate does; a mutant that
MoltenVK alone catches is run with `--driver moltenvk`. Its files are read and written as UTF-8.

### Fault probe

`python3 -B tools/xtask/fault-probe.py <out dir> --backend <metal|vulkan> --shaders <dir> [--seconds
<n>] [--label <name>] [--no-run]` (`py -3 -B` on Windows) runs the client's fault probe
(`docs/verification.md`, the row of the client's fault probe) its docstring describes: it copies the
checkout into `<out dir>/tree-fault-probe`, made afresh, patches the client there, builds the
release `lactose-app-client` into `<out dir>/target`, and runs it paced on a window for 20 seconds
unless `--seconds` says otherwise, on the backend named. With `--no-run` it builds and stops, so
that the GPU lock is taken for the run alone: the copy keeps its path and its files' times, so the
run's own build is the patched client's alone. The patches: each present call
(`crates/app-client/src/present.rs`, `fn present`) first sleeps 40 ms, and every 13th returns before
its acquire, making no submit; every 97th draw (`src/render.rs`, before the target's index is read)
is torn through `Renderer::torn`. So the frame is driven through what the shipped binary does not do
on its own: frames held behind a present call on a shared queue, or dropped beside a present queue
of its own, present calls that make no submit, and torn frames. A patch whose text is not in the
copy exactly once removes the copy and exits 2, so a change to either function's first line says so
rather than probing nothing.

The run's validators are the script's: on the Vulkan backend the layer's core, synchronisation and
thread-safety validation (`Validators::Plain`), and Metal's API and shader validation on the Metal
backend and under MoltenVK, whose banners it must print; under another driver Metal's are cleared.
The driver and the layer are the caller's, set as for a hand run of the device tests:
`VK_DRIVER_FILES` names one driver's manifest and `VK_IMPLICIT_LAYER_PATH` a directory holding the
pinned layer's, with `VK_LAYER_PATH` empty and `VK_INSTANCE_LAYERS` unset, as `cargo xtask gpu`
loads it. That the layer was loaded is the gate's canaries' to show, run beside it. Each run writes
`<out>/fault-probe-<label>.log` and a line of tab-separated values, to standard output and appended
to `<out>/fault-probe.tsv`: the frames, those queued, held, dropped and busy, the present calls that
made no submit, the torn draws, the validators' messages, and the lines of `gpu`'s rule (the
driver's and Metal's) and the client's own log at warn or above, but the warning each torn draw of
the probe's is logged with. It exits 1 where the run failed, a validator sent a message or such a
line was written, or the probe reached none of a case: no frame held or dropped, no call without a
submit, or no torn draw. Its `<out dir>` is refused inside the checkout but under its `target`,
`.scratchpad` or `.claude`, and where its `target` is the checkout's own target directory, by
`barrier-mutations.py`'s rules, whose helpers it loads.

On the M1 (macOS 27.2.1) on 14 December 2026, under the GPU lock, its build made beforehand
with `--no-run`, each run passed, of 1,201 frames:

| Backend, driver | Queued | Held | Dropped | Busy | No submit | Torn | Messages, lines |
|---|---|---|---|---|---|---|---|
| Metal | 396 | 0 | 792 | 0 | 30 | 12 | 0, 0 |
| Vulkan, MoltenVK | 396 | 0 | 792 | 0 | 30 | 12 | 0, 0 |
| Vulkan, KosmicKrisp | 438 | 408 | 0 | 346 | 33 | 8 | 0, 0 |

Native Metal and MoltenVK give the present role a queue of its own, so a frame that finds the
present call out is dropped; KosmicKrisp serves it from the graphics queue, so the frame is held
behind the call. It has not run on the x86 desktop or on lavapipe (`docs/verification.md`, the
row of the client's fault probe).
