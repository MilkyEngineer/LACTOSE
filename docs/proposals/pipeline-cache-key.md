# Proposal: the pipeline cache's seal takes no key

Status: proposal, not applied. Written against main at `f26d1b9`, architecture revision 3.4, on
7 December 2026, while D165's hold stands. It answers verification row 256 and takes its question
off the path of the freeze decision that milestone 2's exit owes (`docs/plans/milestone-2.md`,
decision 5.13 and exit step 5). It ran no device and measured nothing. Approved as recommended, it
is applied by the coordinator as one decision entry, drafted as D167 in the last section, row 256's
new text, one new row and amendments to three documents under `crates/`. Each is a document in
D165's sense, so each may merge while the hold stands, when the coordinator says. It changes no
code and no sentence of `docs/architecture.md`, and it adds no lane to milestone 2.

## The question

Row 256 says the seal is a checksum and no key. Bytes framed as a seal by hand, or through
`lactose_rhi_api::seal_cache`, which is public and safe, pass both of `lactose-rhi-vulkan`'s checks
and reach `vkCreatePipelineCache` through `DeviceRequest::pipeline_cache`. A driver handed bytes it
did not write is outside valid usage (VUID-VkPipelineCacheCreateInfo-initialDataSize-00768 and
-00769), and the layer checks for neither. The row says closing it needs a keyed seal, a MAC under
a secret the installation holds. It leaves one thing owed at the exit: the freeze decision says
whether `seal_cache` and `open_cache` freeze as they are or take a key.

This proposal decides it now. The seal takes no key, and the two functions freeze as they are. What
the row holds open becomes a stated residual with a named guard. The guard's work is re-gated to
the milestones where it first matters.

## What the seal is today

- **The format.** A magic number, a version, the backend's identity, the payload's length, the
  payload, and `xxh64` with seed 0 over all of it (`crates/rhi-api/src/pipeline.rs`; D158).
  `open_cache` answers `VersionMismatch` for another version or identity and `InvalidData` for the
  rest. A backend starts its cache empty on either, and the constructor never fails for it.
- **Who seals.** `lactose-rhi-vulkan` seals what `vkGetPipelineCacheData` returned, under the
  vendor, the device and the driver's cache UUID. `lactose-rhi-null` seals its stage keys. The
  conformance suite seals under an identity of its own. One device test reseals a stale header,
  which the header's check refuses before the driver (`crates/rhi-vulkan/tests/device.rs`).
- **Who opens.** A backend alone. `lactose-rhi-vulkan` hands the driver a payload only once the
  seal passes under the device's identity and the payload's Vulkan header names the device
  (`crates/rhi-vulkan/src/pipeline.rs`). Bytes the driver then refuses start the cache empty.
- **Where the file is.** It is the caller's: D158 has the cache "sealed by the facade and stored by
  the caller". `lactose-app-client` reads and writes `pipeline-cache.bin` in the working directory
  unless `--cache FILE` names another (`crates/app-client/src/main.rs`, `src/shaders.rs`).
  `cargo xtask measure` names one under each run's directory.
- **What the seal keeps out.** A corrupt file, a truncated one, a stale one and another driver's.
  D158 put the seal there because both spikes saw a driver crash on such a file. The suite's
  `cache_corrupt_truncated_or_foreign_starts_empty` holds the first, the second and the fourth, and
  `lactose-rhi-vulkan`'s `cache_that_fails_a_check_starts_empty` holds the stale one.
- **What it does not keep out.** Bytes made to pass. The format is in a public repository, and its
  checksum has no secret.

## The threat

**What chosen bytes give.** A driver's cache is the compiled form of the shaders it was made from.
The native Metal spike's archive holds an AIR slice and a slice of machine code for the GPU. With
4 KiB inverted at each sixteenth of it, Metal's loader refused two files, crashed the process on
three and accepted eleven, and for six of the eleven the run does not show whether the inverted
bytes were code that ran (`docs/results/spike-metal-apple-m1-2026-11-17.md`). MoltenVK fails
`vkCreatePipelineCache` on a valid header over a corrupt payload
(`docs/results/spike-rhi-apple-m1-2026-11-15.md`). So chosen bytes give two things. One is code for
the GPU that no cook checked. The other is a parse of hostile input inside the client's process,
whose worst case is code running as the user who runs the client. No run shows a driver exploited.
The spike's crashes are reason enough to treat the parse as unsafe.

**Who can write the file, and what they gain.**

