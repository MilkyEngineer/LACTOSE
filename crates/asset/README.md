# SILO (`lactose-asset`)

The asset store (architecture section 4, `asset`; section 14): cooked packs mounted and
read through `lactose-io`, one load per asset version on the executor's background
workers, versioned publication and hot reload behind the two store traits of
`lactose-asset-api`, the pack format RICOTTA writes, and the region baseline as an asset.
`app` builds one store per process and hands it on as `dyn` resources; nothing else names
this crate but the cooker, for the pack writer, and from milestone 3 `persist`, for the
baseline.

| | |
|---|---|
| Tier | backend; it names foundation crates only (`asset-api`, `bundle`, `core`, `io`, `task`) |
| Determinism boundary | outside. A boundary world reaches it only as `dyn PublishedAssets` and through the `PinnedTable` pinned from it (architecture section 8.2); no boundary crate may depend on it |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: implemented.** Every public signature is final, and the crate does what this
file says, proved by the tests under "Proof for milestone 1". Every sentence under "The
pack format" and "Behaviour the signatures cannot express" is one a dependent crate may
rely on. Architecture sections 3, 4, 5.1, 8.2, 9.7, 14, 15.2, 18, 19, 20, 21 and 22 are
the design; where this file and the architecture disagree, the architecture wins and this
file is wrong. Decision D136 records the choices those sections left open.
`crates/asset-api/README.md` (the two traits, versions, handles, the pinned table, the
conformance suite), `crates/io/README.md` (requests, ranges, the decode, the atomic
replace), `crates/task/README.md` (tasks, `block_on`, shutdown), `crates/bundle/README.md`
(the baseline) and `crates/core/README.md` (errors, `AllocTag`) are the contracts this
crate builds on and never restates.

**Residency (D173).** `Store` is a `lactose_asset_api::AssetResidency` and has
`Store::retire`; "Residency" below states what they add, and the table at its end names
the tests that prove it.

Amending a signature is allowed in the change that needs it. Say so in the change
description and list what changed, because `app`, the cooker and `persist` are written
against this surface. `tests/sketch.rs` is a compile-only sketch of what each of them
writes: a change that breaks it is a signature change to list.

## Surface

| Item | Purpose |
|---|---|
| `Store` | The store handle: `Clone`, one store per process; `Store::new(executor, io, loaders)`; `mount(path)` for a cooked pack; `settled()` for the one wait; it is a `lactose_asset_api::AssetCatalog` and so a `PublishedAssets`, and a clone coerces to `Arc<dyn AssetCatalog>` and from there to `Arc<dyn PublishedAssets>`. It is an `AssetResidency` too (D173), a clone coerces to `Arc<dyn AssetResidency>` and that to the other two, and `retire(path)` takes the packs mounted from a path out of the mount order |
| `pack_set(io, directory)` | The cooked pack set of a fresh process, in the order to mount it ("Mounting"): a `PackSet` resolving to the packs' paths or to `Io::read_dir`'s failure |
| `Mount`, `Settled`, `PackSet` | The three futures: `Send + Unpin + 'static`, lazy, cancelled by drop. `Mount` resolves to `lactose_core::Result<()>`, `Settled` to `()`, `PackSet` to `lactose_core::Result<Vec<PathBuf>>` |
| `PackBuilder`, `Storage` | The pack writer, for the cooker and for tests: `add(id, &cooked, storage)` returns the version it recorded, `finish()` returns the pack's bytes; `Storage::Raw` or `Storage::Zstd { level }` per payload |
| `PACK_FORMAT_VERSION` | 1: the pack format this build writes and mounts |
| `RegionBaseline`, `RegionBaselineLoader` | A region's cooked baseline as an asset kind, named by its content hash: `name(content_hash)` and `id(content_hash)`, `cook(&baseline)` for the cooker, `lookup(catalog, content_hash)` for `app` and `persist`, `baseline()` for the shared `Arc<Baseline>`; and its loader, which every store registers itself |
| `LOG_TARGET` | `"silo"`: the `tracing` target of everything this crate emits |

Hidden and changeable: the index decode a mount runs and the entry it yields
(`pack::Entry`), everything inside `Store` (the packs, the loads, the published versions,
the lock), and what `Mount` and `Settled` hold.

## What each consumer needs, and where this surface gives it

| Consumer | Needs | Where |
|---|---|---|
| `app`, building a runtime | One store over the cooked packs, built from the executor and the pool it already has and from every kind's loader; packs mounted in an order it controls, one after another or at once, and which packs a cooked directory holds, in that order; the store dropped before the pool and the executor stop, with no shutdown of its own to call | `Store::new`, `Store::mount` (the place is the call's), `pack_set` ("Mounting": every member mounted, or the start-up fails), "Settling, cancellation and shutdown" |
| `app`, wiring resources (architecture section 4) | The catalogue for everything outside the boundary and the exact-version view for a boundary world, from the one store | `Arc::new(store.clone())` as `Arc<dyn AssetCatalog>`, upcast to `Arc<dyn PublishedAssets>`; pinned in `lib.rs` |
| `app` at milestone 1 | Nothing: `app` keeps its `Cooked` stand-in (D131). A binary that wants cooked packs behind it, for the edit-to-playing measurement, bridges the three calls over a store it loaded before the first step | `tests/sketch.rs` section 2: `mount`, `request_newest`, `settled`, then `RegionBaseline::lookup`, `resolve`, `PinnedTable::pin`, each answering at once |
| `app` at milestone 3, the store's driver | For each `RegionRequest::Load`: the baseline by content hash; the region's set requested; one consistent table once the set is published; the table pinned; all without blocking a frame and without resolving every region every frame; a later table when a pack was mounted; a failure as a value for `TickInput::failures` | `RegionBaseline::lookup`, `request_newest`, `generation`, `resolve`, `PinnedTable::pin`; "Publication" and "Hot reload" below; `tests/sketch.rs` section 3. The driver's side of it: it requests a set once, and retries a failure on a decision, never every frame, because a request that fails again moves the generation and would make it resolve every region every frame ("Publication") |
| A boundary world (architecture section 8.2) | Exact versions only; reads that touch no store, no lock and no atomic | `dyn PublishedAssets`; `PinnedTable`, which owns its assets and outlives the store |
| Code outside the boundary (the renderer and presentation, milestone 2) | The newest version of an asset by typed reference; to see a reload by asking again, and to know when asking again can matter | `dyn AssetCatalog::newest_typed`, `generation` |
| `app` at milestone 3, with residency (D173) | The same, and: a region's set kept resident at a priority that follows its anchor, and let go when the region unloads; the set's table already pinned, so that no unloading comes between resolving and pinning; the assets as one slice for the renderer; the steps made off a frame that has a deadline; a budget's refusal as a value and a counter | `AssetResidency::hold`, `pinned`, `release`, `set_budgets`, `stats`; `PinnedTable::handles`; `tests/sketch.rs` section 3, which replaces the row above's calls with these and shows the steps made from a `Background` task. "Residency" below |
| The watch loop (milestone 5) | A replaced pack out of the mount order, its descriptor closed and its index freed; superseded versions out of memory | `Store::retire`; a hold keeps the current version only; `AssetResidency::unload` for a version a request claimed. `tests/sketch.rs` section 7. The call that replaces a set of packs in one step is the watch's |
| A client or a replay (milestone 4) | A table it was given, loaded by exact version, whichever pack holds each version, however many newer packs are mounted | `request(id, version)` finds the version in any mounted pack; `PinnedTable::pin` |
| RICOTTA (`tools/cook`), the milestone 1 skeleton | A writer for the file the store mounts, so that the cooker states no frame rule and no index layout; the version each asset was recorded under; a repeated ID reported; the baseline's name, ID and bytes, the name for its collision report over every name it publishes; a way for its output to reach a running store | `PackBuilder`, `Storage`, `RegionBaseline::name` and `RegionBaseline::cook`; the bytes written whole with `Io::replace`; "The pack format" and "Mounting" below. The cooker is a leaf crate and may name this one |
| The dev loop (architecture section 18) | A newly cooked pack visible in a running store without a restart and without the caller listing what changed; a restart that reads no payload it does not need | `Store::mount`: the store reloads what it follows, and a mount reads a pack's tail only |
| `persist` at milestone 3 | The baseline a region's records were made against, by the hash the records carry, from the store it is handed | `RegionBaseline::lookup(catalog, records.baseline_hash)`; `RegionBaselineLoader` for its tests over the reference store |
| Tests and tools | A wait that ends when what was asked for is in, with no polling loop; the conformance suite | `Store::settled`; `tests/conformance.rs` |
| Profiling (architecture section 3) | Spans a profiler joins to `io`'s | "Tracing" below |

