# Proposal: the pipeline cache's facade freezes without a key

Status: proposal, not applied, revised after its review. Written against main at `f26d1b9`,
architecture revision 3.4, on 7 December 2026, while D165's hold stands. It answers verification
row 256 and takes its question off the path of the freeze decision that milestone 2's exit owes
(`docs/plans/milestone-2.md`, decision 5.13 and exit step 5). It ran no device and measured
nothing. Approved as recommended, it is applied by the coordinator as one decision entry, drafted
as D167 in the last section, row 256's new text, two new rows and amendments to three documents
under `crates/`. Each is a document in D165's sense, so each may merge while the hold stands, when
the coordinator says. One more block edits an agent's definition and is the owner's alone to
approve. It changes no code and no sentence of `docs/architecture.md`. It adds no lane to
milestone 2, and it names one small lane for after the hold.

The first version (commit `a6c06d5`) was reviewed. Every finding is accepted, and "What the review
changed" lists the answers. The recommendation's effect stands: the facade freezes with no key.
Two of its reasons were false and are replaced, and one question that the first version closed is
now re-gated to milestone 5.

## The question

Row 256 says the seal is a checksum and no key. Bytes framed as a seal by hand, or through
`lactose_rhi_api::seal_cache`, which is public and safe, pass both of `lactose-rhi-vulkan`'s checks
and reach `vkCreatePipelineCache` through `DeviceRequest::pipeline_cache`. A driver handed bytes it
did not write is outside valid usage (VUID-VkPipelineCacheCreateInfo-initialDataSize-00768 and
-00769), and the layer checks for neither. The row says closing it needs a keyed seal, a MAC under
a secret the installation holds. It leaves one thing owed at the exit: the freeze decision says
whether `seal_cache` and `open_cache` freeze as they are or take a key.

This proposal decides three things and defers one. The facade takes no key, and the two functions
freeze as they are. A cache's payload becomes a stated residual whose guard is a duty of the
caller's. A key kept in a file is never built. Whether the client's file takes a key that the
operating system holds is decided before a build leaves the owner's machines.

## What the seal is today

- **The format.** A magic number, a version, the backend's identity, the payload's length, the
  payload, and `xxh64` with seed 0 over all of it (`crates/rhi-api/src/pipeline.rs`; D158).
  `open_cache` answers `VersionMismatch` for another version or identity and `InvalidData` for the
  rest. A backend starts its cache empty on either, and the constructor never fails for it.
- **Who seals.** `lactose-rhi-vulkan` seals what `vkGetPipelineCacheData` returned, under the
  vendor, the device and the driver's cache UUID. `lactose-rhi-null` has no driver and seals its
  stage keys. The conformance suite seals payloads of its own under an identity of its own. One
  device test reseals a stale header, which the header's check refuses before the driver
  (`crates/rhi-vulkan/tests/device.rs`).
- **Who opens.** A backend alone. `lactose-rhi-vulkan` hands the driver a payload only once the
  seal passes under the device's identity and the payload's Vulkan header names the device
  (`crates/rhi-vulkan/src/pipeline.rs`). Bytes the driver then refuses start the cache empty.
- **Where the file is.** It is the caller's: D158 has the cache "sealed by the facade and stored by
  the caller". `lactose-app-client` reads `pipeline-cache.bin` in the working directory unless
  `--cache FILE` names another, and takes any path there (`crates/app-client/src/main.rs`). It
  loads the file before the device is made and stores it once the renderer's pipelines are made,
  before the first frame (`src/run.rs`). `cargo xtask measure` names one under each run's
  directory.
- **What the seal keeps out.** A corrupt file, a truncated one, a stale one and another driver's.
  D158 put the seal there because both spikes saw a driver crash on such a file. The suite's
  `cache_corrupt_truncated_or_foreign_starts_empty` holds the first, the second and the fourth, and
  `lactose-rhi-vulkan`'s `cache_that_fails_a_check_starts_empty` holds the stale one.
- **What it does not keep out.** Bytes made to pass. The format is in a public repository, and its
  checksum has no secret. The identity is no secret either: it is the vendor, the device and the
  driver's cache UUID, the same on every machine with that GPU and driver, and a device test reads
  it out of a sealed file.
- **What the client's file handling lets through.** The review probed the shipped `PipelineCache`
  on macOS. `store` writes to the fixed name `pipeline-cache.bin.partial` with `std::fs::write`
  and renames it (`crates/app-client/src/shaders.rs`). A link planted at that name was written
  through: a file of the user's outside the directory held the cache's bytes. `load` on a FIFO at
  the cache's path never returned. Both need a writer of the cache's directory and no driver.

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

**Who can put bytes in the file, and what stops each.** The person who writes the file and the
person who chose its bytes are not always one. The table keeps them apart, and it keeps a key in a
file apart from a key that the operating system's per-user store holds (DPAPI, the Keychain, the
Secret Service).

| Writer | What the writer has without the cache | What the cache's file adds | A key in a file | A key the operating system holds | The file's place, with the client's checks |
|---|---|---|---|---|---|
| A program running as the user, on Windows, on Linux and under the unsigned macOS development client | The user's account. It can start the client with a `--shaders` directory and a `--cache` file of its choosing, and so needs to write nothing. It can name a layer or a driver to the Vulkan loader through the environment, a settings file under the user's directories or a key under `HKEY_CURRENT_USER`, and the loader loads that library into the client (`tools/xtask/README.md`, "GPU runs") | Nothing | No: it reads the key | No: the loader's route stays open whatever the store answers | No |
| A program running as the user, on a macOS build signed with the hardened runtime, which notarization requires | Less than the account. Library validation refuses a library that neither Apple nor the client's team signed, so a layer or a driver that the program names does not load (the review's reading of Apple's and Khronos's documentation). It still writes the user's files | The driver's parse of its bytes, inside a client it cannot otherwise enter, where the shipped build lets no other program choose its shaders or its cache path | No: it reads the key's file | Yes, where the Keychain binds the item to the client's signature, which the review suspects and did not read. For Vulkan's cache only: `lactose-rhi-metal`'s private copy is read by its path | No: outside a sandbox container no directory is private from the user's own programs |
| Another account on the machine, where the file is in a directory that account can write | Where that is a shared install directory, the binary's directory, its libraries and the cooked shaders installed there: more than the cache gives. Where it is a `--cache` path on a shared volume, nothing in the user's session | For certain and through no driver: any file the user can write is overwritten through a link at the partial's name, and a FIFO at the cache's path stops the client's start (the review's probe). Then the driver's parse: a crash at least, code running as the user at worst | The driver's part, where that account can neither read nor replace the key. Not the two file defects | The same | Yes: the cache rests where that account cannot write, and the client refuses a link, a file that is not regular and a file or a directory another can write |
| The player, placing a file that someone else made: a downloaded cache | Its author has nothing until the player places it | A crash, or code running as the player. One crafted file passes the seal on every machine with that GPU and driver | Friction only: the download brings a key file with it | Yes: a download cannot carry it | No: the player puts it there |
| A writer with less privilege than the client's process: a client run elevated, over a file the user can write | The user's account, and not the elevated one | Elevation | Only where the key is out of the user's reach | The same | Yes, more cheaply: an elevated client reads no cache. `cargo xtask` refuses an elevated run; the client does not. In an elevated process the loader ignores its layer and driver path variables, though not `VK_INSTANCE_LAYERS` |
| The network | Nothing | Nothing: no code sends or receives a cache | Not needed | Not needed | Not needed |