| Writer | What the writer has without the cache | What chosen bytes add | Does a key stop it | Does the file's place stop it |
|---|---|---|---|---|
| A program running as the user who runs the client | The user's whole account. It can replace a cooked shader under `--shaders`, whose code a backend trusts as the cook's (D158's second residual). It can name a layer or a driver to the Vulkan loader through the environment, a settings file under the user's directories or a key under `HKEY_CURRENT_USER`, and the loader loads that library into the client (`tools/xtask/README.md`, "GPU runs") | Nothing | No: it reads the key | No |
| Another account on the machine, where the file is in a directory that account can write: a shared install directory used as the working directory, or a `--cache` path on a shared volume | Nothing in the user's session | A crash of the user's client at least, and code running as the user at worst | Yes, where the key is in a place that account cannot read | Yes, where the cache is in such a place |
| A file from another installation: copied, synced, restored, or downloaded and put there by the user | Nothing, until the user places it | The same. An honest foreign file is refused by the identity and the header. A crafted one is framed to pass | Yes, unless the key came with it, as it does in a restore or a synced directory | The user must place it by hand, and a user who will do that will replace a shader or a library as readily |
| A writer with less privilege than the client's process: a client run elevated, over a file the user can write | The user's account, and not the elevated one | Elevation | Only where the key is out of the user's reach | Only where the cache is. The client is not run elevated, and in an elevated process the loader itself ignores its layer and driver path variables |
| The network | Nothing | Nothing: no code sends or receives a cache | Not needed | Not needed |

**What a key protects against that the file's place does not.** Nothing the engine cannot have for
less. A per-installation key is itself a file. It cannot be in the binary, which is the same on
every installation and whose source is public. So a key stops exactly one kind of writer: one who
can write the cache's file and cannot read the key's. The engine chooses both places. Where the
key's place is private, the cache can rest there too, and then no such writer exists. A key needs a
private place to live, and a private place is the fix.

**What a key does not do.**

- It does not stop a program running as the user. That writer reads the key, and it already has
  more than the cache gives (the table's first row).
- It does not make the call sound. Safe code that holds the key seals what it likes, and
  `DeviceRequest::pipeline_cache` stays a public field of bytes. D158 rules out "a safe call that a
  caller's arguments alone drive into undefined behaviour". The cache breaks that sentence today,
  and it would break it under a key. Only a backend that owned the key and its file would mend it,
  and D158 has the caller store the cache, not the backend.
- It does not cover `lactose-rhi-metal`'s private copy. Metal loads an archive by URL, so that
  backend checks a payload, writes it to a file and has Metal read the path
  (`crates/rhi-api/README.md`, "The pipeline cache"). Between the check and the read only the
  directory guards the file.
- It does not serve a cache meant to travel. A per-installation key refuses a cache shipped with
  the game or shared between machines, by design. That needs a publisher's signature, which is
  another design.

A key buys little. Against the writer the engine cannot stop it buys nothing, and against the
others it buys what a directory buys.

## The options

**A. Freeze the two as they are, and state the residual. Recommended.** The hazard is written
where D158's other two residuals are: `crates/rhi-api/README.md`, "The rules" and "The pipeline
cache", and `crates/rhi-vulkan/SAFETY.md`. A cache's payload is trusted as the driver's own once
the seal, the identity and the header pass, as a shader's code is trusted as the cook's. The guard
is the caller's: the file rests where only the user the process runs as can write.

**B. Narrow `seal_cache`, with no key.** There are three ways, and none closes anything.

- *Not public.* The backends are other crates, and Rust has no visibility that names three of
  them. The framing would move into each backend, so two crates, and later three, each hold a copy
  of the format. The suite's case of another identity would then frame its bytes by hand, which is
  the act narrowing set out to stop.
- *Not safe.* `unsafe fn seal_cache` cannot be declared in `lactose-rhi-api` or called in
  `lactose-rhi-null`. Both forbid `unsafe`, section 21 says neither is exempt, and rustc 1.99.0
  refuses the declaration under `#![forbid(unsafe_code)]` (a probe, since removed). It would take
  an amendment to section 21 and to `[unsafe_crates]` for two crates. D158 rules out `unsafe fn` on
  the traits for the same reason: the callers forbid `unsafe`.
- *A type that only a driver's read makes* (`reviewer-gpu`'s G5). Its constructor is public, or it
  is in a backend's crate. In `lactose-rhi-api` it is a name and not a guard.

Narrowing stops an engine crate that seals bytes of its own by mistake. No code does (row 256), and
a review sees one that would. It does not stop bytes written to the file, or bytes framed by hand.
The door is `DeviceRequest::pipeline_cache`, and it stays a safe public field.

**C. A keyed seal.** A MAC under a per-installation key replaces the checksum's role as the guard.
It has two shapes, and they stop the same writers.

- *C1, in the facade.* `seal_cache` and `open_cache` take the key, and the request carries it:

  ```rust
  pub struct CacheKey(/* 32 bytes, private; its `Debug` prints nothing */);
  impl CacheKey { pub fn from_bytes(bytes: [u8; 32]) -> Self }
  pub fn seal_cache(key: &CacheKey, identity: CacheIdentity<'_>, payload: &[u8]) -> Result<Vec<u8>>
  pub fn open_cache<'a>(bytes: &'a [u8], key: &CacheKey, identity: CacheIdentity<'_>)
      -> Result<&'a [u8]>
  // `DeviceRequest` gains `pub cache_key: Option<CacheKey>`.
  // `CACHE_VERSION` becomes 2, and the trailing 8-byte checksum a 32-byte tag.
  ```

  `Device::pipeline_cache` keeps its signature. A device made with no key hands its driver no
  cache and returns none, as `lactose-rhi-metal` does under shader validation.
- *C2, at the caller's file.* `lactose-app-client`'s `PipelineCache::load` checks a tag over the
  file and strips it, and `store` adds it. The facade, the backends and the suite do not change.

C1 gives every caller of the facade the check with no code of its own. The engine has one client
binary, so that is worth nothing yet. If a key is ever built, C2 is its first home.

| | A: as they are, residual stated | B: narrowed, no key | C1: key in the facade | C2: key at the caller's file |
|---|---|---|---|---|
| `lactose-rhi-api`'s signatures | None change | `seal_cache` and `open_cache` leave the surface, or become `unsafe` with section 21 amended | `CacheKey`; a key on `seal_cache` and `open_cache`; a field on `DeviceRequest`; seal version 2 | None change |
| `lactose-rhi-vulkan`, now | Its `SAFETY.md` names a third residual | Carries its own copy of the framing, or an `unsafe` block with a comment that proves nothing new | Keeps the request's key for `Cache::open` and `Cache::seal`; with none, starts empty and returns no cache; `SAFETY.md` and README follow | Nothing |
| `lactose-rhi-null` | Nothing | As Vulkan, and it joins section 21's table if the function is `unsafe` | As Vulkan, over its stage keys | Nothing |
| `lactose-rhi-metal`, later | Seals and opens as the README says; its private copy rests in a directory only the user can write | A third copy of the framing | Two calls take the key; the private copy's directory is still owed | As A |
| The conformance suite | Nothing; its cache cases stand | The foreign-identity case frames by hand | The harness passes a key to every device it makes; two cases added; twenty literals of `DeviceRequest` in seven crates gain a field | Nothing |
| The caller | The default path moves before a build runs on a machine that is not the owner's | As A | Makes, stores and reads the key; the per-user directory is built now | The same as C1, and the tag |
| New dependencies | None | None | `hmac` and `sha2` in `lactose-rhi-api`, which `lactose-app` and so the server link; `getrandom` in the client | `hmac`, `sha2` and `getrandom` in `lactose-app-client` |
| What it adds over today | The residual is written down and its guard has an owner | Nothing against a file | A writer who cannot read the key is refused before the driver | The same as C1 |

## The keyed seal, if it is ever built

This is the design a later lane would build. It is recorded so that a key, if a fact below ever
calls for one, needs no second planner's pass.

- **The MAC.** HMAC-SHA-256, with its 32-byte tag over the span the checksum covers. `sha2` 0.10.9
  is in `Cargo.lock`, for `lactose-xtask` alone; `hmac`, and the `subtle` it brings, would be new
  entries. `sha2`'s licence is MIT OR Apache-2.0 in the local registry. `hmac`'s and `subtle`'s
  were not read here, and `cargo deny check` settles them. A seeded `xxh64` is not a MAC: it is
  built for speed, not against forgery. BLAKE3's keyed mode brings more new crates and a C or
  assembly build. The standard library's SipHash is deprecated and its tag is 64 bits.
- **The key.** 32 bytes from the operating system's generator through `getrandom`, which is in
  `Cargo.lock` at 0.4.3 through `jobserver` alone and is MIT OR Apache-2.0. It is made at the first
  run that finds none.
- **Where it lives, and whose it is.** A file in a per-user directory that only the user can read
  and write. It belongs to the crate that owns the cache's file, which today is
  `lactose-app-client` and its `PipelineCache`. `lactose-platform` has no per-user directory and
  lists none under "Not in this crate yet"; one there is a facade of its own, and D155 already
  expects it of a binary that runs on a player's machine. `lactose-rhi-api` opens no file (D158)
  and sees the key's bytes alone.
- **Missing, unreadable or changed.** Missing: the client makes a key and writes it through a
  partial file and a rename, as `PipelineCache::store` writes the cache. The old cache fails under
  the new key, starts empty, and is written again at the run's end. Unreadable, or not 32 bytes:
  the same. Changed: the same. Where a new key cannot be written, the run holds none, hands the
  device no cache and writes none; row 52 already has a writable disk as not guaranteed. None of
  these fails the run. The client warns once and goes on.
- **Tests and the suite.** A test makes a key from fixed bytes. No test reads a key's file but
  `lactose-app-client`'s own, in a directory the test makes. Under C1 the suite's harness passes
  one fixed key to every device it makes.
- **Cost at load.** One pass of SHA-256 over the file when the device is made and one when the run
  ends, both off the frame. The M1's caches are 835,897 and 1,500,043 bytes (row 15). That is an
  estimated 1 to 4 ms where the processor has no SHA instructions, against a fraction of a
  millisecond for `xxh64` and 9.6 ms for the 96 pipelines a warm cache makes. It is an estimate,
  and the lane that builds a key measures it.
- **The determinism boundary.** Untouched. `lactose-rhi-api` is in `[foundation]` and in neither
  `[boundary]` nor `[boundary_internal]` (`crate-tiers.toml`), and no crate of `[boundary]` depends
  on it. The key is random and differs by installation. It rests in the client binary's crate and
  in a device's request, and it reaches no hashed state.

## The freeze

Section 20 freezes an interface once its first real backend passes its suite, and lets a lane
amend one in the change that needs it, called out. Decision 5.13 adds one rule: an amendment that
changes what an existing backend must do goes to the planner before its merge. C1 is such an
amendment, and this proposal is that pass. So the choice is when, not whether it is allowed.

| | Amend before the freeze decision (C1 after the hold) | Freeze now, amend later if a fact calls for it |
|---|---|---|
| Agent runs | 6 to 7: the lane, `reviewer` and `reviewer-gpu`, one or two fix rounds, `reviewer-diff`, `merger` | None now. Later, the same lane, and `lactose-rhi-metal`'s two calls and `SAFETY.md` with it |
| The exit | Exit step 5 waits for it. It cannot merge while the hold stands, and the freeze decision cannot be written until it has | Step 5 is free. The freeze decision cites D167 |
| The records | It changes measured inputs after the measurement commit: the sources of the facade, both backends and the client, the request literals of three more crates, and `Cargo.lock`. Its runs of `rhi-conformance`, `gpu-cost` and `triangle` are steering (plan, section 3). The freeze decision is written from the conformance files of record under lavapipe, MoltenVK and the laptop's RTX 4070, which would predate the seal it freezes unless the owner sits those machines again | Untouched |
| The lock | `hmac` and `subtle` enter `Cargo.lock`, in a push made alone with its Windows check (D125) | None now |
| What it must design first | Where a key rests on three operating systems. No per-user directory exists in the tree | Nothing now. The directory arrives with the build that leaves the owner's machines |
| What a player sees | Nothing: no build has left the owner's machines | If a keyed version 2 ever lands, one cold start for each installation: 96 pipelines at 13.8 ms each under MoltenVK and 27.9 ms under KosmicKrisp, 1.3 s and 2.7 s (row 15) |

Freezing now loses nothing. The format carries a version, and `open_cache` starts a cache empty on
another version, so a keyed version 2 stays open. And a key has a home that never touches the
facade, which is C2. Amending first spends six runs or more and the exit's time on a guard that a
directory gives.

## The recommendation

Take option A. `seal_cache`, `open_cache`, `CacheIdentity` and `DeviceRequest::pipeline_cache`
freeze as they are, at seal version 1, and the freeze decision cites D167 for it. A cache's payload
becomes the third stated residual of D158, beside the "Null alone" column and a shader's code. Its
guard is where the caller keeps the file, and two pieces of work carry the guard:

- before a build runs on a machine that is not the owner's, `lactose-app-client`'s default cache
  path is a directory of the user's own that no other account can write (row 256, re-gated to
  milestone 5, where D155's per-user directory is also owed);
- `lactose-rhi-metal`'s lane places its private copy in such a directory (a new row, milestone 3).

Two facts would change it. The first is a cache file that must rest where a principal who cannot
read the user's files can write: a platform whose storage is shared between users or titles. The
second is a client that runs with more privilege than the writer of its files. Either one makes the
key worth its cost, and it is then built as C2 first. A cache meant for an installation that did
not write it is a third case, and it needs a signature and a new decision, not this key.

## The lane

The recommendation has no lane, and it costs no agent run past this proposal's review: the
coordinator applies the text below. It has one rider, which is code and so waits for the hold to
end. The first lane that edits `crates/rhi-api/src/pipeline.rs` or `src/caps.rs` after milestone
2's exit carries it, and `lactose-rhi-metal`'s lane at the latest. It is rustdoc alone:

- on `seal_cache`, after "For backends": "which seal what their driver returned and nothing else:
  a backend hands its driver what this sealed as the driver's own (`README.md`, "The rules", the
  third residual)";