**What milestone 1 delivers, and what `Cooked` still covers.** Milestone 1 delivers the
store behind the two traits with the conformance suite passing, the pack format and its
writer, mounting and the hot reload it starts, the wait, the region-baseline kind, and
the tests of "Proof for milestone 1". Nothing in `app` names this crate at milestone 1:
`lactose_app::Cooked` keeps covering all three of its calls (a baseline by content hash,
a region's table, the pinning of a table) for `load`, `build_server`, `build_client`,
`Headless::start` and the client's fold, over whatever the binary puts behind it. That
may be this store, loaded before the first step, since a binary is a leaf crate; it need
not be. At milestone 3 `app` drops `Cooked` for the driver of `tests/sketch.rs`
section 3, which is when a load can arrive during a run, a table can change under a
loaded region, and the lifecycle's `Load`, `Cancel` and `Release` meet the store.

## The pack format

A pack is one immutable file: a payload area, an index, a 24-byte trailer. Every integer
is little-endian. `lactose-bundle` fixes baselines and overlays and no pack; this format
is this crate's (D136), written by `PackBuilder` alone and read by `Store::mount` alone.

| Part | Length | Contents |
|---|---|---|
| payload area | the rest | From offset 0 to the index: the stored bytes of the entries, each at the range its entry names |
| index | N | `u32` entry count, then the entries, strictly ascending by asset ID |
| entry | 57 + 8 per dependency | `u64` asset ID; `u64` version; `u64` asset kind; `u32` cooked format version; `u32` dependency count; each dependency as a `u64`, strictly ascending; `u8` storage, 0 for raw and 1 for zstd; `u64` offset; `u64` stored length; `u64` decoded length |
| trailer | 24 | `u64` N, the index's length; `u64` xxh64, seed zero, of the N index bytes; the magic `LPAK`; `u16` format version, 1; `u16` zero |

- A pack holds at most one version of an asset. The ID, version, kind, cooked format
  version and dependencies of an entry are the asset's `AssetId`, `AssetVersion` and
  `CookedHeader` (`crates/asset-api/README.md`): the index is where a store learns an
  asset's kind and dependencies before it reads a byte of it.
- The last eight bytes (the magic, the version, the zero) are the same in every format
  version, and a mount checks the magic and the version before anything else: a file
  without the magic is `InvalidData`, a pack of another version is `VersionMismatch`,
  whatever else it holds.
- A mount then requires, and refuses the whole pack with `InvalidData` otherwise: the
  file is at least 24 bytes; the reserved `u16` is zero; N is at most the file's length
  less 24, the index being the N bytes before the trailer and the payload area
  everything before it; the index hashes to the trailer's hash; the index is exactly its
  count and that many entries, with no byte left over, every count checked against the
  bytes that remain before anything is allocated or looped over; asset IDs are non-zero
  and strictly ascending; versions are non-zero; an entry's dependencies are non-zero and
  strictly ascending; the storage code is 0 or 1; `offset + stored length` does not
  overflow and ends inside the payload area; both lengths are at most
  `lactose_io::MAX_READ_BYTES`; a raw entry's decoded length equals its stored length; a
  zstd entry's stored length is at least one.
- A mount does not read, decode or check a payload, does not require the ranges to be
  disjoint or to cover the payload area (a later writer may share or pad), and does not
  check that an entry's content hashes to its version. A zstd range is checked to be one
  frame of its decoded length by `io` when it is read, and content against its version
  by `ErasedLoader::load` when it is loaded. The index's hash detects damage to the
  index; a version detects damage to its payload. Neither is a signature. The format
  forbids no dependency either: an asset that declares itself, or a cycle across packs,
  is a failed load ("Requests and loads"), not a malformed pack.
- An index is read with one request, so one longer than `MAX_READ_BYTES` (1 GiB) is
  `ResourceExhausted`. N is checked against the file first, from the trailer and the
  file's size, before any read of the index: an N past the file is `InvalidData` whatever
  its size, also above 1 GiB, and only an N that lies within the file and is longer than
  `MAX_READ_BYTES` is `ResourceExhausted`. Decoding an index allocates at most four
  times its length on a 64-bit host, so a well-formed index of the largest length costs
  a mount about 5 GiB: a pack is a trusted local file, not a message. An index entry is
  57 bytes and eight more per dependency: a pack of 100,000 assets without dependencies
  has an index of 5.7 MB.
- `PackBuilder::add` refuses `AssetId::NONE` and an ID already added with another
  version (`InvalidData`: two names that hash to one ID surface here, for the cooker's
  collision check to report), and content longer than `MAX_READ_BYTES`
  (`ResourceExhausted`); an ID added again with content of the same version adds nothing
  and returns the version, since equal content under one ID is one asset, as two regions
  with equal baselines are.
- What `PackBuilder` writes is a pack every mount accepts: payloads back to back from
  offset 0 in the order they were added, with no padding and no shared bytes; entries
  sorted by ID; under `Storage::Zstd`, exactly one zstd frame that carries its content
  size and whose window is at most 2^27 bytes (the three things `crates/io/README.md`
  requires of a stored range), kept only if it is shorter than the cooked bytes and
  stored raw otherwise, so an empty asset is always raw. The index records what was
  stored: no reader names a level.
- A pack's bytes are not an identity. A version hashes an asset's header and its decoded
  bytes (`CookedHeader::version_of`), so the same asset stored raw in one pack and
  compressed in another is one version, and nothing hashes a pack file.
- A pack is immutable once written: the cooker writes it whole with `Io::replace` and
  nothing appends to it. A file a store has mounted must not be written in place.
  Replacing it by rename is safe ("Mounting" below).

## Behaviour the signatures cannot express

### Words

- A pack is **mounted** from the moment its `Mount` resolves `Ok` until it is retired
  (`Store::retire`) or the last handle to the store is dropped. Each mount has a **place** in the store's mount order.
- The **named** version of an asset is the version in the mounted pack with the latest
  place among the mounted packs that hold the asset. This is what
  `crates/asset-api/README.md` calls the version the store's pack index names: SILO's
  index is its mounted packs taken together.
- A **load** is of one `(AssetId, AssetVersion)`; at most one load of a pair is wanted at
  a time, though a cancelled one's read or loader's call may still run beside the next
  (Residency, "The step and its effects"). It is **accepted** inside the call that starts
  it and **ends** exactly once: published, failed (a budget's refusal among the failures)
  or cancelled. It fails **for a dependency** when a declared dependency of it failed, and
  **for itself** otherwise: no pack holds it, a budget refused it, or its read, its version
  check or its loader's call failed.
- A failure of a load for itself is **of the version** when the same content would fail
  the same way from any pack: a cooked format the loader does not read
  (`VersionMismatch`), and any failure `ErasedLoader::load_checked` returned, which is
  the loader refusing intact bytes, whatever kind it gave. It is **of the source** when
  another pack that holds the version might load it: every failure of the read (`Io`;
  `ResourceExhausted`; `InvalidData` for a range past the file or a stored range that is
  not one frame of the stated length; `Cancelled`), and the version check's `InvalidData`
  when the bytes do not hash to the version, which the store finds before the loader's
  call. `NotFound` is neither: no mounted pack holds the version; nor is a budget's
  refusal (`ResourceExhausted`, at acceptance or later: "Residency", *The window and the
  pool*), which a request retries and a mount does not.
- A version is **published** when its load ends well. A published version never changes
  and is never replaced. It is **unloaded** when nothing keeps it ("Residency"), and is
  from then on not published.
- The **current** version of an asset is the one `newest` answers with. A version
  becomes current when it is published while named, or when `request_newest` or a mount
  finds the named version already published. A current version is replaced by another,
  or withdrawn when it is unloaded.
- An asset is **followed by a request** once its newest version has been asked for by
  `request_newest`, or as a declared dependency of a load a request accepted or claimed,
  and stays so until the last handle to the store is dropped. It is **followed by a
  hold** while a live hold on a set names it or reaches it as a dependency, and an asset
  a hold alone follows stops being followed at the release. A hold on a table
  (`hold_table`) follows nothing, neither the assets its table names nor what their
  versions declare. It is **followed** if either is so.
- The **newest failure** of an asset is what `newest` answers with while the asset has no
  current version; "Lookups" below says when it is recorded.

### Building the store

- `Store::new(executor, io, loaders)` indexes the loaders by `AssetKind`, adds
  `RegionBaselineLoader`, and keeps the two handles. It spawns nothing, opens nothing and
  reads nothing. Two loaders of one kind are `InvalidData`, the message naming the kind:
  this is where kind names are collision-checked (`crates/asset-api/README.md`). The set
  of loaders is fixed for the store's life.

### Mounting

- `Store::mount(path)` opens the file with `Io::open`, reads its 24-byte trailer and
  then its index, each with one `File::read_at`, decodes and checks the index ("The pack
  format"), and mounts the pack. It costs one open and two reads, whatever the pack
  holds: its cost follows the index's length and never the payloads'. A file shorter
  than a trailer is refused after the open, with no read. The decoded index is allocated
  under `AllocTag::Asset` and kept while the pack is mounted.
- Each call of `Store::mount` takes the next place in the mount order when it is called,
  not when its future is polled or resolves (calls made at once from several threads
  take theirs in the order the store's lock grants them); the pack holds that place from
  the moment the future resolves `Ok`. A mount that fails, or whose future is dropped,
  leaves its place empty for good. So packs mounted by the same calls in the same order
  name the same versions once every mount has resolved, whatever order they resolved in,
  and a caller may await mounts one after another or spawn them all. While some are
  still in flight, the named versions are those of the packs mounted so far.
- A mount is atomic with respect to every other method: no call sees part of a pack.
  When it resolves, in one step: every version in the pack becomes requestable by exact
  version; the named versions change as the definition says; and the store does what
  `request_newest` does, at `LoadPriority::default()`, for
  1. every followed asset whose named version the mount changed, an asset it named for
     the first time included, unless that version is current or loading;
  2. every followed asset whose named version last failed for itself with a failure of
     the source, when the mounted pack holds that version and is now the pack the
     version is read from (the latest place that holds it); and
  3. every followed asset whose named version last failed for a dependency that this
     mount asks for again under any of the three, or renamed to a version that is
     loading, and is not loading itself.

  The loads this accepts are accepted before the future resolves. Nothing else is asked
  for. A load in flight whose version the mount gives a new source (the version rule 2
  would ask for, were it not loading) is not asked for again: if its own steps 3 and 4
  then fail with a failure of the source, it reads again from the pack the version is
  now read from, as the same load, instead of ending, when that pack's entry has the
  same header (kind and dependency list) and the budgets have room for what it reads
  ("Residency", *The window and the pool*); when the header differs (damage to the first
  pack's index that the version's hash caught), the load ends failed and the store at
  once renews it, whatever asked for it: a load of the newer entry, with its own kind
  and dependencies ("Requests and loads", step 5). Between the two, as for any retried
  failure, the failure is the version's answer (the generation moves) and its
  dependants stay `Pending`, as does a hold whose own load the ended one was
  ("Residency", *A renewal and a hold*); the dependencies the old header asked for stay
  asked for, which changes no answer. A followed asset the mount did not rename, whose named version
  failed with a failure of the version, is left as it is, since the same content would fail the same
  way; so is one whose failure was of the source when the mount brings no new source
  for that version. A pack mounted over a damaged or unreadable one, holding the same
  versions, therefore repairs what the damage had failed, and the dependants with it,
  as a fresh process that mounted both would have loaded them from the later pack.
- Renaming changes no answer of `get`, `newest` or `resolve`. A mount changes an answer,
  and moves the generation, only through what those requests do: at the mount itself
  where one finds the newly named version already published, which becomes current, or
  accepts a load that ends inside the request (a kind without a loader and with no
  dependency to wait for); otherwise when the loads it accepted end.
- Mounting the same path again mounts the file that is at the path then, as another
  pack with a later place. A mounted pack keeps reading the file it opened: one replaced
  by rename (`Io::replace`) while mounted keeps serving its old content, as
  `crates/io/README.md` states for an open `File`, on Unix and on Windows. A file
  truncated or overwritten in place under a mount makes its loads fail as values
  (`InvalidData` from the read or from the version check); it is never undefined.
- A failed mount mounts nothing and changes nothing. The kinds:

  | Kind | When |
  |---|---|
  | `NotFound` | No file at `path` |
  | `InvalidData` | The file is not a well-formed pack by any rule of "The pack format"; the file's size changed under the reads |
  | `VersionMismatch` | A pack of a format version other than `PACK_FORMAT_VERSION` |
  | `ResourceExhausted` | An index that lies within the file and is longer than `MAX_READ_BYTES`; a buffer the allocator refuses |
  | `Io` | Anything else the open or a read reports: permissions, a directory at `path` |
  | `Cancelled` | The pool has stopped |

- A mounted pack stays until `Store::retire` names its path ("Retiring a pack") or the last
  handle to the store is dropped. It holds one descriptor and its decoded index until then,
  because an exact-version request may name any version any mounted pack holds.
- **The cooked pack set** of a fresh process in a cooked directory is every regular file
  directly in it whose name ends in `.pack`, mounted in ascending byte order of the
  names: `Io::read_dir`'s order, `OsStr`'s, the names' bytes on Unix and their WTF-8
  bytes on Windows, which agree for every name that is valid Unicode. `pack_set(io,
  directory)` lists it in that order (D147). A later name takes a later place, so where
  two packs hold one asset the store names the version of the pack whose name sorts last;
  a team orders packs by naming them (`00-base.pack`, `10-dlc.pack`, `90-patch.pack`), and
  a re-cook that replaces its pack at the same path keeps its name's rank. Subdirectories,
  symbolic links, other files and the temporaries of a replace in flight
  (`<name>.<hex>.tmp`) are not in the set. The store's own contract is unchanged: it
  mounts what it is given, in the order of the calls, and nothing in the format depends
  on the rule.
- A fresh process mounts every member of its set or does not run. A failed mount leaves
  its place empty for good, so a process that went on without one member would name
  versions the cook did not mean it to. The caller enforces this: it reports the pack
  whose mount failed, with the error, and stops; the store cannot, since it is not told
  which mounts make a set.
- On Windows the blocking backend of `io` runs the reads on one `File` one at a time, so
  loads from one pack are read one at a time there, whatever the pool's size
  (`crates/io/README.md`; `docs/verification.md` has the row).

### Requests and loads

- `request` and `request_newest` never block, read nothing and run no loader. They take
  the store's lock, decide, register every load they accept and release the lock; only
  then do they spawn one task per load the window admitted ("Residency"), with
  `Executor::spawn(WorkerClass::Background, ..)`, and store its `Task`, all before they
  return. The spawn is outside the lock because a load's future can be dropped inside
  `spawn`, on the calling thread, when the executor has shut down or is shutting down,
  and the guard that then records the load as `Cancelled` takes the lock. The same
  holds for the loads a mount accepts. They may be called from any thread, a worker
  included.
- `AssetId::NONE` names no asset and no pack can hold it: a request for it does nothing
  (nothing is followed, recorded or logged, and the generation does not move), and `get`
  and `newest` of it are `Failed` with `{ id: NONE, version: None, kind: NotFound }`,
  the failure `asset-api`'s typed lookups give an empty reference.
- `request(id, version, priority)` places its claim on `(id, version)`, or raises it to
  `priority`, which can move a waiting load ahead in the order ("Residency"). If
  `(id, version)` is published or loading, nothing else happens. Otherwise a load of it is accepted, from the mounted
  pack with the latest place that holds exactly that version; no other pack is tried,
  also not after a failure. If no mounted pack holds it, the load ends inside the call,
  failed with `NotFound`. A recorded failure of `(id, version)` is retried this way. An
  exact request does not make the asset followed. The named version of an asset is kept in a
  map of its own, so a newest request, every look at a dependency, and an exact request for
  the named version cost one map search. Finding the pack of another version costs one binary
  search of each mounted pack's index, latest place first. The end of a load that failed for
  its source looks for a newer one in the same way (step 5).
- `request_newest(id, priority)` makes `id` followed, then: if no mounted pack holds
  `id`, the load ends inside the call, failed with `NotFound` and no version, and
  `{ id, version: None, kind: NotFound }` becomes the asset's newest failure (every time
  it is called so); if the named version is published, that version becomes current if
  it is not; if the named version is loading, nothing happens; otherwise a load of the
  named version is accepted, a recorded failure of it retried.
- An accepted load whose pack entry was found goes through these steps; the last two say
  which failure it reports.
  1. **The dependencies.** Inside the accepting call, every declared dependency becomes
     followed, and each that was not followed before or has no current version is asked
     for as by `request_newest` at the load's priority, so the loads this accepts are
     accepted in the same call, transitively. A dependency that was followed already and
     has a current version is not asked for again: it is satisfied by that version,
     whatever became of the load of a newer one.
  2. **The loader and the budgets.** If no loader is registered for the entry's kind,
     nothing is read, steps 3 and 4 are skipped, and the load is published from the
     entry as an index-only handle once its dependencies have ended well; it is never in
     the window and charges nothing. Otherwise the load is charged its entry's decoded
     length: if the memory budget refuses that, or the length passes the whole window,
     it ends inside the accepting call, failed with `ResourceExhausted`. Otherwise it
     waits for the window, and its task is spawned in the step the window admits it.
  3. **The read.** On the task: `File::read_encoded_at` for a zstd entry, with the
     entry's decoded length, or `File::read_at` for a raw one, on the pack's `File`. The
     decode runs in the task's own polls in `io`'s 0.5 ms slices. The read does not wait
     for the dependencies.
  4. **The version check and the loader's call.** The task awaits
     `lactose_task::yield_now()` once, feeds the content to a
     `lactose_asset_api::VersionCheck` in pieces of 256 KiB with a `yield_now()` between
     two, and, if it hashes to the version, calls `ErasedLoader::load_checked` once with
     the entry's header, which checks that the cooked format is the loader's and decodes.
     Content that does not hash to its version fails `InvalidData` with no loader's call.
     The read's buffer is dropped when the call returns.
  5. **The end.** The load ends when steps 3 and 4, unless skipped, have ended and every
     declared dependency has a current version or has failed. A dependency has failed,
     for this purpose, when it has no current version and no load of its named version
     is in flight: its `newest` is then `Failed`, and its kind is that failure's. The
     load then fails with the first of: the kind of its first failed dependency in
     ascending `AssetId` order (it failed for that dependency); the read's failure; the
     version check's; what `ErasedLoader::load_checked` returned (in these three it
     failed for itself). Otherwise it is published. A load that would
     fail for itself with a failure of the source, when a mount since its steps 3 and 4
     began has made another pack the one its version is read from, does not end if that
     pack's entry has the same header: it runs steps 3 and 4 again from that pack, the
     same load, still waited for by every `Settled` that waited for it, unless a budget
     refuses it there ("Residency", *The window and the pool*). If the header
     differs, it ends failed and is renewed in the same step, whatever asked for it: a
     new load of the newer entry, at the ended load's priority, takes the ended load's
     place, so every `Settled` that waited for the one waits for the other, and what
     waited for the version waits for the new load. A hold whose own the ended load was
     has the new load as its own ("Residency", *A renewal and a hold*).
  6. **Cycles.** A set of loads in which each waits for each other, directly or through
     loads of the set, is a cycle; a load whose asset declares itself, and so waits for
     itself, is a cycle of one. Its members can never be published, and none of them
     ends by step 5. They are decided together, in one step, once steps 3 and 4 of every
     member have ended and every dependency of a member outside the cycle has a current
     version or has failed. Each member then fails for its first failed dependency in
     ascending `AssetId` order, the other members counting as failed: with that
     dependency's kind if it is outside the cycle; with the kind decided for it if it is
     a member; and with `InvalidData` where following first failed dependencies from
     member to member comes back round. So a member whose lowest failed dependency is a
     missing asset outside the cycle is `NotFound`, a member whose lowest is that member
     is `NotFound` through it, and members that each wait first for another of the cycle
     are `InvalidData`.
- For an index that does not change while a load is in flight, which failure the load
  reports is therefore the same whichever task finished first and whatever the order of
  the requests: a load waits for every dependency to end before it reports, and a cycle
  is decided as a whole. It is the order `asset-api` states and its conformance suite
  pins for every store (`failures_follow_dependencies_in_id_order`): a failing dependency
  before anything of the load's own, the lowest ID first.
- A mount that resolves while a load is in flight is the exception, because it changes
  what the load waits for. A declares [B], B's named version is one its loader refuses,
  and a pack that renames B to a good version is mounted while B's load is in flight. If
  B's load ends first, A finds B failed and fails with its kind, and the mount's rule 3
  then asks for A again; if the mount resolves first, B's named version is the good one,
  in flight, so A waits for it and is published with no failure recorded. Both orders
  end with A published; only one of them records, and so journals, a failure of A.
- Which loads a store starts beyond the ones a request names is the store's own
  (`crates/asset-api/README.md`, "What the store decides"). This store asks for all of a
  load's dependencies when it accepts the load, so that they load side by side with it
  and with each other; the reference store stops at the first failing one. A dependency
  with a higher ID than a failing one is therefore loaded, or recorded as failed, here
  and left untouched there.
- Dependency chains and cycles are as long as a cook makes them, so every walk over
  dependencies is a loop over a work list and never a recursion per link: accepting a
  load's dependencies (step 1), finding and deciding a cycle (step 6), a mount's rule 3,
  and `resolve`. A chain of 100,000 links is accepted in one call on a worker's stack.
- An exact request asks for its dependencies as any load does (step 1): by newest
  version, as the trait states, never by a version from the caller's table. A client
  that requests every entry of a table by exact version, with the server's packs
  mounted, loads each version once.
- The hash runs in pieces, each inside architecture section 5.1's 0.5 ms slice on the
  machines measured (`docs/verification.md`, row 136). The loader's call is one
  synchronous call with no yield inside, the region baseline's decode included (D173): a
  load holds its worker for as long as that call takes, which for a large asset is longer
  than the slice.
- `LoadPriority` orders the loads that wait for the window: the highest priority first,
  then the earliest accepted. A load's priority is the highest among what wants it
  ("Residency"), its dependants' included; the priority it was accepted at is recorded on
  its span. `io`'s queue stays first in, first out: a load's read is submitted only once
  the window admits it.
- Every load task runs under `AllocTag::Asset`, whatever tag the requesting thread held:
  what a loader allocates, the asset included, is charged to `Asset`. The read's buffers
  are `Io`'s, as `crates/io/README.md` states.
- A loader that panics aborts the process, as any task does. A loader returns
  `InvalidData` for bytes it cannot decode (`crates/asset-api/README.md`).

### Publication, current versions and the generation

- Publishing a version is one step under the store's lock: the version becomes `Ready`
  for `get`; it becomes its asset's current version if the index names it at that
  moment, whoever asked for the load and whether or not the asset is followed; the
  generation moves. A version published while the index names another is published for
  `get` alone.
- A failed load of the named version leaves the current version in place: `newest` and
  `resolve` keep answering with it.
- `generation()` moves, by at least one and in the same step as the change, when a
  version is published, when an already published version becomes current, and when a
  failure is recorded. A retry that fails again records its failure again, and so does a
  repeated `request_newest` of an asset no mounted pack holds. It never moves otherwise:
  not for a lookup, not for the accepting of a load, not for a request that does
  nothing, not for a mount's renaming.
- **While the generation is unchanged, `get`, `newest` and `resolve` answer as they
  did.** Accepting a load, a load in flight and a mount's renaming change no answer; an
  answer changes only when a load ends (inside the request, for one that ends there) or
  a published version becomes current, and the generation moves in the same step. In
  particular a recorded failure stays the answer while its retry is in flight and
  is replaced by the retry's outcome, and the newest failure of an asset stays the answer
  after a mount named a new version for it, until the load of that version ends. So a
  caller acts, waits for the generation to move, and looks again; it need not look
  before. This is `asset-api`'s contract as D136 amended it, and its conformance suite
  holds every store to it (`answers_change_only_with_the_generation`). Before, the trait
  read as if a retry or a renaming turned `Failed` into `Pending`, which no store whose
  loads take time can do and keep the generation's promise.
- A lookup never sees a change the generation does not show yet, nor the reverse: the
  generation is a field of the one published value every lookup reads ("Residency",
  "Lookups off the store's lock"), and a step that changes an answer moves it in the
  value it publishes. A caller that reads the same generation twice has missed nothing between
  the two reads.
- Every end of a retry moves the generation, so the protocol above cannot hang. For the
  same reason a caller retries a failure on a decision (a pack was mounted by hand, a
  player asked), never on every move of the generation: a retry that fails again moves
  it again.

### Hot reload

- Hot reload is the mount rule above and nothing else: when a mount resolves, the store
  asks again, as `request_newest` does, for the followed assets the mount renamed, for
  those whose failure was of the source and to which the mount brings a new source, and
  for the followed assets that had failed for one of either, transitively. That covers
  a new version of a loaded asset, a fixed version of one that failed, an intact copy of
  one whose pack was damaged or unreadable, an asset no pack held when it was first
  asked for, and the dependants any of these had failed: the pack that repairs a
  dependency repairs its dependants at its mount.
- A mount retries nothing it could not have repaired. A followed asset whose named
  version failed with a failure of the version and which the mount does not rename (a
  loader refusing intact bytes, a cooked format the loader no longer reads, a kind
  without a loader) is not read again; neither is one whose failure was of the source
  when the mount does not hold that version; neither is one that failed for a dependency
  the mount does not ask for. A caller's `request_newest` retries any of them, at any
  time.
- The store reloads what it follows and nothing else: an asset loaded only by exact
  version is never reloaded, and nothing is loaded that was not asked for by name, by
  exact version or as a dependency of such a load.
- A reload publishes like any load. A holder of an `AssetHandle` or a `PinnedTable`
  never sees it: a handle is one immutable version. Code outside the boundary sees it by
  asking `newest` again; a region sees it when its driver resolves again, pins the new
  table and enters it through `TickInput::assets`, which is where it is tick-stamped and
  journaled (architecture sections 8.2 and 9.3). The store stamps and journals nothing.
- A load in flight when a mount renames its asset runs to its end and is published for
  `get`; it does not become current, since the index no longer names it, and the load of
  the newly named version decides the asset's current version.
- At milestone 1 someone calls `mount`: the dev loop, a test, a tool. The store reads no
  directory and watches nothing ("Not in this crate yet").

### Lookups

- `get`, `newest`, `resolve` and `generation` never start a load and never block on IO,
  a decode or a loader. They are for code between runs, IO completion and presentation;
  per-entity code inside the boundary reads through a `PinnedTable`, which takes no lock
  and touches no atomic (architecture section 3, "No locks on the hot path").
- Nothing runs under the store's lock but the store's own map work: no loader, `io`,
  executor call, waker (wake or drop), task or future drop, asset drop, or tracing
  subscriber callback. Each method and each load's end is one step under the lock; what
  a step lets go of, the wakers it wakes, the tasks it spawns or drops and what it tells
  the subscriber are carried out after the lock is released, in that order: the
  subscriber, the wakes, the drops, the tasks. A lookup waits for no step: it reads the
  value the last step published, off the store's lock ("Residency", "Lookups off the
  store's lock"). A step's length follows the loads it accepts or ends: a request that
  accepts a chain of 100,000 links, or the end of a load that 100,000 waited for, is one
  step of that length (`docs/verification.md` has the measurement). For the cycle
  searches of step 6, a load found to wait for one whose steps 3 and 4 still run keeps
  that finding until those steps end or a mount renames something, so that the links of
  a chain ending one by one are not each walked to its end again.
- `get(id, version)`: `Ready` if the version is published; else `Failed` with the
  failure recorded when the last load of it ended, if one ended in failure; else
  `Pending`.
- `newest(id)`: `Ready` with the current version if the asset has one; else `Failed`
  with the asset's newest failure if one is recorded; else `Pending`. A newest failure
  is recorded, replacing the one before, when a load ends in failure while the index
  names its version (the load's failure), whoever asked for the load and whether or not
  the asset is followed, and when `request_newest`, by name or for a dependency, finds
  no mounted pack holding the asset (`{ id, version: None, kind: NotFound }`). The end
  of a load of a version the index does not name then is an answer for `get` alone.
- What an exact request can do to `newest` is therefore only what the end of its load
  does. An asset that is not followed is not reloaded, so its `newest` may stand at a
  version, or a failure, of a version the index named earlier, until `request_newest`
  asks.
- `resolve(set)` reads one published value, so its table is consistent. The set reaches
  its members and every dependency that the current version of an asset it reaches
  declares, and lacks what it reaches that has no current version. It answers for what
  the set lacks, members first: `Failed` with the failure of the lowest `AssetId` among
  the members whose `newest` is `Failed`; else `Pending` if the set lacks a member; else,
  if it lacks a dependency, `Failed` with the failure of the lowest `AssetId` among the
  lacked dependencies whose `newest` is `Failed`, and `Pending` if there is none; else
  `Ready` with the current version of everything the set reaches. A lacked dependency is
  rare: a version published had a current version of each dependency, but one of them can
  since have been unloaded and the version made current again by a `request_newest`, a
  hold, a mount or a retirement, which asks for that dependency again.
- A table `resolve` returned pins while something keeps each of its versions:
  `PinnedTable::pin` over the same store is `Ready` for it until one is unloaded.
  `AssetResidency::pinned` of a live hold is the pin no unloading takes away: every
  version it reaches is kept while the hold is live. It is `Pending` or `Failed` again,
  never a table without a dependency, from a step that makes a version it reaches current
  again while a dependency that version declares has no current version, until that one is
  current again. `pinned(hold)` is `Pending` where `resolve` of the hold's set then `pin`
  would answer `Failed` and a load of the hold's own is in flight for an asset the set
  lacks, and otherwise what they answer, both read from the one published value, which
  holds each live hold's set with its own loads.
- A version stays available through `get` while something keeps it ("Residency").
  Handles and pinned tables own their assets and outlive its unloading and the store.

### Failures

- A failed load is an `AssetFailure { id, version, kind }` naming the asset and the
  version that failed; a dependant that fails for a dependency names itself and carries
  the dependency's kind. The kinds:

  | Kind | When |
  |---|---|
  | `NotFound` | No mounted pack holds that version of the asset (`request`), or the asset at all (`request_newest`, `version: None`) |
  | `Unsupported` | Never for a kind with no loader, which is published from the index ("Residency"); only as the kind a loader returned or a failed dependency's |
  | `VersionMismatch` | The cooked format version in the index is not the loader's (`ErasedLoader::load`) |
  | `InvalidData` | The content does not hash to its version; the stored range is not one zstd frame of the stated length, or runs past the file (`io`); the loader refused the bytes; a dependency cycle among assets without a current version, for the members step 6 says |
  | `ResourceExhausted` | A budget refused the load at acceptance (the memory budget, or a load larger than the whole window, also when `set_budgets` narrows the window under a waiting load), or a load that would read again; a buffer the allocator refused, or zstd unable to allocate, in the read (`io`); a loader that returned it |
  | `Io` | The read failed in the operating system |
  | `Cancelled` | The pool stopped before the read ran, or the executor shut down before the load ended |
  | any other | Only as the kind a loader returned, or as the kind of a failed dependency |

- Every recorded failure is logged once at `warn`, target `silo`, with the asset, the
  version, the kind, the dependency it came from if it did, and the message of the
  underlying error, which does not travel in the `AssetFailure`.
- Nothing here panics on bytes from disk: a corrupt trailer, index, frame or payload is
  one of the values above.

### Settling, cancellation and shutdown

- `Store::settled()` resolves once every load accepted before the future's first poll
  has ended, and the task of every such load, a cancelled one's included, has made its
  last step, so a test that settles after a cancellation sees every step a late result
  of it could make (`ResidencyHarness`, in the conformance suite). It waits for no load
  accepted later, except in three cases: as a load accepted before waits for one (a
  dependency that a later mount renamed); a load that rule 2 renews onto another header,
  which takes the ended load's place, so a wait that covered the ended load covers its
  renewal; and a load accepted later that the window starts first. The window starts the
  loads it holds back by priority and then by acceptance ("Requests and loads"), so a load
  accepted before the first poll waits for every load of a higher priority accepted after
  it, and a wait that covers it resolves only once such loads stop coming. A mount in
  flight is not a load: a caller awaits its `Mount`, and the loads the mount accepts are
  accepted when it resolves.
- Every accepted load ends. One whose task the executor dropped at its shutdown, one
  spawned after that shutdown, and one whose read the stopped pool refused end failed
  with `Cancelled`, recorded like any failure. A load nothing wants any more is
  cancelled ("Residency"): it ends with nothing recorded, and its task, if it has one,
  is dropped after the step. So `settled()` always resolves, also after a shutdown, once
  no load of a higher priority is accepted ahead of the loads it waits for.
- How soon a load ends is not bounded while others are cancelled without a pause. The task
  of a cancelled load stays in the executor's `Background` queue until a worker takes it,
  outside the window, and a wanted load's task waits behind it whatever its priority. The
  wait ends once the workers have cleared what was cancelled (`docs/verification.md`, the
  row on the tasks of cancelled loads). `ResidencyStats::left_running` counts those tasks,
  each from the step that takes its load out of the window to the task's last step, so the
  step of such a task's end puts a reading in place where it changes no other answer.
- `Mount` and `Settled` submit nothing until first polled and are driven by `.await`,
  `Executor::spawn` or `Executor::block_on`. A `Mount` dropped before it resolved mounts
  nothing; the file, if it was opened, is closed. A `Settled` dropped waits for nothing.
- The last handle to the store is the last of: every `Store` clone, the `Arc<dyn ..>`
  views made from them included, and every `Mount` and `Settled` not yet resolved or
  dropped. Load tasks hold none. The last handle's drop closes the store under its lock
  and then, after the lock is released, drops every load's task: a task is dropped at
  its next suspension point, a read the pool has not started never starts, and one it
  has started finishes on the pool thread where its buffer is freed. A run of a load's
  steps 3 and 4 checks that the store is open, under the lock, at its first poll before
  it submits its read (a step that runs without a handle, a load's end that reads again
  or renews, may spawn a run after the drop), and again after its read and its
  yield, immediately before its loader's call; the step that would publish it checks
  once more. So after the last handle's drop returns, no run first polled after it
  submits a read, no load that has not passed its second check calls its loader, and
  nothing is published; a loader call already past its check may still run, and its
  result is dropped. Each mounted pack's descriptor closes when the last read on it has
  ended, as a retired pack's does.
- The drop does not wait for any of it. `Store`'s drop never blocks while the caller
  keeps an `Executor` handle of its own: when the store's handle is the executor's last,
  dropping it is the executor's shutdown, which off the executor's own workers joins
  them, a loader's call in progress included (`crates/task/README.md`).
- The store owns no thread and has no shutdown. It keeps one `Executor` handle and one
  `Io` handle for its life; `app` drops it before `Io::shutdown` and
  `Executor::shutdown`. Left alive past them it is inert: its lookups still answer, and
  its requests and mounts end in `Cancelled`.
- One request's load is cancelled by `unload` of its version, and a hold's by its
  release, when nothing else wants it ("Residency").

### The region baseline

- `RegionBaseline` is an asset kind like any other to the store: kind
  `AssetKind::from_name("region_baseline")`, cooked format 3, cooked bytes
  `Baseline::encode`'s, no declared dependencies. `RegionBaselineLoader` is
  `Baseline::decode`, and refuses declared dependencies with `InvalidData`. The cooked
  format version is `lactose-bundle`'s `BASELINE_FORMAT_VERSION`, widened, so it moves
  with the document's; a baseline in another document format is `VersionMismatch` from
  the decode either way.
- A baseline's declared name is `RegionBaseline::name(content_hash)`: `region_baseline/`
  followed by its `Baseline::content_hash` as sixteen lower-case hexadecimal digits. Its
  `AssetId` is `RegionBaseline::id(content_hash)`, `AssetId::from_name` of that name, so
  it shares the one namespace of asset names and RICOTTA's collision check covers it
  with the name the cooker gets from `name`, never one it rebuilds. Equal baselines are
  one asset with one version in every store; a re-cooked region's baseline is another
  asset, and the old one stays loadable while a mounted pack holds it.
- `RegionBaseline::lookup(catalog, content_hash)` is `newest_typed` of that ID, checked:
  an asset of another kind under the ID, or a baseline whose content hash is not
  `content_hash`, is `Failed` with `InvalidData`, the ID and the published version. It
  starts no load; the caller asks first with `request_newest(RegionBaseline::id(..), ..)`.
- A baseline declares no dependencies so that it can be read without its region's
  assets: the load of a save validates every section against its baseline, and the diff
  of an unload needs the baseline alone. At milestone 1 the region's asset set is
  `Baseline::assets`, which its driver requests by name; the assets of residents the
  baseline does not hold join it at milestone 3 (architecture section 14,
  `docs/verification.md`).
- Every store registers the loader itself; a loader of this kind among
  `Store::new`'s `loaders` is the duplicate `Store::new` refuses.
- A baseline's load is one `ErasedLoader::load` call like any other kind's, and this
  kind is the first to exceed architecture section 5.1's slice: for a region of 100,000
  rows (an 8.4 MB document) the design review measured the version hash at 3.0 ms and
  `Baseline::decode` at 4.3 ms, 7.3 ms for the one call (release, Apple M1). Nothing
  loads a baseline through the store before milestone 3; `docs/verification.md` has the
  row that decides it there.

### Residency

`impl AssetResidency for Store` and `Store::retire` are in `src/residency.rs`, each one
step or one lookup; the rules are in `src/state.rs` and what lookups read in
`src/published.rs`. `crates/asset-api/README.md` states what every store meets:
"Residency", "What a store charges", "A kind with no loader", "Lookups and steps" and "A
region's set reaching a renderer and leaving it". This section states what this store
adds, and a dependent crate may rely on every sentence of it.

**Following, with holds.** An asset is followed by a request for the store's life, as
above, and by a hold on a set for as long as the hold is live and names it or reaches it
as a dependency. A hold on a table follows nothing, neither its entries nor what they
declare, so no mount and no retirement asks for a version on its account
(`crates/asset-api/README.md`, "Residency", *What it does not follow*). The mount rule is
this store's own, which the conformance suite does not run, so the test of that sentence
is this crate's ("What holds these rules"). The mount rule of "Hot reload" asks again for
what is followed in either way; it asks at `LoadPriority::default()`, and the load it
accepts is wanted at the highest priority among the claims and holds that reach it, through
a current version's dependencies as through a load's. A load in flight when a mount or a
retirement renames its asset is, by `asset-api`'s rule, wanted only if a request claimed its
version or a live table names it: one a hold on a set alone wanted is cancelled in the step
that renames it, and the load of the newly named version is accepted in that step.

**A hold on a table.** `hold_table` copies the table before the store's lock is taken, and is
then one step, as a hold on a set is: every entry is put among what the store keeps, and
then each is asked for as `request` asks for it, with the cause `"hold"` and no claim. To
the keeping an entry of a live table is what a claimed version is, a version or a load
reached by its own name, at the hold's priority; so the step finds what it raised, and the
release what it lowered, by the entries alone ("What a step keeps"). The hold reaches no
asset, so nothing in "What a hold's set lacks" is about it. At the step's end each entry's
load in flight becomes the hold's own. A mount or a retirement that renames such a load
leaves it the hold's own, where a hold on a set gives it up for its replacement, and a
renewal hands its place on for both kinds ("A renewal and a hold"). The table is published
beside the hold's own loads, and `pinned` reads both from one value. The step's cost
follows the table, and it holds the store's lock without a yield, as every step does:
the figures are below. Finding the pack of an entry the index names costs one map search
however many packs are mounted, and of any other a search of each ("Requests and loads").

The ignored test `a_table_hold_of_a_regions_size` of `tests/measure.rs` times each call at
the largest table of two cooked scenes (`tools/scene-gen`), beside a hold on the set that
reaches the same versions: `walkers`' region at the cell (0, 0), a set of 6 that reaches 10,
and a region of `field-500k`, each of whose 144 is a block, its 64 meshes and their 64
materials, a set of 65 that reaches 129. Each figure is of the whole call, what it does
after the lock is released included, so an accepting hold's covers the spawn of every load.
The calls are made from the test's own thread, with one pack mounted, no other step under
way and the machine near idle. Medians in microseconds of 201 calls, and the longest of the
two runs' 402 (M1, release, load averages 2.74 10.23 13.94; taken when every entry's pack
was still found by the search):

| Call | `walkers`, 10 entries | a set's | `field-500k`, 129 entries | a set's |
|---|---|---|---|---|
| The hold's step, every load accepted | 13.1, longest 135 | 11.9, longest 115 | 325, longest 1,059 | 282, longest 623 |
| The hold's step, every version resident | 2.3, longest 9.9 | 2.0, longest 8.0 | 53.5, longest 106 | 36.9, longest 77.0 |
| `pinned` while they load | 0.1, longest 0.7 | 0.1, longest 0.6 | 1.6, longest 4.7 | 1.0, longest 4.3 |
| `pinned`, `Ready` | 0.4, longest 4.9 | 1.2, longest 5.7 | 3.2, longest 14.0 | 21.5, longest 45.8 |
| The release, another hold keeping all | 3.2, longest 17.3 | 3.3, longest 10.3 | 133, longest 275 | 125, longest 242 |
| The release that unloads all | 8.2, longest 22.4 | 7.5, longest 12.5 | 157, longest 398 | 154, longest 445 |

So near idle the median call at 129 entries is inside architecture section 5.1's slice of
500 microseconds, and the longest that accepts 129 loads is not, on either kind of hold.
Neither kind is bounded by the slice: on a busy machine the median passes it too, and a
worker that is preempted inside the step keeps the lock for as long as it is off its core.
For steering, a review of this step measured, on a `Background` worker of the same machine
at a load average of 7, one pack and 201 holds of 129 entries: the call 592 at the median
and 1,874 at the longest, with the lock held for 489 and 608 of it. At a load average of 24
to 33 the longest it saw the lock held was 110 milliseconds by a hold on a table and 40 by
one on a set, and over 100 by either with more packs. The number of packs lengthens the
step where an entry's version is not the named one: with 17 packs the lock was held for
1,048 at the median by a hold on a table that searched for every entry, 730 by one that
took the named entry and 658 by a hold on the set; with 65 packs 1,967, 741 and 659. Such a
call belongs on a `Background` task, as every step of a driver's does.

**The step and its effects.** A hold, a release, an `unload` and a `set_budgets` are each
one step under the store's lock, as a request is. What the step lets go of is carried out
after the lock is released and before the call returns, in the order "Lookups" gives: the
store's references to unloaded content and to the state it replaced are among the drops,
and a cancelled load's task is dropped there as the last handle's drop drops one, so a
read the pool has not started never starts and one it has started ends on the pool thread.
A task that a worker is polling at the cancellation is dropped when it next yields: until
then it may submit its read or make its loader's call, whose result it drops. A load
checks that it is still wanted where it checks that the store is open: before it submits
its read, immediately before its loader's call, and in the step that would publish it.
Each check compares the load's run, not its version, as `State::wanted` in `src/state.rs`
does: a load cancelled and then accepted again for the same version
is a new run, so the old run's result is dropped though its version is wanted again, and
the new run reads and loads for itself.

**What a step keeps.** A step finds what is kept, what is wanted and at which priority
from what it changed, not from the whole store (`src/state.rs`): a hold, a claim, an
acceptance and a publication raise what lies below what they name, and a release, an
`unload`, a cancellation, a renaming and a load's end lower it, each lowering a region
checked again against what still reaches it from outside. What reaches an asset from
outside is read from a count the store keeps for each asset of what the loads and current
versions that declare it pass on, less what the region's own pass, so that a dependency
that many declare costs no more than one that one declares. A step's keeping visits what
it changed and what lies below that. Built with the feature `test-hooks`, the store also
checks after every step that what it keeps, wants and loads at which priority is what a
walk of the whole store from its claims and holds finds; this crate's tests and the
conformance suite run with that check, except those that time a step or build a store
too large for it.

**What a hold's set lacks.** The store keeps, beside each live hold, what its set reaches
through current versions and what of that it lacks, and for each asset the holds that
reach it. A step notes each asset whose current version it changed, and follows those
changes into the holds that reach them before each look at the step's end. A version
replaced by one that declares the same dependencies changes no set's reach, and is not
followed. One replaced by a version that declares what it did and more is followed from
what it adds: each hold that reached the asset reaches the added dependencies and what they
reach, walked from them alone, and lacks what of that has no current version. A hold whose
set lacked an asset that is now current reaches what the new version declares as well,
walked from that version alone. A hold that reached a version which was unloaded, or
replaced by one that does not declare all it did, is walked again whole from its members,
since what the version declared may still be reached another way. So a step's cost here
follows the holds its changes touch and what the changes add, and the whole walk falls only
on a step that takes a dependency away from a current version a hold reaches, or unloads
one: a pack that reloads a held region whose versions declare what they did before, or more,
walks no hold whole. A hold's own step walks its set's reach once, and follows each
dependency it then asks for into that walk in the same way; each look for the next
dependency to ask for resumes after the last it asked for, unless the set has come to lack a
lower one since: an ask that finds the version the index names resident makes it current,
and that version can reach a current version whose dependency has none, lower than the
asset asked. What a set came to lack in the step is read from the changes the step made to
what it lacks, and the step's end then asks as `crates/asset-api/README.md`, "Residency",
*The ask at a step's end*, states, with the cause `"lacked"`, inside the same critical
section and through the same calls as any other ask: it adds no lock, wait, spawn or wake
under the store's lock. Its load
is accepted in the step that made the set lack the asset, often the step of another load's
end, so a `Settled` first polled before that step does not wait for it, as for any load
accepted after its first poll; a caller that wants it ended waits again. A hold's
own loads are kept beside it, with the holds whose own each load is, and published with its
set as a map from each asset to its own load's version, changed one load at a time, so that
`pinned` reads both from one value and an own load's start or end costs the path to its key.
The check of `test-hooks` walks every live
hold's reach whole after every step and compares it, the holds of each asset, and each hold's
own loads and their published copy with what the step kept.

**A renewal and a hold.** This store renews a load, as `crates/asset-api/README.md`,
"Residency", *A hold's own loads*, uses the word: a load that rule 2 moves onto another
header ends failed, and a load of the newer entry is accepted in its place in the same step
("Mounting"; "Requests and loads", step 5). The renewal is the own load of every hold whose
own the ended load was, and of no other hold. So `pinned` of such a hold is `Pending` before
the renewal, through it and until it ends, and then answers with its outcome, as a load that
declares the version and a `Settled` first polled before wait through it. The ended load's
failure is recorded and moves the generation, and `newest`, `get` and `resolve` answer it
meanwhile; `pinned` of that hold does not. A renewal renewed again hands its place on in the
same way. Where the renewal is refused at its acceptance, nothing takes the place and the
hold answers `Failed`. A hold whose own the ended load was not, such as one whose own step
the memory budget refused while a later call's retry is in flight, does not have the
renewal, which changes nothing of its answer. A load that reads again from a source with
the same header does not end, so it stays whose it was and records nothing, unless a budget
refuses it there: it then ends with that failure, which the hold answers.

**The window and the pool.** A load's size is its entry's decoded length. The store spawns
a load's task, and so submits its read, only when the window admits the load, so a load
that the window holds back has no task, no read and no buffer, and `io`'s queue stays
first in, first out and carries no priority. A load that rule 2 would read again asks for
its place anew, at the length the newer entry states: it is refused in that step with
`ResourceExhausted`, as `set_budgets` refuses a waiting load, where the window is smaller,
or where the entry is longer than the one it read and the memory budget has no room for the
difference. So no load waits for a window it can never enter. A cancelled load leaves the
window at the cancellation, and its work leaves the pool and the workers later: a read a
pool thread is running ends there, and a task a worker is polling runs until it next
yields. So the reads the pool runs are those of the window's loads and at most one more for
each IO thread, and the loader calls under way are those of the window's loads and at most
one more for each `Background` worker. A zstd entry's read holds its stored bytes and its
decoded bytes while the pool decodes it, so a read's buffers reach less than twice its
load's size for content that compresses at all, and the bytes the store's work holds are
less than twice the window, plus twice one load's size for each IO thread, plus one load's
size for each `Background` worker.

**A kind with no loader.** Step 2 of "Requests and loads" becomes: if no loader is
registered for the entry's kind, nothing is read, steps 3 and 4 are skipped, and when the
load's dependencies have ended well it is published from the entry as an index-only
handle. It was never in the window and charges nothing.

**The version check in slices.** Step 4 feeds the content to a
`lactose_asset_api::VersionCheck` in pieces of 256 KiB, awaits `lactose_task::yield_now()`
between pieces, and then calls `ErasedLoader::load_checked` once. One piece's hash stays
inside architecture section 5.1's slice on every machine measured
(`docs/verification.md`, row 136, has the rate). The loader's call stays one call with no
yield inside, the region baseline's included: its decode is not sliced (D173), and row 136
has the baseline's load against the slice with the hash out of it.

**Lookups off the store's lock.** The store keeps what lookups read as one immutable value:
the published versions with their handles, each asset's current version, the recorded
failures, the live holds' sets and tables with their own loads, the generation and the residency
reading. It holds that
value in two slots, each a `std::sync::RwLock` over one `Arc` of it, as
`crates/asset-api/README.md`, "Lookups and steps", states: a step builds the next value
under the store's lock and, before it releases that lock, puts it into the first slot and
then the second with `mem::replace`, so values are published in the order of the steps; a
lookup tries a read of the first slot, then the second, then the first again, never waits,
counts only a slot a writer has marked and `WouldBlock` as failed tries, and reads the value
through the slot's read guard, cloning only the handles it answers with. The mark is an
`AtomicBool` beside each slot's lock (`src/published.rs`), which the writer sets, `Relaxed`,
before it waits for the slot's write lock and clears, `Relaxed`, once it holds it. No slot
is held across a wait, IO, a loader, a waker, a tracing callback or the drop of a value or
of content: the values a step took out of the slots are dropped in its effects, after every
lock is let go, with the content of what it unloaded that no handle outside the store holds.
A lookup drops nothing but what it hands its caller. The writer waits at a slot for the
reads under way there when it marks it, and a read that loaded the mark just before: at most
one answer on each thread that reads, whatever order `std`'s lock gives readers and a
waiting writer. Other steps wait behind it on the store's lock, and no lookup waits. A
step's cost follows what it changes, not what the store holds: the value shares what a step
leaves alone with the value before it. The one exception is the keeping of what the holds'
sets lack: a step that unloads a current version a live hold reaches, or replaces it with
one that does not declare all it did, walks that hold's reach whole ("What a hold's set
lacks").
`resolve`, `pinned` and `pin_table` each read one
value, so their tables are consistent, and their cost follows the set's closure.

**Retiring a pack.** `Store::retire(path)` retires every pack mounted from `path`, compared
as given with the path each `mount` was given, in one step. Each leaves the mount order and
its place stays empty, as a failed mount's does. The named versions change as the definition
says, to the version in the latest remaining pack that holds each asset, or to none.
Renaming changes no answer, as at a mount: a resident version stays resident, and current,
while something keeps it, whether or not a mounted pack still holds it. In the same step the
store asks again, as at a mount, for every followed asset the retirement left named at
another version, unless that version is current or loading. What a live hold, a wanted load
or a kept version wanted of a renamed asset is asked for again in that step, as
`crates/asset-api/README.md`, "Renaming", states, and that renaming rule wins over the rest:
its load is cancelled unless a claim or a hold on a table also wants it, and the store asks
again as `request_newest` does, which for an asset the retirement left named by no pack and
that has no current version records that failure, `NotFound` (the residency check
`a_withdrawn_load_a_hold_wanted_is_asked_for_again`). An asset whose load only a claim or a
hold on a table wanted, left named by no pack and with no current version, answers `NotFound`
from that step too, as `request_newest` would record, and that load is not cancelled: it
runs to its end, and what it publishes answers `get` of its version alone (the residency
check `a_withdrawn_load_only_a_claim_wanted_runs_on_unnamed`). A load in flight that reads
from a retired pack and is not cancelled runs to its end from it. A request by exact version
made afterwards finds only what the remaining packs hold, so a version only a retired pack
held is `NotFound` once it is unloaded. The pack's descriptor closes, and its decoded index is
freed, when the last read on it has ended. `NotFound` if no pack is mounted from `path`,
which a mount still in flight is not; nothing changes then. The step's cost follows the
retired packs' indexes, as a mount's follows the mounted one's. One pack is replaced by
one at another path by mounting the new one and then retiring the old. A pack written again at
its own path is not replaced so: the retirement takes every pack mounted from that path, the
new one with the old. The cooker does not keep cooked packs apart:
`pack_set` names, where two packs hold one asset, the version of the pack whose name sorts
last (D147), and `tools/cook/README.md`, "The cooked pack set", orders a base, its additions
and a patch so. Replacing a set of overlapping packs one mount and one retirement at a time
can name, between two calls, a version the new set shadows; so the directory watch, which
owes the replacement at milestone 5, may need a primitive here that replaces a set of packs
in one step, and row 139 owes that decision.

**What holds these rules.** Each rule's test, and the mutation it was shown to catch in a
scratch copy (lane `residency-impl`).

| Rule | Test | Mutation it catches |
|---|---|---|
| Everything `asset-api` states of a store with residency | `tests/conformance.rs`, `the_store_conforms_to_residency_over_raw_and_compressed_packs`: the suite's forty-one checks, over raw and over compressed packs; and `the_store_conforms_to_residency_under_chaos`: the same checks over raw packs on an executor with chaos scheduling on, with one worker of each kind and with four, for one seed each, or as many as `LACTOSE_RESIDENCY_CHAOS_SEEDS` names | Each of that suite's rules; for the two the reference store cannot break, a load published though it was cancelled inside its loader's call, and a waiting load started ahead of one before it |
| A lookup waits behind no step and drops no content | `tests/locking.rs`, four cases, each call made through `returns` and each thread joined through `joined`, which end the test by exiting when a call has not returned or a thread not ended within `STUCK`, so each case is bounded and deterministic on a loaded machine. The step hook and the lookup hook are this crate's pause points (`src/hooks.rs`), built only with the feature `test-hooks`, which `crate-tiers.toml` lists under `[dev_only_features]` and only this crate's dev-dependency on itself turns on (`cfg(test)` does not reach the library from an integration test). (1) `every_lookup_returns_while_a_step_is_held`: a step held under the store's lock before either slot is written, then holding the first slot's write lock, while every lookup returns; a step that panics holding the first slot; then a step held holding the second slot's write lock, while every lookup returns and answers the held step's value through the poisoned first slot. (2) `content_a_release_unloads_is_dropped_outside_every_lock`: a release whose unloaded asset's `Drop` makes every lookup and a `request` of an id no pack holds, on the dropping thread, all of which return, the content dropped by the release before it returned. (3) `every_lookup_answers_in_each_shape`: `get`, `newest`, `resolve`, `generation`, `pinned`, `pin_table` and `stats`, in each shape of their answers, `pinned` and `pin_table` over several entries, and the same answers while a step is held at each slot. (4) `a_paused_lookup_holds_its_slot_and_drops_nothing`: a lookup paused inside its read, whose hook's `try_write` on its slot is refused with `WouldBlock`; a release that unloads content, on another thread; the lookup let go once the release has returned or after a grace of a second; the content's `Drop` ran once, on the release's thread, after the lookup was let go | Every lookup read under the store's lock (1); a slot waited for and not tried (1); a poisoned slot counted as a failed try, which spins (1); the replaced values and the unloaded content dropped under the store's lock, which leaves case 2's step stuck (2); a lookup that clones the value's `Arc` and reads it with no slot held, whose `try_write` succeeds (4) |
| Answers and the generation change together, with unloading | `tests/generation.rs`, `readers_never_see_two_answers_under_one_generation`, with versions unloaded and loaded again under the readers, and a reader of `pinned` that is never `Pending` once `Ready` while its hold is live; and `pinned_reads_a_holds_answer_and_its_own_loads_from_one_value`: three readers that bracket `pinned` with two reads of the generation, across forty retries of a refused member held at the gate and let go, never see `Failed` nor two answers within one generation, and `pinned_reads_a_table_holds_answer_and_its_own_loads_from_one_value`, the same of a hold on a table | The generation moved by a second publication of its own (the mutation mgen of row 145); the generation not moved by an unloading; `pinned` built from two values, both its table and its answer and own loads (the mutation M1 of the review of D175's amendment); the slots written after the store's lock is let go |
| A cancelled load that had not started reads nothing | `tests/spans.rs`, `a_cancelled_load_that_had_not_started_reads_nothing`: no `io.read` span and no loader's call for it | A load's task spawned at its acceptance |
| The window bounds what is submitted | `tests/spans.rs`, `the_window_bounds_the_reads_submitted`: four rounds of a hold of six gated loads and its release, a window of two; each round's reads are the window's two, `in_flight_bytes` and its peak never pass the window, and the round before's cancelled calls, still held, start nothing | A load's task spawned at its acceptance |
| A larger window starts waiting loads in its step | `tests/spans.rs`, `a_larger_window_starts_waiting_loads_in_its_step`: `in_flight_bytes` is the wider window's on the `set_budgets` call's return, with no load ended | Waiting loads started only when a load ends |
| A load that would read again asks the budgets | `tests/mounts.rs`: `a_load_read_again_under_a_narrowed_window_is_refused` (a damaged load that waits for its dependency, the window narrowed below its size and an intact copy mounted, under a hold on a set and one on a table: the refusal answers in the step, a small load behind it runs, and a wider window loads it) and `a_load_read_again_is_charged_what_the_newer_entry_states` (a damaged entry of one byte and an intact one of ten: the reading is of ten, and a window of five or a memory budget of nine refuses it; a damaged entry of ten or of thirteen bytes, and a memory budget of three, which refuses neither) | A load queued again whatever its size (the check, and the wait); one queued at the size it was accepted with; one refused by the memory budget though it reads no more than before |
| A kind with no loader is published and costs no read | `tests/failures.rs`, `a_kind_without_a_loader_is_published_and_costs_no_read` | A load of such a kind read and loaded as any other |
| The hash yields between pieces | `tests/spans.rs`, `the_version_check_yields_between_pieces`: content of six pieces, and the load's span entered more than six times; the piece length and the baseline's load against the slice are row 136's, measured by `tests/measure.rs` | A check fed in one piece |
| A retirement renames, reloads and closes | `tests/retire.rs`: `a_retirement_renames_by_the_mount_order_and_reloads_what_it_renamed` (the mount order and the named versions after it, the reload, `NotFound` by exact request once a version only a retired pack held is unloaded, a path mounted again, and `NotFound` with no change for a path not mounted); `an_exact_version_is_read_from_the_latest_pack_that_holds_it` (packs that hold one version intact or damaged beside one of another version, mounted and retired: which pack answers, with the version named and not); `a_retired_packs_descriptor_closes_after_its_last_read` (Linux and macOS: the descriptors open on the pack's file, counted by `/proc/self/fd` or `lsof`, stay at one while a read is queued behind a held pool thread, and fall to none after it) | A retired pack left in the mount order; a retired pack left in the search of an exact request; a search from the earliest place; the named entry taken whatever its version |
| `settled()` waits for the task of a cancelled load | `tests/settling.rs`, `settled_waits_for_the_task_of_a_load_cancelled_inside_its_call` | A cancelled load's task left out of what `settled()` waits for; no wake when a run ends |
| The task of a cancelled load is counted from its load's end to its own | `tests/settling.rs`, `the_tasks_of_cancelled_loads_are_counted_until_they_end`: one worker held, four rounds of a hold of two and its release, two more behind each | A count lowered at the cancellation, or for a run whose load is still in flight |
| A wait is woken by the step that cancels a load it waits for that never started | `tests/settling.rs`, `a_wait_is_woken_by_the_cancellation_of_a_load_that_never_started`: the wait's last load held back by the window behind a load of a higher priority accepted after the wait, and released | No wake at a cancellation |
| A step's keeping follows what it changed | `tests/keeping.rs`, `a_steps_keeping_follows_what_it_changes_not_what_the_store_holds`: the items seven small steps visit, a hold on a table and its release among them, counted by `Store::residency_work`, are the same in a store holding 100 assets under one hold and one holding 1,000, and at most 64 for each; so are a hold and a release of one more asset that declares a dependency 100 or 1,000 held assets share, and a mount that renames all 1,000 sharers, each reloaded, visits at most ten times what renaming 100 does; `a_renamed_loads_asked_priority_reaches_a_shared_dependency_after_a_release`, `a_shared_dependency_is_unheld_once_the_hold_that_reached_it_is_released`, `a_renaming_that_asks_more_of_a_reached_load_counts_what_it_passes_again` and `fifty_holds_released_at_once_keep_what_the_sweep_keeps`, the checked twin of `tests/memory.rs`'s fifty holds; and the check of "What a step keeps", which also counts again what each asset's dependants pass on, after every step of the tests built through `tests/common` and of the conformance suite | Every step's keeping lowering from every hold and claim, as a walk of the whole store does (the count); a lowering that walks every dependant of a shared dependency (the count); a release that lowers nothing (the check); the count not kept where a version becomes or stops being current, or where a load is taken out (the check); a load's count without what a renaming asked of it (the check, in the renamed load's test); what the region passes taken away without its holds (the check, in the unheld dependency's test); the count not kept where a renaming asks more of a load (the count's own `expect`, in the renaming's test) |
| A mount and a retirement ask for nothing on a table hold's account | `tests/table_holds.rs`: `a_mount_and_a_retirement_ask_for_nothing_on_a_table_holds_account` (a pack that names newer versions of an entry and of what it declares is mounted and retired, and then the first pack is: no loader's call, the generation unmoved and the table kept, where a hold on a set of the entry reloads both assets twice); `a_table_holds_load_runs_on_through_a_mount_and_the_retirement_of_its_pack` (the entry's load, held in its loader's call, runs to its end from the retired pack, nothing is cancelled and nobody asks for the newer version) | An entry's reach counted as a hold on a set's, so that what it reaches is followed (the check of `test-hooks`, and the loader's calls) |
| A table hold's own load that is renewed or renamed is not lost to it | `tests/mounts.rs`, `a_table_hold_is_pending_through_the_renewal_of_its_own_load`: with the renewal in flight, `get` `Failed` with the ended load's failure and `pinned` `Pending`; and the conformance suite's `a_table_holds_own_loads_are_those_of_its_entries` | A renewal's place handed to the holds on sets alone; a renaming that takes the load from every hold |
| A table hold's release gives back what the hold charged | `tests/table_holds.rs`, `a_table_holds_release_leaves_the_accounting_as_the_hold_found_it`: `resident_bytes`, `charged_bytes`, `in_flight_bytes` and `holds` after a hold with one own load refused by the memory budget, after one that was `Ready` and after one released with its loads in flight, one entry resident before under another hold | A release that lowers nothing |
| Holds on tables from several threads keep what they name | `tests/table_holds.rs`, `table_holds_taken_and_released_on_several_threads_keep_what_they_name`: four threads take, read and release holds on tables, beside holds on sets and a thread that mounts and retires newer versions once for each round that ends, since changes without a pause can keep a hold `Pending`, over a store that loads and refuses, under the check after every step. `pinned` is `Pending` or what a model of the table answers, and stands until the release; two answers under one generation are one; every figure returns to its start | A release that forgets the other holds on a version; a claim placed; an entry not kept |
| A hold follows what it reaches across a mount | `tests/mounts.rs`, `a_hold_follows_its_members_and_dependencies_across_a_mount` | A hold that follows nothing |
| A renewal is the own load of each hold whose own the renewed load was, and of no other | `tests/mounts.rs`: `a_hold_is_pending_through_the_renewal_of_its_own_load` (a hold on a version whose load rule 2 renews: `Pending` before the mount; with the renewal in flight, `newest` and `resolve` `Failed` with the ended load's failure, `pinned` `Pending` and a `Settled` first polled before still waiting; `Ready` once the renewal ends); `a_renewal_of_another_calls_load_is_not_an_earlier_holds_own` (a hold whose own step the memory budget refused, then a `request_newest` whose load is renewed: the hold is `Failed` while that load is in flight, `Failed` with the ended load's failure through the renewal, and `Ready` after it); `a_renewal_refused_at_its_acceptance_takes_no_place` (the memory budget set to nothing before the renewed load ends: the hold `Failed` with the refusal); and `a_hold_is_pending_through_a_renewal_renewed_again` (three packs, the renewal renewed again: a reader on another thread finds the hold never `Failed`, and it is `Ready` after) | A load's end that takes the renewed load out of each hold's own loads and hands its place to nothing (the first and the fourth); the same for a renewal's own renewal alone (the fourth, whose reader finds `Failed`); a renewal made the own load of every hold whose set lacks its asset (the second); a renewal refused at its acceptance owned all the same (the third: the check finds an own load in flight that is not) |
| A reload follows what each replacement adds | `tests/mounts.rs`: `a_held_reload_that_adds_dependencies_extends_each_hold` (forty members under two holds reloaded from versions that add an asset already current, one nothing asked for and another member, then from versions of which half take `shared` away and half add `deep`; `Ready` after each, under the check) and `a_dependency_a_replacement_adds_without_a_current_version_is_the_holds_own` (a version made current again by a mount that declares one more dependency than the one it replaces, refused before: the hold `Pending` over the refusal while its load is in flight, `Ready` after; under the check) | An extension that reaches nothing (the check, in both); one that follows only the added dependencies that have a current version (the check, and the hold `Failed`, in the second) |
| A hold's step asks for what its set comes to lack below the last asset it asked for | `tests/mounts.rs`: `a_hold_asks_for_what_it_comes_to_lack_below_the_last_asset_it_asked_for` (the step's ask for `asked` finds its version resident and makes it current, and it reaches a current version whose dependency, lower than `asked`, has none: the step's one load is that dependency's, with the cause `"hold"`; under the check) | A look that never goes back below the last asset it asked for (the load's cause `"lacked"`) |
| A stale run's result is dropped | `tests/settling.rs`, `a_stale_runs_result_is_dropped_while_a_later_run_of_its_version_is_in_flight`: one `Background` worker held in the first run's loader's call while the version is released and held again, and a second asset behind the second run in a window of one load; the second run reads and loads before the window lets the second asset in | A load's end that compares the version and not the run |
| No loader's call begins for a load cancelled after its version check | `tests/settling.rs`, `a_load_cancelled_after_its_version_check_calls_no_loader`: the run held between its version check and its second check by `Store::pause_loads`, the hook of `src/hooks.rs`, while its hold is released | A second check that tests only that the store is closed |
| A step's writer waits at a slot for at most one answer on each thread that reads | `src/published.rs`, `a_lookup_passes_a_slot_a_writer_wants`, also run under Miri: a lookup passes a marked slot, and while a read holds the first slot and a writer waits for it, every lookup answers from the second | A lookup that ignores the mark |

A wake where a renewal is refused at its acceptance has no test: its one caller, a load's
end, wakes again later in the same step, so leaving that wake out changes nothing a test
can see.

No row holds the bound on reads of cancelled loads still running, at most one for each IO
thread ("The window and the pool"): it is `io`'s pool running one read on each of its
threads, not a rule of this store a mutation here can break, and the window's test holds
loader calls, not reads.

The figures of `docs/verification.md` rows 136, 138, 141 and 145 come from the ignored
tests of `tests/measure.rs` and `tests/memory.rs`, run in release.

### Tracing

Everything is at target `silo` (`LOG_TARGET`), the store's codename (architecture section
19). Asset IDs and versions are written as `AssetFailure`'s `Display` writes them.

| Name | Kind, level | Fields at creation | Recorded later |
|---|---|---|---|
| `silo.mount` | span, `INFO` | `path`, `place` | `assets` (entries in the pack), `requested` (loads the mount accepted), `error` |
| `silo.load` | span, `INFO` | `asset`, `version`, `kind`, `priority`, `cause` (`"exact"`, `"newest"`, `"dependency"`, `"mount"`, `"renew"` (rule 2 onto another header), `"hold"`, `"lacked"` (asked for at a step's end for what a hold's set came to lack), or `"rename"` and `"retire"` (asked again by a renaming, at a mount or a retirement)) | `bytes` (the decoded length), `error` |
| `silo.publish` | event, `INFO`, inside the load's span | `asset`, `version`, `current` (whether it became the current version), `generation` | |
| `silo.current` | event, `INFO` | `asset`, `version`, `generation`: an already published version became current, at a `request_newest` or a mount | |
| a recorded failure | event, `WARN`, inside the load's span | `asset`, `version`, `kind`, `dependency`, the message | |
| `silo.search` | event, `TRACE` | `searches` (cycle searches of step 6 in one step), `visits` (loads they visited): a diagnostic that follows the search's algorithm, not a contract | |

- Every span and event is made, recorded and emitted after the lock of the step it
  reports was released ("Lookups"), on the thread that ran the step, in the step's order.
  A subscriber's callbacks never run under the lock. A subscriber must not call the
  store. Another thread can see a step's change (a lookup, a `Settled` resolving)
  before the subscriber sees the step's events. A load's span closes only after its own
  events, and the span of a load whose task ran the step only after all of the step's.
  So the events of the step that ends the last load a `Settled` waits for, a renewal the
  budgets refuse in that step among them, can be told after it resolved, and a test that
  reads them after `settled()` waits until every `silo.load` span has closed.

- `silo.mount` is created at the mount's first poll and closed when the future resolves
  or is dropped; its `io.open` span and its two `io.read` spans are created inside it.
- `silo.load` is created inside the request that accepted the load, as a root span, so it
  never holds the requester's span open; it is entered for each poll of the load's task
  and closed when the load ends. The read's `io.read` span is created inside it, so a
  profiler joins a pack read and its decode slices to the asset they serve. A request
  has no span of its own: one that accepts a load creates that load's span, one that
  does nothing emits nothing. A load that ends inside the accepting call (`NotFound`; a
  kind without a loader whose dependencies are current, published there) has its span
  created and closed there, with `error` recorded for a failure, and with `kind` empty,
  and `version` too for a newest request, when no entry was found.
- `error` is recorded with the kind, for a failure only. Nothing else is logged at
  `INFO` or above.

## Not in this crate yet

- **The budgets' numbers.** The store applies whatever `set_budgets` gives it, unbounded
  until then. A binary gives it `Budgets::STREAMED` of `lactose-asset-api` (D194), before it
  mounts a pack.
- **Watching a directory** for the cooker's output (milestone 5, with the `io` request
  `crates/io/README.md` names). Until then whoever knows the cooker ran calls `mount`.
  The watch must leave the store naming what a fresh process mounting the cooked pack
  set ("Mounting") would name, with no version the set shadows named in between; how is
  milestone 5's to decide (D147, D170's addendum of 23 December 2026).
- **Replacing a set of packs in one step, and merging packs.** `Store::retire` takes one
  path's packs out ("Residency" above); whether the watch needs a set replaced with no
  shadowed version named in between is row 139's. Nothing merges packs.
- **A streaming pack writer**, for a pack that does not fit in memory (milestone 5, with
  `io`'s appending writer). The index carries explicit offsets so that it needs no new
  format.
- **Slicing a loader's call** to architecture section 5.1's 0.5 ms. The version hash is
  sliced ("Residency", "The version check in slices"); a loader's decode, the region
  baseline's included, stays one synchronous call, since a `Loader::load` cannot yield
  (D173). Row 136 has the baseline's load against the slice with the hash out of it.
- **Refusing a stale cooked format from the index.** `ErasedLoader` exposes its kind and
  not its format version, so `VersionMismatch` is found only after the asset was read
  and hashed. An accessor in `asset-api` would let the store refuse it without a read
  (noted with D136; D173 leaves it out, as nothing needs the order).
- **Which baseline a region currently has**: the cooked region layout that maps a region
  to its baseline's content hash, its seed and its place in the atlas (milestone 3, with
  streaming). `RegionBaseline` answers only "the baseline with this hash".
- **The hash of simulation-relevant cooked data** for the handshake (architecture
  section 9.1) and **the distribution of a table to clients**: `net` and `app` at
  milestone 4, from the tables the store resolves.
- **A platform's own compression** as a third storage code, with `io`'s `Encoding`
  variant, when a console backend brings a decoder; it is a new pack format version.
- **Loaders registered after the store is built**, and **a pack mounted from memory**:
  no consumer needs either; tests write packs to a temporary directory.

## Proof for milestone 1

The crate passes `cargo fmt`, clippy with `-D warnings`, `cargo xtask tiers`, `cargo xtask
boundary`, `cargo xtask features` and its doctests. `lib.rs` pins at compile time that
`Store` is `Clone + Send + Sync + 'static`, that a shared store coerces to `Arc<dyn
AssetCatalog>` and that to `Arc<dyn PublishedAssets>`, that `Mount` and `Settled` are `Send
+ Unpin + 'static` futures of their documented outputs, that `PackBuilder` is `Send + Sync`
and `Storage` is `Copy`, and that `RegionBaseline` is an `Asset` its `Copy` loader
produces. `tests/sketch.rs` compiles the consumers' code against the surface and pins the
log target, the format version and the baseline kind's key.

Each row below is proved by nextest tests asserting on counts, orders, bytes and values,
never on timing: a bounded wait only turns a hang into a failure (60 s; 240 s for the
three 100,000-link tests, which take seconds unloaded and over a minute on a machine
loaded near 30, under nextest's 300 s kill), and a test loader held and released by the
test (`tests/common`, `Gate`) stands in for a slow one. A mount's first poll resolves it
if the pool finishes its open and both reads within that poll, so a test that needs that
poll to return `Pending` runs the store on a pool of its own whose one thread is held
before it starts (`Env::held_store`), never on the pool's speed. A bounded wait polls its deadline
before its future, so a wait whose wake was lost fails rather than passing late. The
point where a load's own steps have ended is reached by observation, not by a sleep: the
held loader's call has returned, and every other background worker has then run a task
of the test's (`Env::drain`). The tests of code that calls the store back from where it
must not run under the lock (`tests/locking.rs`) can only fail by a deadlock: the call
runs on a thread of its own, and one that has not returned within 10 s exits the test
process as failed. A test that fails opens every gate as it unwinds, so that its held
calls return and its process ends with the failure. A held call keeps its background
worker, since a loader's call is not sliced, so a test that needs another load's steps
to run while a call is held names its worker count rather than take the platform's.
None runs under SOUR: this crate is outside the determinism boundary. Tests write packs into
`CARGO_TARGET_TMPDIR` through `Io::replace` and read them through the real pool; the
sparse files of the format and mount-cost rows, and the damage done to a mounted file in
place, are written with `std::fs`. `tests/common` also holds a pack writer written from
"The pack format" rather than from this crate, so that a test can break one rule at a
time, and a capturing `tracing` subscriber, hand-written as `io`'s span tests write
theirs. The file of each row is named at its end.

| What | How |
|---|---|
| Conformance | `asset-api`'s suite, its 21 checks, passes against the store, once over raw packs and once over packs whose every entry is one zstd frame (storage code 1, written by the tests' own pack writer, since `PackBuilder` would store the suite's short assets raw), each `provide` one pack written and mounted, the index claiming the version the suite gives, every wait bounded (`tests/conformance.rs`). Among them, for every store: no answer changes while the generation stands still around a renaming cook; a retry that fails again moves the generation; an exact request of a published version changes nothing; the end of a load of the named version answers `newest` whoever asked; the empty ID; and the failure a load reports with several failing dependencies and with a cycle, in both orders of requests |
| A pack read through `io` | Assets of several sizes, empty and several MiB among them, added raw and compressed, written, mounted, requested, and read back equal through `get_typed`; the compressed ones through `read_encoded_at` (the `io.read` span says `zstd`) with the decode on the background worker; a frame no shorter than its bytes is stored raw (`tests/reads.rs`, `tests/pack.rs`) |
| The format | Golden bytes of an empty pack, a one-entry and a two-entry pack; the index sorted whatever the add order; each rule of "The pack format" broken in turn refuses the mount with `InvalidData`, nothing mounted; another format version is `VersionMismatch`, and a file without the magic `InvalidData`, before anything else is read; an index length past the file is `InvalidData` with no read of an index, below 1 GiB and above it (a trailer naming 2 GiB in a file of a few bytes), and one within the file and over 1 GiB is `ResourceExhausted` (a sparse file); neither issues a read of the index, and a count past the index (`u32::MAX` in an index of four bytes) is refused with `InvalidData` with nothing reserved before the count is checked (`AllocTag::Asset`'s allocation count for the refusal is at most one more, its message, than for an index whose hash is wrong, `tests/index.rs`), and so is an entry's dependency count past the index (`u32::MAX`; no more allocations than for the same entry with no dependencies refused for its storage code); a stored range within the payload area and longer than `MAX_READ_BYTES` is `InvalidData` (a sparse file); a mounted index is charged to `AllocTag::Asset` while the pack is mounted (`tests/index.rs`); `add` refuses `AssetId::NONE`, an ID added again with another version, a level of 0 and of 23 and bytes over the cap, adding nothing, and an ID added again with the same version changes no byte of the pack (`tests/pack.rs`) |
| Hash verification failure as a value | A pack whose index claims a version its content does not hash to (the harness's `claim`), and a pack with one payload byte flipped, raw and compressed: `Failed` with `InvalidData`, the claimed version in the failure, `warn` logged, no panic; the other assets of the pack load (`tests/reads.rs`) |
| Mount order | Three packs holding one asset at three versions: mounted in turn, and with the three futures created in order and awaited in reverse, the named version is the last call's; an exact request finds each of the three; a failed and a dropped mount leave a place empty and change nothing; a path mounted, replaced by rename and mounted again serves both contents (`tests/mounts.rs`) |
| The cooked pack set | Two packs holding one asset at two versions, the later-named written first, beside a directory whose name ends in `.pack`, another file, a replace's temporary holding a third version and (Unix) a symbolic link to the earlier pack named to sort last: `pack_set` lists the two packs in name order; a fresh store mounts them in that order with the mounts awaited in reverse and names the later name's version (mounting in the reverse order fails it, and so does a filter that keeps the link); a directory that does not exist is `NotFound` (`tests/pack_set.rs`) |
| Mount cost | A mount of a pack of 100,000 entries and several hundred MiB of payload issues one `io.open` span and two `io.read` spans, of 24 bytes and of the index's length, and nothing else; its time is recorded with the load averages for the verification row (`tests/spans.rs`) |
| A publish observed through `generation` | With an asset followed and current, a new pack holding a new version is mounted: the generation is unchanged when the mount resolves, moves when the reload publishes, `newest` then answers the new version and `resolve` a new table, while a handle and a `PinnedTable` taken before still read the old one; a pack that renames nothing followed moves nothing; a pack naming an earlier, published version makes it current at the mount and moves the generation (`tests/mounts.rs`) |
| Following | An asset requested only by exact version is not reloaded by a mount; a dependency nobody named is reloaded; an asset requested before any pack held it loads when a pack that holds it is mounted; a missing dependency added by a later pack repairs its dependant, and that dependant's dependant, at that mount; an asset that failed for itself is not read again by the mount of a pack that does not hold it (no `io.read` span, the generation unmoved), and is by `request_newest`; one that failed for a dependency is not retried by a mount that renames neither; rule 3 reads again neither a dependant requested only by exact version nor one renamed, since it failed, to a version that failed for itself (that loader's call is not made again) (`tests/mounts.rs`) |
| A new source for a failed version | An asset and its dependency in one pack, the dependency's payload damaged in place (and, separately, its stored range made to run past the file): both fail. A second pack holding the same versions intact is mounted, renaming nothing: the dependency is read from the second pack and published, and its dependant with it (rules 2 and 3). The same second pack mounted over an asset whose loader refuses its intact bytes, or whose cooked format the loader does not read, reads nothing and moves nothing; so does a second pack given an earlier place than the damaged one. Mounted while the damaged version's load is still in flight (held there by a gated dependency), the second pack repairs it too: the load reads again from it. A dependant that failed for a dependency's version in between is repaired by the mount that renames the dependency back to a version still in flight. A load in flight whose first pack's index entry was damaged in its header (another kind; another dependency list, under the intact version), held by a gated dependency while the intact pack is mounted, ends and is renewed from the intact entry: published from the index for a kind with no loader, published once the newly declared dependency is, and a `Settled` first polled before the first load ended waits for the second. A version asked for by exact version alone is renewed the same way, with the cause `"renew"` and at its request's priority; a dependant waits through the renewal, `Pending` while the ended load's failure is the answer; two loads renewed in one step each keep their own place; and a renewal renewed again by a third pack keeps the first load's place. In all of these, the store ends where a store new to the process that mounted the same packs in the same order does (`tests/mounts.rs`) |
| The generation's promise | Around a retry held in flight by a gated loader, and around a mount that renames a failed asset: `get`, `newest` and `resolve` answer as before until the load ends, and the generation moves exactly when they change; a repeated `request_newest` of an unknown asset moves it each time, and an exact request of a version no pack holds moves it; requests for what is published or loading never move it; the failure of an exact request of a version the index does not name changes `get` and not `newest`; readers on several threads that read the generation, look, and read it again never see two different answers between two equal reads while packs are mounted and loads end under them (`tests/generation.rs`) |
| Failures | Each row of the failure table produced: `Cancelled` by a request after `Io::shutdown`, by a request after `Executor::shutdown` (the request returns, under a bounded wait: the future dropped inside `spawn` records its failure and nothing deadlocks), and for the loads queued behind a gated loader on a one-background-worker executor when it shuts down; a kind without a loader is published from the index and costs no read (no `io.read` span); the reported kind with two failing dependencies is the lower ID's on every run, also when the higher one fails first (gated loaders); a corrupt asset, and one of a kind without a loader, each with a failing dependency, report the dependency's kind (`tests/failures.rs`) |
| Cycles | A declares [B, C] with B below C, no pack holds B, and C declares [A]: with A's loader gated to end first, and with C's gated to end first, A is `NotFound` and C is `NotFound` in both runs; with the cycle's dependency the lower ID, both are `InvalidData` in both runs; neither member's failure is recorded before the other member's loader has ended (once one member's call has returned and its steps have ended, the generation does not move while the other's is held); a load outside the cycle that depends on a member fails with that member's kind. A cycle a mount's rename forms among loads one of which was found to wait for a load whose call is held is decided while that call is still held, and so is one a rename forms onto a version whose load waits already, at that mount. The cycle searches of a chain of 2,000 links ending one by one, tail first and head first, each link also declaring a leaf that publishes in between, visit at most 8 loads per link in all (`silo.search`'s `visits`; about 3.5 and 4.6 measured) (`tests/failures.rs`) |
| Long chains | One pack of a 100,000-link dependency chain: `request_newest` of its head from a task on a background worker accepts every link in that one call, all are published and `resolve` of the head returns 100,000 entries; the same chain closed into a cycle fails every member `InvalidData`; the chain with its last link's dependency missing fails every link `NotFound`, and a pack that adds the missing asset repairs all 100,000 at its mount (rule 3). None overflows a worker's stack. These three need the 240 s bound under load (`tests/failures.rs`) |
| Settling | `settled()` resolves only after a gated load ends, resolves while a load accepted after its first poll is still held, covers the dependencies and the loads a mount accepted, and resolves after an executor shutdown; a `Settled` first polled while a load is held is woken exactly once by the step that publishes it, and by the step that fails it, counted after the executor's shutdown joined the worker that ran the step, with no wait (`tests/settling.rs`) |
| Cancellation by drop | On an executor with one background worker, with more loads accepted than that and every loader gated, the last handle is dropped while the first loader's call is held: the drop returns at once; when the gate opens the held call returns, its asset is dropped, and no other loader call ever begins (counted by the loader); `AllocTag::Io` live bytes fall, once the pool is idle, to at most its baseline: the pool's swept-directory set, one entry per directory replaced into, kept under `AllocTag::Io` until the pool stops, measured after one pack was written into the test's one directory (at most, since on macOS the baseline may also hold the block a request's mutex allocates at its first lock, when the pool thread locked it first and has not yet dropped the request); a handle taken before the drop still reads its asset. With the store's state kept alive past the drop by a publish stopped on another worker: a load stopped between its yield and its check calls no loader, and a loader call past its check when the drop returns publishes nothing (no `silo.publish` after it) and its asset is dropped, not kept. No load task polled for the first time after the drop submits a read, and no read queued in the pool behind a held one runs after it (Unix: a FIFO holds the pool's one thread); a load's end that renews it, stopped at its failure's `warn` while the last handle is dropped, accepts its new load after the drop and submits no read for it. The window between a run's spawn and its hand-off to the closed store is closed by the run's first check under the lock, which no test here can isolate (with that check removed, every test still passes). On a store kept alive, a `Mount` polled once and dropped with its open still queued (the store's pool held) mounts nothing: a request for its asset is `NotFound` once a later mount has resolved, and the store's generation has not moved at the drop; on a pool left to run, a `Mount` whose first poll resolved it has mounted its pack (a schedule no test here forces), and one it did not mounts nothing (`tests/drop.rs`, `tests/locking.rs`, and `tests/mounts.rs` for a dropped mount) |
| Nothing under the lock | Each of these calls the store back, and returns: a lookup and a request while a loader's call is held (`tests/settling.rs`); a waker whose wake calls the store; a waker whose drop calls the store, replaced by a second poll; an executor task whose last waker is replaced, and whose future's drop takes the lock; an asset whose drop calls the store, dropped by the step that fails its load for a dependency; a `Settled` dropped while the store holds the only handle to a waker whose drop calls the store; a lookup while the subscriber is held at a `silo.publish`. And a loader call past its check at the last handle's drop ends while an earlier such call's asset is held in its drop (`tests/locking.rs`) |
| Memory tags and threads | A loader observes `AllocTag::current() == Asset` and a background worker's thread, whatever tag and thread the requester had (`tests/settling.rs`) |
| The region baseline | `name` and `id` golden values, `id` the `AssetId::from_name` of `name`; `cook` then a load through the store and through the reference store gives a baseline equal to the original, shared by `Arc`; `lookup` is `Pending` before the request, `Ready` after, `InvalidData` for another kind under the ID and for a baseline under the wrong ID; a baseline cooked with a dependency is refused by the loader; a second loader of the baseline kind among `Store::new`'s loaders, like a second loader of any kind, is `InvalidData` (`tests/baseline.rs`) |
| A boundary world's read | With `lactose-ecs` and `lactose-sim` as dev-dependencies: a table resolved and pinned from the store enters a world (built by `SimulationBuilder`, never stepped) through `World::set_region_assets`, the world reads a `SimulationAsset` through the table it holds, and after a reload it reads the old version until the new table is set (`tests/baseline.rs`). A kernel reading it through `Ctx::assets()` needs a world that runs a system, which is a simulation test and so `[harness]` work: that part of the `docs/verification.md` item on `Ctx::assets` stays open |
| Tracing | A capturing subscriber sees the spans and events of the table with their fields, `silo.load` a root span with the read's `io.read` inside it, nothing for a request that does nothing, and one `warn` per recorded failure, read once every `silo.load` span has closed, since a step's events follow its release of the lock (`tests/spans.rs`; the `warn` of a damaged asset also in `tests/reads.rs`) |