An honest file from another installation is no threat. It loads where the GPU and the driver are
the same, as it should, and the identity and the header refuse it otherwise.

**What a key stops that the file's place does not.** It depends on where the key is held.

- *A key in a file* stops nothing more. Against another account it stops what the directory and
  the client's checks stop. Against a downloaded cache it is friction: the author ships a key file
  beside the cache, and the instructions name one more file to replace.
- *A key the operating system holds* stops one writer that nothing else stops: the author of a
  downloaded cache. A private directory does not refuse what its owner puts in it, and a download
  cannot carry a secret that the player's own store holds. On a macOS build signed with the
  hardened runtime it would stop a second: a program running as the user, which there can neither
  load a library into the client nor read the client's Keychain item.

So the first version's sentence, that a key buys what a directory buys, is true of a key in a file
and false of a key the operating system holds.

**How much the downloaded cache matters.** The review notes, as common knowledge it did not check,
that players of other engines have fetched shader and pipeline caches to avoid stutter. This engine
creates every pipeline at load, within a budget of 96 (architecture section 12.5), so its cache
saves seconds of start-up and no stutter in play: 96 pipelines cost 1.3 s cold under MoltenVK and
2.7 s under KosmicKrisp on the M1 (row 15). That weakens the reason to share one. It does not stop
an author from promising a gain. Whether players of this engine would place such a file is not
established, and the first version's claim that such a player would as readily replace a shader or
a library had nothing in the tree behind it. The decision does not rest on either guess. It is
taken before a build leaves the owner's machines, with that build's facts.

**What a key does not do.**

- It does not stop a program running as the user on Windows, on Linux or under the unsigned macOS
  development client. That writer has more than the cache gives (the table's first row).
- It does not make the call sound. Safe code that holds the key seals what it likes, and
  `DeviceRequest::pipeline_cache` stays a public field of bytes. D158 rules out "a safe call that a
  caller's arguments alone drive into undefined behaviour". The cache breaks that sentence today,
  and it would break it under a key. Only a backend that owned the key and its file would mend it,
  and D158 has the caller store the cache, not the backend.
- It does not cover `lactose-rhi-metal`'s private copy. Metal loads an archive by URL, so that
  backend checks a payload, writes it to a file and has Metal read the path
  (`crates/rhi-api/README.md`, "The pipeline cache"). Between the check and the read only the
  directory guards the file.
- It does not mend the client's file handling. The link at the partial's name and the FIFO at the
  cache's path work before any seal is read.
- It does not serve a cache meant to travel. A per-installation key refuses a cache shipped with
  the game or shared between machines, by design. That needs a publisher's signature, which is
  another design.

A key in a file buys little. A key the operating system holds buys one thing a directory cannot,
and neither needs the facade.

## The options

**A. Freeze the two as they are, state the residual, and decide the client's key at milestone 5.
Recommended.** The hazard is written where D158's other two residuals are:
`crates/rhi-api/README.md`, "The rules" and "The pipeline cache", and `crates/rhi-vulkan/SAFETY.md`.
A cache's payload is trusted as the driver's own once the seal, the identity and the header pass,
as a shader's code is trusted as the cook's. The guard is stated as a duty of the caller's, and
`lactose-app-client` is named as not yet meeting it. Before a build leaves the owner's machines,
the client hardens how it keeps the file, and the owner decides whether the file takes a key the
operating system holds.

**B. Narrow `seal_cache`, with no key.** There are three ways, and none closes anything.

- *Not public.* The backends are other crates, so the function stays `pub`. A lint could still
  hold it to the backends and the suite: CI already holds rules over named sets of crates, as
  `[unsafe_crates]` and the lint files that `cargo xtask boundary` checks do. So this way needs no
  copy of the framing in each backend, as the first version said it did. It still closes nothing:
  the format is public, and bytes framed by hand never call the function.
- *Not safe.* `unsafe fn seal_cache` cannot be declared in `lactose-rhi-api` or called in
  `lactose-rhi-null`. Both forbid `unsafe`, section 21 says neither is exempt, and rustc 1.99.0
  refuses the declaration under `#![forbid(unsafe_code)]` (a probe, since removed). It would take
  an amendment to section 21 and to `[unsafe_crates]` for two crates. D158 rules out `unsafe fn` on
  the traits for the same reason: the callers forbid `unsafe`.
- *A type that only a driver's read makes* (`reviewer-gpu`'s G5). No type survives the round trip
  through the disk. In `lactose-rhi-api` it is a name and not a guard.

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
  The key is in a file, or in the operating system's store through `lactose-platform`.

C1 gives every caller of the facade the check with no code of its own. The engine has one client
binary, so that is worth nothing yet. Every key worth building is C2's.

| | A: as they are, residual stated | B: narrowed, no key | C1: key in the facade | C2: key at the caller's file |
|---|---|---|---|---|
| `lactose-rhi-api`'s signatures | None change | None change under a lint; `seal_cache` becomes `unsafe` only with section 21 amended | `CacheKey`; a key on `seal_cache` and `open_cache`; a field on `DeviceRequest`; seal version 2 | None change |
| `lactose-rhi-vulkan`, now | Its `SAFETY.md` names a third residual | Nothing under a lint; an `unsafe` block with a comment that proves nothing new otherwise | Keeps the request's key for `Cache::open` and `Cache::seal`; with none, starts empty and returns no cache; `SAFETY.md` and README follow | Nothing |
| `lactose-rhi-null` | Nothing | Nothing under a lint; it joins section 21's table if the function is `unsafe` | As Vulkan, over its stage keys | Nothing |
| `lactose-rhi-metal`, later | Seals and opens as the README says; it names its private copy's directory itself | As A | Two calls take the key; the private copy's directory is still owed | As A |
| The conformance suite | Nothing; its cache cases stand | Named in the lint's list | The harness passes a key to every device it makes; two cases added; the thirty construction sites of `DeviceRequest` in seven crates gain a field where they spell every field | Nothing |
| The caller | Two file defects fixed after the hold; the file's keeping hardened before a build leaves the owner's machines | As A | Makes, stores and reads the key; the per-user directory is built now | The same as C1, and the tag |
| New dependencies | None | None | `hmac` and `sha2` in `lactose-rhi-api`, which `lactose-app` and so the server link; `getrandom` in the client | A key in a file: `hmac`, `sha2` and `getrandom` in `lactose-app-client`. A key in the store: the store's bindings in `lactose-platform`, which is FFI |
| What it adds over today | The residual is written down, its guard has an owner, and the one key that would matter has a date | Nothing against a file | A writer who cannot read the key is refused before the driver | The same as C1; with the store's key, a downloaded cache is refused too |