- on `DeviceRequest::pipeline_cache`, a last sentence: "Bytes that pass reach the driver as its
  own, so they come only from a file that the user alone can write (`README.md`, "The rules", the
  third residual)."

If the owner prefers a key, one of these lanes runs after the hold. Neither is recommended.

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `cache-key-file` (C2) | In `lactose-app-client` alone: `src/shaders.rs`, `src/main.rs`, `Cargo.toml`, the README, and the workspace manifest and `Cargo.lock`. `PipelineCache` gains the key's file, the tag on `store` and its check on `load`, and the default cache path and the key move to a per-user directory the lane resolves on three operating systems | The hold ended. The owner's answer on where the per-user directory is resolved, the client or `lactose-platform` | Tests in the crate, each in a directory the test makes: a file sealed under another key gives `load` no bytes, so the device starts `Empty` and the driver sees none; a missing key is made and the cache starts empty; a key that cannot be written runs with no cache and no error. The cost at load, measured on the M1's two cache sizes. Every merge gate of `docs/agents.md`, with `cargo deny check` on the new entries; the lock's push alone (D125) | 6: a small lane's 5, and 1 for `reviewer-gpu` beside `reviewer` |
| `cache-key` (C1) | The signatures above in `crates/rhi-api/src/pipeline.rs` and `src/caps.rs`; the suite's harness and cases; `lactose-rhi-null`'s and `lactose-rhi-vulkan`'s `pipeline.rs`, READMEs and `SAFETY.md`; twenty request literals in seven crates; and all of `cache-key-file` but its tag | The same, and it merges before the freeze decision is written | The same tests, and two suite cases on every backend: a cache sealed under another key starts `Rejected` with no message, refused before the driver; a device made with no key starts `Empty` and returns no cache. `cargo xtask gpu` under MoltenVK and KosmicKrisp on the M1 under the GPU lock, lavapipe in CI, and the Windows machines as the owner rules | 6 to 7 |

## Text for the coordinator (exact)

Applied when the owner approves the recommended option, and not before. Each OLD is whole lines of
the named file at `f26d1b9`, occurring once in it. A NEW of more lines replaces them, and an ADD
has no OLD. Nothing here edits `docs/decisions-log.md` but the entry in the last section, appended.

**Row 256, and one new row.**

~~~text
=== docs/verification.md line 256: the seal's row: decided, and its remainder re-gated to milestone 5
OLD:
| The pipeline cache's seal is a checksum and no key (D158; D165's addendum of lane `laptop-gate`; `reviewer-gpu`'s G5 there). `lactose-rhi-vulkan` hands the driver only a payload that passes the seal under the device's identity and whose Vulkan header, as far as the payload holds it, names the device, which keeps a corrupt, a truncated or a stale file from the driver. Bytes framed as a seal by hand, or through `lactose_rhi_api::seal_cache`, which is public and safe, pass both checks and reach `vkCreatePipelineCache` through `DeviceRequest::pipeline_cache`, and a driver handed bytes it did not write is outside valid usage (VUID-VkPipelineCacheCreateInfo-initialDataSize-00768 and -00769), which the layer checks for neither. `crates/rhi-vulkan/SAFETY.md` states it. No code of the engine's does it: `seal_cache`'s callers are the two backends, which seal what the device returned, the conformance suite, under an identity of its own, and one device test's stale case, which the header's check refuses before the driver. **Open**: closing it needs a keyed seal, a MAC under a secret the installation holds, since narrowing `seal_cache` stops no bytes written to the cache's file. A key changes `seal_cache` and `open_cache`. Owed at the exit: the decision on `rhi-api`'s freeze (plan decision 5.13) says whether the two freeze as they are or take a key. The seal itself is a lane's after the hold | 2 |
NEW:
| The pipeline cache's seal is a checksum and no key (D158; D165's addendum of lane `laptop-gate`; `reviewer-gpu`'s G5 there). `lactose-rhi-vulkan` hands the driver only a payload that passes the seal under the device's identity and whose Vulkan header, as far as the payload holds it, names the device, which keeps a corrupt, a truncated or a stale file from the driver. Bytes framed as a seal by hand, or through `lactose_rhi_api::seal_cache`, which is public and safe, pass both checks and reach `vkCreatePipelineCache` through `DeviceRequest::pipeline_cache`, and a driver handed bytes it did not write is outside valid usage (VUID-VkPipelineCacheCreateInfo-initialDataSize-00768 and -00769), which the layer checks for neither. `crates/rhi-vulkan/SAFETY.md` states it. No code of the engine's does it: `seal_cache`'s callers are the two backends, which seal what the device returned, the conformance suite, under an identity of its own, and one device test's stale case, which the header's check refuses before the driver. **Decided** (D167; `docs/proposals/pipeline-cache-key.md`): the seal takes no key, and `seal_cache` and `open_cache` freeze as they are. A cache's payload is the third stated residual of D158, trusted as the driver's own once the seal, the identity and the header pass, and its guard is where the caller keeps the file. A key would be a file the cache's writer reads, so it stops only a writer the file's place already stops. **Open**: `lactose-app-client`'s cache file is `pipeline-cache.bin` in the working directory unless named, which another account can write where the directory is shared. Before a build runs on a machine that is not the owner's, its default is a directory of the user's own that no other account can write. What reopens the key: a cache file that must rest where a principal who cannot read the user's files can write, or a client that runs with more privilege than the writer of its files | 5 |