## The keyed seal, if it is built

This is the design a later lane would build. It is recorded so that milestone 5's decision starts
from it.

- **The MAC.** HMAC-SHA-256, with its 32-byte tag over the span the checksum covers. `sha2` 0.10.9
  is in `Cargo.lock`, for `lactose-xtask` alone; `hmac`, and the `subtle` it brings, would be new
  entries. `sha2`'s licence is MIT OR Apache-2.0 in the local registry. `hmac`'s and `subtle`'s
  were not read here, and `cargo deny check` settles them. A seeded `xxh64` is not a MAC: it is
  built for speed, not against forgery. BLAKE3's keyed mode brings more new crates and a C or
  assembly build. The standard library's SipHash is deprecated and its tag is 64 bits.
- **The key.** 32 bytes from the operating system's generator through `getrandom`, which is in
  `Cargo.lock` at 0.4.3 through `jobserver` alone and is MIT OR Apache-2.0. It is made at the first
  run that finds none.

**Where the key is held.** This is the choice that decides what the key is worth.

| | A file in the per-user directory | The operating system's per-user store |
|---|---|---|
| Another account | Stops what the directory stops | The same |
| A downloaded cache | Friction: the download brings a key file | Stopped: a download cannot carry it |
| A same-user program on Windows, on Linux and under the unsigned macOS client | No | No: the loader's route stays open |
| A same-user program on a hardened-runtime macOS build | No | Yes, for Vulkan's cache, where the Keychain binds the item to the client's signature |
| What it costs | Two lock entries and no FFI | FFI in `lactose-platform` for each system, and section 21's entry for `platform` amended to name it. DPAPI and the Keychain are part of their systems; the Secret Service is not always running |
| Where there is no store | Does not arise | The client loads the cache without the key and the download stays a stated residual there, or it loads none: milestone 5's choice |

A key that a file alone holds is not built. The store's facts in this table are not from the tree:
how DPAPI, the Keychain and the Secret Service bind a secret to a user or to a program was not read
here, and the review read only part of it.

- **Whose it is.** The crate that owns the cache's file, which today is `lactose-app-client` and
  its `PipelineCache`. Who the user is, whether the process is elevated and the store are
  `lactose-platform`'s: each is FFI, and `lactose-app-client` forbids `unsafe`. The per-user
  directory can be read from the environment with no FFI, and it is recommended to
  `lactose-platform` beside them. That crate has no per-user directory and lists none under "Not
  in this crate yet", and D155 already expects one of a binary that runs on a player's machine.
  `lactose-rhi-api` opens no file (D158) and sees no key.
- **Missing, unreadable or changed.** Missing: the client makes a key and keeps it. The old cache
  fails under the new key, starts empty, and is written again once the pipelines are made, before
  the first frame. Unreadable, or not 32 bytes: the same. Changed, as after a restore to another
  machine or account: the same, one cold start. Where a key can be neither read nor kept, the run
  holds none, hands the device no cache and writes none; row 52 already has a writable disk as not
  guaranteed. None of these fails the run. The client warns once and goes on.
- **Tests and the suite.** A test makes a key from fixed bytes. No test reads a key's file or the
  store but `lactose-app-client`'s and `lactose-platform`'s own. Under C1 the suite's harness
  passes one fixed key to every device it makes.
- **Cost at start-up.** One pass of SHA-256 over the file when the client loads it, and one when it
  stores the cache, once the pipelines are made. Both are on the start-up path, before the first
  frame. The M1's caches are 835,897 and 1,500,043 bytes (row 15). That is an estimated 1 to 4 ms
  each where the processor has no SHA instructions, against a fraction of a millisecond for `xxh64`
  and 9.6 ms for the 96 pipelines a warm cache makes. It is an estimate, and the lane that builds a
  key measures it.
- **The determinism boundary.** Untouched. `lactose-rhi-api` is in `[foundation]` and in neither
  `[boundary]` nor `[boundary_internal]` (`crate-tiers.toml`), and no crate of `[boundary]` depends
  on it. The key is random and differs by installation. It rests in the client binary's crate and
  in `lactose-platform`, and it reaches no hashed state.

## The freeze

Section 20 freezes an interface once its first real backend passes its suite, and lets a lane
amend one in the change that needs it, called out. Decision 5.13 adds one rule: an amendment that
changes what an existing backend must do goes to the planner before its merge. C1 is such an
amendment, and this proposal is that pass. So the choice is when, not whether it is allowed.

| | Amend before the freeze decision (C1 after the hold) | Freeze now, amend later if a fact calls for it |
|---|---|---|
| Agent runs | 14 to 21. The facade's 8 to 10: the lane, `reviewer` and `reviewer-gpu`, two or three fix rounds each with its `reviewer-diff`, and `merger`; seven crates and device runs make one fix round unlikely. The key's home in the client: `cache-key-file`'s 6 or 11 | None now. Later, the same lane, and `lactose-rhi-metal`'s two calls and `SAFETY.md` with it |
| The exit | Exit step 5 waits for it. It cannot merge while the hold stands, and the freeze decision cannot be written until it has | Step 5 is free. The freeze decision cites D167 |
| The records | It changes measured inputs after the measurement commit: the sources of the facade, both backends and the client, the request sites of three more crates, and `Cargo.lock`. Its runs of `rhi-conformance`, `gpu-cost` and `triangle` are steering (plan, section 3). The freeze decision is written from the conformance files of record under lavapipe, MoltenVK and the laptop's RTX 4070, which would predate the seal it freezes unless the owner sits those machines again | Untouched |
| The lock | `hmac` and `subtle` enter `Cargo.lock`, in a push made alone with its Windows check (D125) | None now |
| What it must design first | Where a key rests on three operating systems. No per-user directory exists in the tree | Nothing now. The directory arrives with the build that leaves the owner's machines |
| What a player sees | Nothing: no build has left the owner's machines | If a keyed version 2 ever lands, one cold start for each installation: 96 pipelines at 13.8 ms each under MoltenVK and 27.9 ms under KosmicKrisp, 1.3 s and 2.7 s (row 15) |