=== docs/verification.md after line 261, the file's last line and the table's last row: one row added
ADD:
| `lactose-rhi-metal`'s private copy of the pipeline cache (D167). Metal loads a binary archive by URL, so the backend writes the payload it opened to a file of its own and loads that (`crates/rhi-api/README.md`, "The pipeline cache"). Metal reads the path after the backend's check, so a file that another account can replace between the two is a payload no check saw, with a key or without one. The lane that builds `lactose-rhi-metal` places the copy in a directory that only the user the process runs as can write, says in its `SAFETY.md` where that is, and says who names it: the backend, or the caller through the request | 3 |
~~~

**`crates/rhi-api/README.md`.** The seal's limit in "The pipeline cache", and the third residual in
"The rules".

~~~text
=== crates/rhi-api/README.md lines 834-839: "The pipeline cache": the seal's limit, and the private copy's place
OLD:
- A backend hands its driver only what `open_cache` returned for its own identity. Bytes
  that fail it, and bytes the driver then refuses, start the cache empty: the constructor
  never fails for them, sends no message, and reports `CacheStart::Rejected`.
- `rhi-metal` writes the opened payload to a private file and loads that, since Metal loads
  an archive by URL; it neither loads nor returns a cache while shader validation is on
  (`pipeline_cache` is then empty).
NEW:
- A backend hands its driver only what `open_cache` returned for its own identity. Bytes
  that fail it, and bytes the driver then refuses, start the cache empty: the constructor
  never fails for them, sends no message, and reports `CacheStart::Rejected`.
- The seal keeps a corrupt, a truncated, a stale and a foreign file from the driver, and no
  more. Its checksum is no secret, and a payload it passes is trusted as the driver's own
  (the third residual of "The rules"; D167). The caller keeps the file in a directory that
  only the user it runs as can write. `seal_cache` is for backends, which seal what their
  driver returned and nothing else.
- `rhi-metal` writes the opened payload to a private file and loads that, since Metal loads
  an archive by URL; it neither loads nor returns a cache while shader validation is on
  (`pipeline_cache` is then empty). The private file is in a directory that only the user
  can write, since Metal reads the path after the backend's check (D167).

=== crates/rhi-api/README.md lines 1104-1105: "The rules": the count of residuals
OLD:
undefined behaviour, not a licence for one to. Two residuals are accepted (D158), and each
device backend's `SAFETY.md` names both.
NEW:
undefined behaviour, not a licence for one to. Three residuals are accepted (D158, D167),
and each device backend's `SAFETY.md` names them.

=== crates/rhi-api/README.md line 1129: "The rules": a paragraph after the second residual's last line
OLD:
stale number into a wrong image ("The heap and the sampler table").
NEW:
stale number into a wrong image ("The heap and the sampler table").

The third is a pipeline cache's payload (D167). A backend hands its driver a payload once
the seal, the backend's identity and the driver's own header pass, and trusts it then as the
driver's own, as a shader's code is trusted as the cook's: a driver's cache is the compiled
form of the shaders it was made from. The seal's checksum is no secret, so bytes framed as a
seal by hand, or through `seal_cache`, pass it, and what a driver does with bytes it did not
write is the driver's. No check of a backend's can tell such bytes from the driver's own.
The guard is the caller's: it keeps the file where only the user it runs as can write, and
hands a device no cache it did not read from there ("The pipeline cache"). The seal takes no
key, since a key would be a file that the cache's writer reads.
~~~

**`crates/rhi-vulkan/SAFETY.md`.** The third residual, and the cache bullet's pointer to it.

~~~text
=== crates/rhi-vulkan/SAFETY.md line 16: the count of residuals
OLD:
rhi-null makes them. Two residuals are accepted (D158) and are not this crate's to close:
NEW:
rhi-null makes them. Three residuals are accepted (D158, D167) and are not this crate's to
close:

=== crates/rhi-vulkan/SAFETY.md line 54: a third item after the second residual's last line
OLD:
   `canary_metal_shader_validation_reports_a_read_past_a_buffer`).
NEW:
   `canary_metal_shader_validation_reports_a_read_past_a_buffer`).