Freezing now loses nothing. The format carries a version, and `open_cache` answers another version
before it reads the checksum, so a keyed version 2 stays open at the cost of one cold start. A key
has a home that never touches the facade, which is C2. The review adds a third route: a
process-wide key that the two functions read, which changes no backend either. Amending first
spends fourteen runs or more and the exit's time on a key that stops no writer C2 does not.

## The recommendation

Take option A. `seal_cache`, `open_cache`, `CacheIdentity` and `DeviceRequest::pipeline_cache`
freeze as they are, at seal version 1, and the freeze decision cites D167 for it. A cache's payload
becomes the facade's third stated residual, beside D158's two: the "Null alone" column and a
shader's code. Its guard is a duty of the caller's, and four pieces of work carry it:

- after the hold, a small lane mends the two defects of the client's file handling (a new row,
  milestone 3);
- `lactose-rhi-metal`'s lane names its private copy's directory itself (a new row, milestone 3);
- before a build leaves the owner's machines, `lactose-app-client` hardens how it keeps the file
  (row 256, milestone 5, where D155's per-user directory is also owed);
- before that same build, the owner decides whether the client's file takes a key the operating
  system holds (row 256, milestone 5).

**The key at the client's file is re-gated, not refused.** The review's choice was between
recording "no key" with a build that leaves the owner's machines as what reopens it, and re-gating
the key. Such a build is the project's own plan. A decision whose reopening is certain is a
deferral written as a decision, so D167 says what it is: the facade's question is closed, and the
client's is milestone 5's. A key in a file is closed too, as not worth building. What is deferred
is the one key that stops a writer nothing else stops.

**The planner's leaning for milestone 5.** Build it where the store is part of the system: DPAPI
on Windows and the Keychain on macOS, as one per-user protect and unprotect in `lactose-platform`
that the client's `PipelineCache` calls. Two facts would change it. The first is a shipped build
that lets players add code of their own, as libraries or scripts: a placed cache is then no new
door. The second is a store that does not bind what the review suspects it binds, which the
milestone's plan reads before it decides. It is not decided now because its inputs do not exist:
which platforms ship, whether the macOS build is signed with the hardened runtime, where a shipped
build keeps its shaders and who may choose them.

Two facts would change the recommendation itself. The first is a build that is to leave the
owner's machines before milestone 5: the milestone-5 items then come forward with it. The second
is a second caller of the facade that stores caches of its own, which would make a key below the
caller worth its cost.

## The lanes

The recommendation costs no agent run past this proposal's reviews: the coordinator applies the
text below. Two things follow it.

**A small lane after the hold, `cache-file`.** It mends the two defects the review's probe showed
in the shipped client, and it is independent of the owner's answer. It is gated at milestone 3. No
criterion of milestone 2 reads it, and a fix before the exit would change a measured input after
the measurement commit. Today the writers of the cache's directory are the owner's own machines.
Milestone 3 is the next exit, and well before any build leaves them. It is separate from milestone
5's change of directory, which needs `lactose-platform` and a design.

**A rider.** It is rustdoc alone, so it is code and waits for the hold to end. The first lane that
edits `crates/rhi-api/src/pipeline.rs` or `src/caps.rs` after milestone 2's exit carries it, and
`lactose-rhi-metal`'s lane at the latest:

- on `seal_cache`, in place of "For backends.": "For backends: a device backend seals what its
  driver returned and nothing else, since it hands its driver what this sealed as the driver's own
  (`README.md`, "The rules", the third residual). `rhi-null`, the suite and tests seal bytes that
  no driver is handed.";
- on `DeviceRequest::pipeline_cache`, a last sentence: "Bytes that pass reach the driver as its
  own, so the caller is to read them only from a file that the user alone can write (`README.md`,
  "The rules", the third residual)."

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `cache-file`: recommended, and the coordinator's to route | In `lactose-app-client`'s `src/shaders.rs` and its README. `store` makes its temporary file new, under a name of its own choosing, and renames it. `load` opens with the platform's no-follow and non-blocking flags, then checks the type and the length of the file it opened, never the path before the open, and reads no more than a bound the lane states against row 15's sizes | The hold ended | A test for each in a directory the test makes. The store's test plants its link at the name the store will open, through a seam that fixes that name, so that the old `std::fs::write` fails it by writing through the link and a mere change of name does not pass it. A link, a FIFO and a file past the bound at the cache's path each give `load` no bytes and return. On Windows the lane says what stands for a link and a FIFO, or that nothing does. Every merge gate of `docs/agents.md`; the push alone if a manifest changes (D125) | 5: a small lane |
| `cache-key-store` (C2, the store's key): the planner's leaning for milestone 5, not for now | `lactose-platform` gains a per-user protect and unprotect over DPAPI and the Keychain, with section 21's entry for `platform` amended; Linux has no store in this lane and loads its cache as today; `lactose-app-client`'s `PipelineCache` calls it, and the default path and the client's checks of row 256 come with it | The hold ended. Milestone 5's facts, or the owner's ruling to build without them | Tests in both crates: a file protected under another user's or another machine's key gives `load` no bytes and the device starts `Empty`; a missing key is made and the cache starts empty; no store runs with no cache and no error. The Windows half runs in CI's Windows job or on the owner's machines. The cost at start-up, measured. Every merge gate; the lock's push alone (D125) | 13 to 17: 2 to 4 for section 21's amendment, a planner pass and its review; a lane in `lactose-platform` of 5 to 7; then the client's 6 |
| `cache-key-file` (C2, a key in a file): not recommended | In `lactose-app-client`: `src/shaders.rs`, `src/main.rs`, `Cargo.toml`, the README, the workspace manifest and `Cargo.lock`. `PipelineCache` gains the key's file, the tag on `store` and its check on `load`, and the default path and the key move to a per-user directory | The hold ended. The owner's answer on where the per-user directory is resolved | Tests in the crate: a file sealed under another key gives `load` no bytes, so the device starts `Empty` and the driver sees none; a missing key is made and the cache starts empty; a key that cannot be written runs with no cache and no error. The cost at start-up, measured. Every merge gate, with `cargo deny check` on the new entries; the lock's push alone (D125) | 6 where the client resolves the directory from the environment: a small lane's 5, and 1 for `reviewer-gpu`. 11 where `lactose-platform` does: a lane there of 5 first. The lock's push alone either way |
| `cache-key` (C1): not recommended | The signatures above in `crates/rhi-api/src/pipeline.rs` and `src/caps.rs`; the suite's harness and cases; `lactose-rhi-null`'s and `lactose-rhi-vulkan`'s `pipeline.rs`, READMEs and `SAFETY.md`; the request sites of seven crates; and all of `cache-key-file` but its tag | The same, and it merges before the freeze decision is written | The same tests, and two suite cases on every backend: a cache sealed under another key starts `Rejected` with no message, refused before the driver; a device made with no key starts `Empty` and returns no cache. `cargo xtask gpu` under MoltenVK and KosmicKrisp on the M1 under the GPU lock, lavapipe in CI, and the Windows machines as the owner rules | 14 to 21: 8 to 10 for the facade, and `cache-key-file`'s 6 or 11 for the key's home. The lock's push alone |

Where the per-user directory is resolved has a recommendation of its own: `lactose-platform`. The
client's checks of row 256 need to know who the user is and whether the process is elevated, and
both are FFI.

## Text for the coordinator (exact)

Applied when the owner approves the recommended option, and not before. Each OLD is whole lines of
the named file at `f26d1b9`, occurring once in it. A NEW of more lines replaces them, and an ADD
has no OLD. Nothing here edits `docs/decisions-log.md` but the entry in the last section, appended.
The new rows name each other by subject and by D167, never by a row number.

**Row 256, and two new rows.**

~~~text
=== docs/verification.md line 256: the seal's row: the facade decided, the client's duties and the store's key re-gated to milestone 5
OLD:
| The pipeline cache's seal is a checksum and no key (D158; D165's addendum of lane `laptop-gate`; `reviewer-gpu`'s G5 there). `lactose-rhi-vulkan` hands the driver only a payload that passes the seal under the device's identity and whose Vulkan header, as far as the payload holds it, names the device, which keeps a corrupt, a truncated or a stale file from the driver. Bytes framed as a seal by hand, or through `lactose_rhi_api::seal_cache`, which is public and safe, pass both checks and reach `vkCreatePipelineCache` through `DeviceRequest::pipeline_cache`, and a driver handed bytes it did not write is outside valid usage (VUID-VkPipelineCacheCreateInfo-initialDataSize-00768 and -00769), which the layer checks for neither. `crates/rhi-vulkan/SAFETY.md` states it. No code of the engine's does it: `seal_cache`'s callers are the two backends, which seal what the device returned, the conformance suite, under an identity of its own, and one device test's stale case, which the header's check refuses before the driver. **Open**: closing it needs a keyed seal, a MAC under a secret the installation holds, since narrowing `seal_cache` stops no bytes written to the cache's file. A key changes `seal_cache` and `open_cache`. Owed at the exit: the decision on `rhi-api`'s freeze (plan decision 5.13) says whether the two freeze as they are or take a key. The seal itself is a lane's after the hold | 2 |
NEW:
| The pipeline cache's seal is a checksum and no key (D158; D165's addendum of lane `laptop-gate`; `reviewer-gpu`'s G5 there). `lactose-rhi-vulkan` hands the driver only a payload that passes the seal under the device's identity and whose Vulkan header, as far as the payload holds it, names the device, which keeps a corrupt, a truncated or a stale file from the driver. Bytes framed as a seal by hand, or through `lactose_rhi_api::seal_cache`, which is public and safe, pass both checks and reach `vkCreatePipelineCache` through `DeviceRequest::pipeline_cache`, and a driver handed bytes it did not write is outside valid usage (VUID-VkPipelineCacheCreateInfo-initialDataSize-00768 and -00769), which the layer checks for neither. `crates/rhi-vulkan/SAFETY.md` states it. No code of the engine's does it: `seal_cache`'s callers are the two backends, which seal what the device returned, the conformance suite, under an identity of its own, and one device test's stale case, which the header's check refuses before the driver. **Decided** (D167; `docs/proposals/pipeline-cache-key.md`): `lactose-rhi-api`'s facade takes no key, and `seal_cache` and `open_cache` freeze as they are at seal version 1. A cache's payload is the facade's third stated residual, beside D158's two, trusted as the driver's own once the seal, the identity and the header pass. Its guard is a duty of the caller's. No key that a file alone holds is built: against another account it stops what the file's place stops, and a downloaded cache brings its own. **Open**, both before a build leaves the owner's machines. First, what `lactose-app-client` does with the file, which is `pipeline-cache.bin` in the working directory unless `--cache` names another, read as it is found. The client is to write through a temporary file that it creates new; open no link, and read only a regular file of bounded length; start empty from a file, or from a directory, that is not the user's or that another can write, `--cache`'s included; keep its default in the user's local cache directory, which neither roams nor syncs, is not Windows's `LocalLow` and holds nothing the game received from others; and read no cache when the process is elevated. The first two are owed sooner, under the row on `PipelineCache`. Who the user is and whether the process is elevated are FFI, so they are `lactose-platform`'s to answer. Second, whether the client's file takes a key that the operating system's per-user store holds (DPAPI, the Keychain, the Secret Service). It is the one key that refuses a cache the player was given and placed: one crafted file passes the seal on every machine with that GPU and driver, since the identity is no secret, and a private directory does not refuse what its owner puts in it. On a macOS build signed with the hardened runtime it would also refuse a same-user program's file, which no directory outside a sandbox container does, for Vulkan's cache and not for `lactose-rhi-metal`'s private copy. Owed for that decision: which platforms ship, whether the macOS build is so signed, where a shipped build keeps its shaders and who may choose them, and how each store binds a secret to a user or to the client, which the proposal's review read in part | 5 |

=== docs/verification.md after line 261, the file's last line and the table's last row: two rows added, in this order
ADD:
| `lactose-app-client`'s `PipelineCache` trusts the directory its file is in (D167; the review of `docs/proposals/pipeline-cache-key.md`, whose probe linked the shipped type and ran 10 of 10 on macOS). `store` writes the bytes with `std::fs::write` to the fixed name `<cache>.partial` and renames that over the cache (`crates/app-client/src/shaders.rs`). A link planted at that name is written through: `store` returned `Ok`, a file of the user's outside the directory held the cache's bytes, and the cache's path became a link to it. `load` reads whatever is at the path with `std::fs::read`: a FIFO there never returned, so the client's start hangs, and by inspection a link to an endless device reads without bound. A writer of the cache's directory gets both through no driver, and no key changes either. Shown on macOS; Linux runs the same code; Windows was not probed. **Open**: a lane after the hold makes the temporary file new under a name of its own choosing; opens the cache with no-follow and non-blocking flags and then checks the type and the length of the file it opened, never the path before the open, since a FIFO blocks in the open itself and a check before it races; and reads no more than a bound set against the cache sizes in the row on MoltenVK and KosmicKrisp. Each has a test, and the store's test plants its link at the name the store will open, so that the old `std::fs::write` fails it and a mere change of name does not pass it. It is separate from the directory's move and the client's other duties, which are the seal's row's | 3 |
| `lactose-rhi-metal`'s private copy of the pipeline cache (D167). Metal loads a binary archive by URL, so the backend writes the payload it opened to a file of its own and loads that (`crates/rhi-api/README.md`, "The pipeline cache"). Metal reads the path after the backend's check, so a file that another can replace between the two is a payload no check saw, with a key or without one. The backend names the directory itself, and `DeviceRequest` gains no field for it: the per-user temporary directory that the system gives the process, in which the backend creates the file new, under a name of its own choosing, readable and writable by the user alone. That guards against another account. It does not guard against a program running as the same user, from which no directory outside a sandbox container is private; on a macOS build signed with the hardened runtime that is part of the seal's row's second question, and a key the Keychain holds would not cover this copy. **Open**: the lane that builds `lactose-rhi-metal` says in its `SAFETY.md` where the directory is and how it is found, checks its owner and mode in a test, and says whether Metal reads the file after the archive is made, which decides when the copy is removed | 3 |
~~~

**`crates/rhi-api/README.md`.** The seal's limit in "The pipeline cache", and the third residual in
"The rules".

~~~text
=== crates/rhi-api/README.md lines 834-839: "The pipeline cache": the seal's limit, the caller's duty, and the private copy's place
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
  (the third residual of "The rules"; D167). Keeping other writers from the file is a duty
  of the caller's and no check of the facade's: the file is to rest where only the user the
  process runs as can write, and what is read is to be a regular file of the user's own.
  `lactose-app-client` does not meet that duty yet (verification row 256).
- `seal_cache` is for backends. A device backend seals what its driver returned and nothing
  else. `rhi-null` has no driver and seals its stage keys, and the suite's and the tests'
  cases seal bytes that no driver is handed.
- `rhi-metal` writes the opened payload to a private file and loads that, since Metal loads
  an archive by URL; it neither loads nor returns a cache while shader validation is on
  (`pipeline_cache` is then empty). The backend names the private file's directory itself,
  one that only the user can write, since Metal reads the path after the backend's check.
  The request carries no path for it (D167).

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
The guard is a duty of the caller's and no check of the facade's: the caller is to keep the
file where only the user it runs as can write ("The pipeline cache"). `lactose-app-client`
does not meet it yet, and whether its file also takes a key that the operating system holds
is decided before a build leaves the owner's machines (verification row 256). The facade
takes no key.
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
   checks for neither, and what the driver does with them is the driver's. Nothing in this
   crate guards against them. The guard is a duty of the caller's: it is to keep the file
   where only the user the process runs as can write (`crates/rhi-api/README.md`, "The
   pipeline cache"). `lactose-app-client` does not meet that duty yet (verification row
   256), so it is no precondition that this crate takes as met. No test hands the driver
   bytes it did not write (D165).

=== crates/rhi-vulkan/SAFETY.md lines 210-211: the cache's bullet names the residual
OLD:
  reach the driver once their header names it, and only they can break 00768 or 00769. It
  is destroyed with the device, after every creation that used it.
NEW:
  reach the driver once their header names it, and only they can break 00768 or 00769 (the
  third residual above). It is destroyed with the device, after every creation that used it.
~~~

**`crates/app-client/README.md`.** What the file is owed, and that the crate does not yet give it.

~~~text
=== crates/app-client/README.md line 48: the cache file's place
OLD:
`pipeline-cache.bin` in the working directory unless named. Paced, the run ends when the
NEW:
`pipeline-cache.bin` in the working directory unless named. Its bytes reach the driver as
the driver's own once the seal passes, so the file is to rest where only the user can write.
This crate does not yet see to that: it reads whatever is at the path, and it writes through
a file of a fixed name beside it (D167; verification row 256 and the row on `PipelineCache`).
Paced, the run ends when the
~~~

**`.claude/agents/reviewer-gpu.md`: the owner's alone to approve.** Item 11 calls a safe call that
an argument drives into a valid-usage breach unsound whatever its docs ask, and it excepts no
residual. That is how G5 arose, and with D167 applied the next GPU review would raise row 256
again. This block is an agent's definition. No agent applies it on another agent's word: the
coordinator puts it to the owner with the question below, and it is applied only on the owner's
own approval. If the owner declines it, D167 loses its bullet "A stated residual is no review
finding", the file's name in its scope and the last clause of its "Replaced" line.

~~~text
=== .claude/agents/reviewer-gpu.md lines 172-174: item 11: the stated residuals are no finding
OLD:
    a safe call that some argument drives into a Vulkan valid-usage violation or a Metal
    API-validation error is unsound whatever its docs ask of the caller; the layer's VUID, or
    Metal's validation message, is the trigger. Each `// SAFETY:` names the valid usage it relies
NEW:
    a safe call that some argument drives into a Vulkan valid-usage violation or a Metal
    API-validation error is unsound whatever its docs ask of the caller; the layer's VUID, or
    Metal's validation message, is the trigger. D158's two residuals and D167's, and no other,
    are the exception. A breach is inside one only where the input that reaches it passes every
    check the residual names, and the backend's `SAFETY.md` names that residual. Where a check
    the residual names is missing, weakened or skipped, the breach is a finding. So is a breach
    where the residual's named guard is neither kept nor held open by a verification row whose
    gate has not passed. Each `// SAFETY:` names the valid usage it relies
~~~

**Not edited.** `crates/rhi-vulkan/README.md`'s bullet on the cache already says the checksum is
no secret and points at `SAFETY.md`. `crates/rhi-api/src` and its rustdoc wait for the rider above.

**The freeze decision.** `docs/plans/rhi-freeze-decision.md` does not exist yet. When the planner
writes it at the exit, its list of what is frozen carries this sentence:

~~~text
The pipeline cache's calls freeze as they are: `seal_cache`, `open_cache`, `CacheIdentity`,
`CacheStart`, `Device::pipeline_cache` and `DeviceRequest::pipeline_cache`, at seal version 1. The
facade takes no key, and a cache's payload is the facade's third stated residual (D167).
~~~

## The owner's question

The coordinator asks it once. The edit of `reviewer-gpu`'s item 11 is asked beside it, as its own
approval.

```json
{"questions":[
{"header":"Cache seal","question":"The pipeline cache file is guarded by a checksum, not a secret, so chosen bytes in that file reach the GPU driver (verification row 256). The review found one writer that only a key stops, and two on a signed macOS build: a cache file a player downloads and places, and on that build a program running as the player. A private directory stops neither, and nor does a key kept in a file: the download brings its own, and the program reads it. A key held by the operating system (DPAPI, the Keychain) stops the download, and on that build is expected to stop the program. No key of any kind needs `rhi-api` to change. What is decided now?","multiSelect":false,"options":[
{"label":"Freeze keyless; M5 decides (Recommended)","description":"`seal_cache` and `open_cache` freeze as they are, and D167 records a cache's bytes as a stated residual whose guard is the client's duty. Documents only, nothing on the exit's path. A small lane after the hold, about 5 agent runs, mends two defects the review found in how the client writes and reads the file. Before a build leaves your machines, the client hardens how it keeps the file, and you decide then whether it takes an OS-held key, with the platforms, the signing and the shipped layout known. A key kept in a file is ruled out."},
{"label":"OS-held key now","description":"After the hold: `lactose-platform` gains a per-user protect and unprotect over DPAPI and the Keychain, which is FFI and amends section 21, and the client seals its file with it. About 11 to 13 agent runs in two lanes, plus 2 to 4 for section 21's amendment, a planner pass and its review: 13 to 17 in all. A lockfile push made alone, and its Windows half runs in CI or on your machines. `rhi-api` still freezes as it is. On Windows and macOS it refuses a downloaded cache from now on; Linux has no store in this lane and stays as it is. It is built before any build leaves your machines and before signing and the shipped layout are decided."},
{"label":"File-held key now","description":"After the hold: HMAC-SHA-256 under a key in a per-user file, in `lactose-app-client`. About 6 agent runs if the client resolves the per-user directory itself, about 11 if `lactose-platform` does, and a lockfile push made alone either way for two new entries. `rhi-api` still freezes as it is. Against another account it stops only what a private directory also stops, and a download can bring its own key file."},
{"label":"Key in the facade","description":"After the hold and before the freeze decision: `seal_cache` and `open_cache` take a key, the device request carries one, and both backends, the suite and about thirty request sites in seven crates change. 8 to 10 agent runs for the facade, on top of the 6 or 11 that the file-held key costs for the key's home in the client: 14 to 21 in all. A lockfile push made alone, the exit waits for it, and the conformance records of the measurement commit would predate the seal they freeze. As designed its key is in a file, so it stops only what the file-held key stops, and no downloaded cache."}]}
]}
```

Narrowing `seal_cache` is not offered. It closes nothing against the file. The text above is the
first option's. Any other answer comes back to the planner: the second needs section 21's entry for
`platform` amended, and this proposal drafts no amendment for it.

## What the review changed

- **S1, the downloaded cache.** Accepted. The table now keeps the file's writer and its bytes'
  author apart, and a key in a file apart from a key in the operating system's store. The summary
  sentence is corrected wherever it stood: "The threat", row 256, D167 and the owner's question.
  The choice is the review's second: D167 closes the facade's question and a file-held key, and
  re-gates a key in the store at the client's file to milestone 5 ("The recommendation").
- **S2, a notarized macOS build.** Accepted. The same-user row and the claim built on it are scoped
  to Windows, Linux and the unsigned macOS development client. A hardened-runtime build has a row
  of its own. The S1 choice covers what would reopen the key: the key is open until milestone 5,
  and whether the macOS build is so signed is one of the facts that decision is owed. The row on
  `lactose-rhi-metal`'s copy says which threat it covers.
- **S3, a guard the code does not keep.** Accepted. Each NEW block that states the guard states it
  as the caller's duty and names `lactose-app-client` as not yet meeting it: both blocks of
  `crates/rhi-api/README.md`, `SAFETY.md`'s item 3, `crates/app-client/README.md` and D167.
- **S4, what the client must do.** Accepted. Row 256's milestone-5 text lists the client's five
  duties. The two defects of the shipped client have a row of their own, gated at milestone 3, and
  a lane ("The lanes").
- **M1.** D167's "Replaced" line is complete, row 256's open sentence and its gate included.
- **M2.** The reason is corrected: a lint could hold `seal_cache` to named crates. The conclusion
  stands, since bytes framed by hand call no function.
- **M3.** Decided: the backend names the private copy's directory, and `DeviceRequest` gains no
  field. The request has thirty construction sites in seven crates.
- **M4.** Corrected: the client stores the cache once the pipelines are made, before the first
  frame, so a tag's cost is on the start-up path.
- **M5.** Corrected: a writer of a shared install directory has the binary, its libraries and the
  shaders there.
- **M6.** A block for `reviewer-gpu`'s item 11 is in "Text for the coordinator", marked as the
  owner's alone to approve, and D167 names it.
- **M7.** Corrected in the README's block and in the rider: `rhi-null`, the suite and the tests
  seal bytes that no driver is handed.
- **M8.** Each keyed option lists the lock's push made alone. The file-held key is costed for both
  places the directory could be resolved, and C1 is recosted at 14 to 21, the key's home included.

## What this proposal could not establish

- Whether any driver's cache parse can be driven past a crash. The evidence is the two spikes'
  files. No device was run for this proposal, and D165 rules out a test that hands a driver bytes
  it did not write.
- What the closed drivers do with a cache whose header is theirs and whose body is not. Only
  MoltenVK's and Metal's behaviour is in the tree.
- Whether players of this engine would place a downloaded cache. It is a guess either way.
- How the operating systems' stores bind a secret. That DPAPI answers any program of the user,
  that the Keychain can bind an item to the client's signature, and that the Secret Service is not
  always running are not from the tree and were not read here. The review read Apple's and
  Khronos's pages for the loader's route under the hardened runtime, and marks the Keychain's part
  suspected. Row 256 owes the reading to milestone 5's decision.
- That the per-user temporary directory macOS gives a process is the user's alone. The row on
  `lactose-rhi-metal`'s copy has its lane check the owner and the mode in a test.
- What stands for a planted link and a FIFO on Windows. The review's probe ran on macOS.
- Whether a common launcher's library folder is writable by every local account, which decides how
  often the shared install directory arises.
- The licences of `hmac` and `subtle`, and the cost of HMAC-SHA-256 over the M1's caches. The
  first is `cargo deny check`'s to settle and the second is an estimate. Neither bears on the
  recommendation.
- `docs/verification.md` was read at rows 15, 18, 52, 179 and 256 to 261 and searched by keyword,
  not whole, and D158 at its residuals, its cache item and its rules. The review's wider search
  found no other row or decision that speaks of a key.
- The freeze decision itself. `docs/plans/rhi-freeze-decision.md` is written at the exit, and this
  proposal settles one sentence of it.

## Draft decision entry (D167; a draft until the owner approves it)

The date in angle brackets is the day of the owner's approval.

**D167. The pipeline cache's facade takes no key: `seal_cache` and `open_cache` freeze as they are,
a cache's payload is the third stated residual of `lactose-rhi-api`'s facade, its guard is a duty
of the caller's that `lactose-app-client` does not yet meet, no key that a file alone holds is
built, and whether the client's file takes a key the operating system holds is decided before a
build leaves the owner's machines** (§3, §12.1, §20, §21, `lactose-rhi-api`, `lactose-rhi-null`,
`lactose-rhi-vulkan`, `lactose-rhi-metal`, `lactose-app-client`, `lactose-platform`,
`docs/plans/milestone-2.md`, `docs/verification.md`, `.claude/agents/reviewer-gpu.md`)
- Why: the seal of D158 is a checksum, and bytes framed to pass it reach the driver, which Vulkan
  allows only for bytes the driver wrote (row 256; D165's addendum of lane `laptop-gate`). The row
  left it to the freeze decision of plan decision 5.13 to say whether `seal_cache` and `open_cache`
  take a key. The planner's proposal answers it ahead of the exit, revised after its review
  (`docs/proposals/pipeline-cache-key.md`), and the owner approved it on <date>.
  - *No key needs the facade.* A key at the caller's file changes neither the facade, a backend nor
    the suite, and it stops every writer a key in the facade would. So `seal_cache`, `open_cache`,
    `CacheIdentity` and `DeviceRequest::pipeline_cache` freeze as they are, at seal version 1, and
    the freeze decision cites this entry. The format carries a version, and another version starts
    a cache empty, so a keyed version 2 stays open to section 20's amendment in the change that
    needs it, at one cold start. A key does not make the call sound either: safe code that holds
    it seals what it likes.
  - *A key that a file alone holds is not built.* Copying the file copies the key. Against another
    account it stops what the file's place and the client's checks stop. Against a cache the player
    was given it is friction: the download brings a key file with it.
  - *A key the operating system holds is milestone 5's decision.* It is the one key that stops a
    writer nothing else stops. A cache that a player downloads and places passes a private
    directory, since its owner put it there, and one crafted file passes the seal on every machine
    with that GPU and driver, since the identity is no secret. A download cannot carry a secret
    that the player's own store holds. On a macOS build signed with the hardened runtime such a key
    would also refuse a same-user program's file, for Vulkan's cache. It is decided before a build
    leaves the owner's machines, at the client's file and through `lactose-platform`, with what
    that build's plan knows and today does not: which platforms ship, whether the macOS build is
    so signed, where a shipped build keeps its shaders and who may choose them, and how each store
    binds a secret (row 256).
  - *On Windows, on Linux and under the unsigned macOS development client, a program running as
    the user has more than the cache gives.* It can start the client with shaders and a cache of
    its choosing, and it can have the Vulkan loader load a library into the client. No key and no
    directory stops it, and none is asked to.
  - *A cache's payload is the third residual.* A backend hands its driver a payload once the seal,
    the backend's identity and the driver's own header pass, and trusts it then as the driver's
    own, as a shader's code is trusted as the cook's. A driver's cache is the compiled form of
    those shaders. The seal keeps out what it kept out: a corrupt, a truncated, a stale and a
    foreign file.
  - *The guard is a duty of the caller's, and the client does not meet it yet.* The caller is to
    keep the file where only the user it runs as can write. `lactose-app-client` reads
    `pipeline-cache.bin` in the working directory, or any path `--cache` names, as it finds it.
    Two defects of its file handling are mended by a lane after the hold: `store` writes through a
    link planted at its temporary file's fixed name, and `load` never returns from a FIFO
    (milestone 3). Before a build leaves the owner's machines, the client writes through a
    temporary file it creates new, opens no link, reads only a regular file of bounded length,
    starts empty from a file or a directory that is not the user's or that another can write,
    keeps its default in the user's local cache directory, and reads no cache when elevated (row
    256, milestone 5, with the per-user directory D155 expects). No document states the guard as
    met until it is.
  - *`lactose-rhi-metal` names its private copy's directory itself.* Metal reads the path after
    the backend's check, so the copy rests in the per-user temporary directory the system gives
    the process, created new and readable by the user alone. `DeviceRequest` gains no field for it:
    the request has thirty construction sites in seven crates and no default. That guards against
    another account, and not against a same-user program (milestone 3).
  - *Narrowing `seal_cache` closes nothing.* A lint could hold it to the backends and the suite, as
    CI holds other rules over named crates, and it cannot be `unsafe` in a crate that forbids
    `unsafe` (section 21). Neither stops bytes framed by hand. The door is
    `DeviceRequest::pipeline_cache`, a public field of bytes, and the file behind it.
  - *A stated residual is no review finding.* `reviewer-gpu`'s item 11 calls a safe call that an
    argument drives into a valid-usage breach unsound whatever its docs ask, which is how G5
    arose. The item excepts D158's two residuals and this entry's, and no other. A breach is
    inside one only where the input that reaches it passes every check the residual names, and
    the backend's `SAFETY.md` names that residual. A check the residual names that is missing,
    weakened or skipped is a finding: a residual covers what passes its checks, not the checks
    failing. So is a guard that is neither kept nor held open by a verification row whose gate
    has not passed. The owner approves that edit of the agent's definition with this entry.
  - *What reopens the facade's question.* A second caller of the facade that stores caches of its
    own. A cache meant for an installation that did not write it needs a publisher's signature and
    a new decision, not this key.
  - Rules out: a key on `seal_cache` or `open_cache`, or in `DeviceRequest`, at the freeze; a key
    that a file alone holds; a secret key compiled into a binary; `unsafe fn seal_cache`; a field
    of `DeviceRequest` that names `lactose-rhi-metal`'s private directory; a document that states
    the caller's guard as kept while row 256 is open; in a build that has left the owner's
    machines, a cache file read from a directory another account can write, or read by an elevated
    client.
- Driven by: verification row 256; `reviewer-gpu`'s finding G5 on lane `laptop-gate`;
  `docs/proposals/pipeline-cache-key.md` and its review.
- Replaced: in D158's title, "with two stated residuals", and in its text, "Two residuals are
  accepted, and each device backend's `SAFETY.md` names both", which read three; in D158's "Rules
  out", the exception to "a safe call that a caller's arguments alone drive into undefined
  behaviour", which a cache's payload joins as the third residual; in D165's addendum of lane
  `laptop-gate`, "Closing that needs a keyed seal, which is not built (row 256)"; in row 256,
  "**Open**: closing it needs a keyed seal, a MAC under a secret the installation holds, since
  narrowing `seal_cache` stops no bytes written to the cache's file. A key changes `seal_cache`
  and `open_cache`", "Owed at the exit: the decision on `rhi-api`'s freeze (plan decision 5.13)
  says whether the two freeze as they are or take a key" and "The seal itself is a lane's after
  the hold", and its gate, 2, which is 5; in `crates/rhi-api/README.md`, "Two residuals are
  accepted (D158), and each device backend's `SAFETY.md` names both"; in
  `crates/rhi-vulkan/SAFETY.md`, "Two residuals are accepted (D158)"; in
  `.claude/agents/reviewer-gpu.md`, item 11's rule with no exception.