3. **A pipeline cache's payload.** A payload that passes the seal under this device's
   identity, and whose Vulkan header names the device, is handed to `vkCreatePipelineCache`
   as the driver's own (D167). The seal's checksum is no secret, so bytes framed as a seal
   by hand, or through `lactose_rhi_api::seal_cache`, pass both checks. They are outside
   valid usage (VUID-VkPipelineCacheCreateInfo-initialDataSize-00768 and -00769), the layer
   checks for neither, and what the driver does with them is the driver's. The guard is the
   caller's: the file rests where only the user the process runs as can write
   (`crates/rhi-api/README.md`, "The pipeline cache"). No test hands the driver bytes it
   did not write (D165).

=== crates/rhi-vulkan/SAFETY.md lines 210-211: the cache's bullet names the residual
OLD:
  reach the driver once their header names it, and only they can break 00768 or 00769. It
  is destroyed with the device, after every creation that used it.
NEW:
  reach the driver once their header names it, and only they can break 00768 or 00769 (the
  third residual above). It is destroyed with the device, after every creation that used it.
~~~

**`crates/app-client/README.md`.** Where the file belongs.

~~~text
=== crates/app-client/README.md line 48: the cache file's place
OLD:
`pipeline-cache.bin` in the working directory unless named. Paced, the run ends when the
NEW:
`pipeline-cache.bin` in the working directory unless named. Its bytes reach the driver as
the driver's own once the seal passes, so the file belongs where only the user can write,
and the default moves to such a directory before a build runs on a machine that is not the
owner's (D167). Paced, the run ends when the
~~~

**Not edited.** `crates/rhi-vulkan/README.md`'s bullet on the cache already says the checksum is
no secret and points at `SAFETY.md`. `crates/rhi-api/src` and its rustdoc wait for the rider above.

**The freeze decision.** `docs/plans/rhi-freeze-decision.md` does not exist yet. When the planner
writes it at the exit, its list of what is frozen carries this sentence:

~~~text
The pipeline cache's calls freeze as they are: `seal_cache`, `open_cache`, `CacheIdentity`,
`CacheStart`, `Device::pipeline_cache` and `DeviceRequest::pipeline_cache`, at seal version 1. The
seal takes no key, and a cache's payload is the facade's third stated residual (D167).
~~~

## The owner's question

```json
{"questions":[
{"header":"Cache seal","question":"The pipeline cache file is guarded by a checksum, not a secret, so whoever can write that file can hand the GPU driver bytes of their choosing (verification row 256). A key would be a second file on the same disk that the same account reads, so it stops only a writer that a private directory already stops, and it does nothing against a program running as the player. Should the seal take a key before `rhi-api`'s freeze is recorded?","multiSelect":false,"options":[
{"label":"No key, state the residual (Recommended)","description":"`seal_cache` and `open_cache` freeze as they are. D167 records a cache's bytes as trusted like a cooked shader's code, guarded by where the file is kept. Documents only, with no lane and nothing on the exit's path. Before a build runs on a machine that is not yours, the client's default cache path moves to a per-user directory (milestone 5), and `rhi-metal` keeps its private copy in one (milestone 3)."},
{"label":"A key at the client's file","description":"After the hold, one lane in `lactose-app-client`: a MAC under a per-installation key around the cache file, with the per-user directory it needs built now. About 6 agent runs and two new entries in the lockfile. `rhi-api` still freezes as it is. It stops only a writer who cannot read the player's files, which the directory alone also stops."},
{"label":"A key in the facade","description":"After the hold and before the freeze decision: `seal_cache` and `open_cache` take a key, the device request carries one, and both backends and the suite change across seven crates. 6 to 7 agent runs, a lockfile push made alone, and the exit waits for it. The conformance records taken at the measurement commit would predate the seal they freeze. It stops the same writers as the option above."}]}
]}
```

Narrowing `seal_cache` is not offered. It changes the facade and closes nothing.

## What this proposal could not establish

- Whether any driver's cache parse can be driven past a crash. The evidence is the two spikes'
  files. No device was run for this proposal, and D165 rules out a test that hands a driver bytes
  it did not write.
- What the closed drivers do with a cache whose header is theirs and whose body is not. Only
  MoltenVK's and Metal's behaviour is in the tree.
- The licences of `hmac` and `subtle`, and the cost of HMAC-SHA-256 over the M1's caches. The
  first is `cargo deny check`'s to settle and the second is an estimate. Neither bears on the
  recommendation.
- What an operating system's keystore would add over a private file. It was not weighed. It would
  be FFI in `lactose-platform`, whose source has no `unsafe` today, and the recommendation does not
  turn on it.
- Where `lactose-rhi-metal` writes its private copy, and who names the directory. The backend does
  not exist. The new row leaves both to its lane.
- `docs/verification.md` was read at rows 15, 18, 52, 179 and 256 to 261 and searched by keyword,
  not whole, and D158 at its residuals, its cache item and its rules. No other row or decision was
  found to speak of a key.
- The freeze decision itself. `docs/plans/rhi-freeze-decision.md` is written at the exit, and this
  proposal settles one sentence of it.

## Draft decision entry (D167; a draft until the owner approves it)

The date in angle brackets is the day of the owner's approval.

**D167. The pipeline cache's seal takes no key: `seal_cache` and `open_cache` freeze as they are, a
cache's payload is the third stated residual of `lactose-rhi-api`'s facade, and its guard is where
the caller keeps the file** (§3, §12.1, §20, §21, `lactose-rhi-api`, `lactose-rhi-null`,
`lactose-rhi-vulkan`, `lactose-rhi-metal`, `lactose-app-client`, `docs/plans/milestone-2.md`,
`docs/verification.md`)
- Why: the seal of D158 is a checksum, and bytes framed to pass it reach the driver, which Vulkan
  allows only for bytes the driver wrote (row 256; D165's addendum of lane `laptop-gate`). The row
  left it to the freeze decision of plan decision 5.13 to say whether `seal_cache` and `open_cache`
  take a key. The planner's proposal answers it ahead of the exit
  (`docs/proposals/pipeline-cache-key.md`), and the owner approved it on <date>.
  - *A key buys what a directory buys, and no more.* A per-installation key is a file, since a key
    in the binary is the same on every installation and the source is public. It stops a writer who
    can write the cache's file and cannot read the key's. The engine chooses both places, and where
    the key's place is private the cache can rest there too. A program running as the user reads
    the key, and it already has more than the cache gives: it can replace a cooked shader, and it
    can have the Vulkan loader load a library into the client. A key does not make the call sound
    either, since safe code that holds it seals what it likes.
  - *A cache's payload is the third residual.* A backend hands its driver a payload once the seal,
    the backend's identity and the driver's own header pass, and trusts it then as the driver's
    own, as a shader's code is trusted as the cook's. A driver's cache is the compiled form of
    those shaders. The seal keeps out what it kept out: a corrupt, a truncated, a stale and a
    foreign file.
  - *The guard is the file's place, and it is the caller's.* The caller keeps the file where only
    the user it runs as can write, and hands a device no cache it did not read from there.
    `lactose-app-client`'s default is `pipeline-cache.bin` in the working directory, which is no
    such place on a shared machine. It moves to a directory of the user's own before a build runs
    on a machine that is not the owner's, with the per-user directory D155 expects (row 256,
    milestone 5). `lactose-rhi-metal` keeps its private copy in such a directory, since Metal reads
    the path after the backend's check (milestone 3).
  - *Narrowing `seal_cache` closes nothing.* It cannot be private to three crates, and it cannot be
    `unsafe` in a crate that forbids `unsafe` (section 21). The door is
    `DeviceRequest::pipeline_cache`, a public field of bytes, and the file behind it.
  - *The freeze does not wait, and a key never needs the facade.* `seal_cache`, `open_cache`,
    `CacheIdentity` and `DeviceRequest::pipeline_cache` freeze as they are, at seal version 1, and
    the freeze decision cites this entry. If a key is ever wanted it goes around the caller's file,
    in the crate that owns the file, and changes neither the facade, a backend nor the suite. The
    format carries a version, and another version starts a cache empty, so a keyed version 2 in the
    facade stays open to section 20's amendment in the change that needs it. The proposal holds
    its design.
  - *What reopens it.* A cache file that must rest where a principal who cannot read the user's
    files can write, or a client that runs with more privilege than the writer of its files. A
    cache meant for an installation that did not write it needs a publisher's signature and a new
    decision, not this key.
  - Rules out: a key on `seal_cache` or `open_cache`, or in `DeviceRequest`, at the freeze; a key
    compiled into a binary; `unsafe fn seal_cache`; a copy of the seal's framing in a backend; in a
    build that runs on a machine that is not the owner's, a default cache file in a directory
    another account can write; a private copy of `lactose-rhi-metal`'s in such a directory.
- Driven by: verification row 256; `reviewer-gpu`'s finding G5 on lane `laptop-gate`;
  `docs/proposals/pipeline-cache-key.md`.
- Replaced: in D158's title, "with two stated residuals", and in its text, "Two residuals are
  accepted, and each device backend's `SAFETY.md` names both", which read three; in D158's "Rules
  out", the exception to "a safe call that a caller's arguments alone drive into undefined
  behaviour", which a cache's payload joins as the third residual; in D165's addendum of lane
  `laptop-gate`, "Closing that needs a keyed seal, which is not built (row 256)"; in row 256,
  "Owed at the exit" and "The seal itself is a lane's after the hold".
