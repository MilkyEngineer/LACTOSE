# lactose-asset-api

The asset interface: what every crate that defines, cooks, loads or reads an asset agrees on,
and what the code that drives streaming asks of a store. The store behind it is SILO
(`lactose-asset`).

| | |
|---|---|
| Tier | foundation |
| Determinism boundary | outside; boundary crates may use its types (architecture section 8.2), so its `clippy.toml` carries the boundary's bans on files, the environment, subprocesses, the network and the standard library's thread creation; the conformance suite's one threaded check lifts the thread ban on its one item, and the `conformance` feature that compiles the suite is library code that `[dev_only_features]` in `crate-tiers.toml` holds to dev-dependency edges, which `cargo xtask tiers` checks |
| Unsafe | none, `#![forbid(unsafe_code)]`. `AssetRef<T>` is plain data through `lactose_core::typed_plain_data!`, whose `unsafe impl`s are justified in `crates/core/SAFETY.md` |

**Status: implemented**, the residency amendment (D173) whole, with its rules of a hold's own
loads, of the dependencies a set lacks, of the ask at a step's end and of the order of a
call's asks (amended with D175), which both stores keep ("Residency", "What a store
charges").

Amending a signature is allowed in the change that needs it. Say so in the change description
and list what changed, because `ecs`, `sim`, `bundle`, `asset`, `app`, the renderer and the
cooker are written against this surface.

## Surface

| Item | Purpose |
|---|---|
| `AssetId` | Stable identity: xxh64 of the declared asset name. Zero is `AssetId::NONE` |
| `AssetRef<T>` | The typed reference field components hold. An `AssetId` in memory |
| `Asset`, `AssetKind` | An asset type, its stable kind key and its cooked format version |
| `SimulationAsset` | Marks the kinds the simulation may read |
| `AssetVersion` | One published version of an asset: a hash of its cooked header and bytes |
| `VersionTable` | The versions one region sees. Sorted, comparable, hashable |
| `AssetSet` | The assets a region declares. Sorted. `lactose-bundle` embeds it in a baseline |
| `AssetHandle<T>`, `UntypedHandle` | Shared ownership of one published version's content. `UntypedHandle::from_index` makes the index-only form, for a kind the binary has no loader for; `is_index_only` tells the two apart |
| `PinnedTable` | A version table plus a handle to everything in it: how boundary code reads assets. `handles` lends the handles as one slice in ascending `AssetId` order, which is how a region's set is handed on whole. `pin` asks the store, through `PublishedAssets::pin_table`, and fails with `InvalidData` an answer that pins another table; `from_handles` is how a store builds one from a single reading of its own state |
| `Processor`, `Loader`, `ErasedLoader` | Source to cooked bytes, and cooked bytes to a runtime asset. `ErasedLoader::load` checks the version and decodes in one call; `load_checked` decodes content a `VersionCheck` has verified |
| `VersionCheck`, `CheckedVersion` | The version check fed in pieces, and the proof it ends with |
| `CookedAsset`, `CookedHeader` | A processor's output, and the part of it a pack index records |
| `PublishedAssets` | The `dyn` resource a boundary world receives: request and lookup by exact version. `pin_table` is provided: one `get` for each entry, which a store with a published state overrides to read that state once for the whole table |
| `AssetCatalog` | The `dyn` resource code outside the boundary receives: adds newest, `resolve` and `generation` |
| `AssetResidency` | The `dyn` resource the streaming driver receives: `hold`, `hold_table` (D201), `pinned`, `release`, `unload`, `set_budgets`, `stats`. A catalogue too |
| `HoldId` | The name of one hold, on a set or on a table. Process-local, never persisted, never a key of anything inside the boundary |
| `Readiness<T>`, `AssetFailure` | The values that cross the store |
| `LoadPriority` | The order in which waiting loads start |
| `MemoryBudget`, `IoBudget`, `Budgets` | The two limits a store applies, in bytes: what is resident and accepted, and what is in flight |
| `ResidencyStats` | What a store charges, has refused, has started, has cancelled and has unloaded, and what cancelled loads left running, as one reading |
| `conformance` (feature) | The suite every store must pass: `Harness` and `run` for the two earlier traits, `ResidencyHarness` and `run_residency` for the third; and `ReferenceStore` |

Nothing is hidden: the crate has no `#[doc(hidden)]` item. What a `VersionCheck` holds is
private and changes with its implementation.

## What each consumer needs

This is the list the surface was decided against. Each row says what the consumer needs and
what gives it, with no workaround.

| Consumer | Needs | Gets |
|---|---|---|
| `residency-impl` (`lactose-asset`, and this crate's reference store) | Every rule as a sentence a test can fail | "Behaviour the signatures cannot express" and "What holds each rule" |
| `stream-design`, `stream-impl`: the streaming driver in `lactose-app` | To keep a region's set resident at a priority that follows its anchor; to learn when the set is published, as one table it can journal and pin; to let the set go when the region unloads; a refusal as a value and a counter; row 132's pin | `hold(set, priority)` and its `HoldId`, which the driver keeps in its own map under the `RegionId`. `pinned(hold)`: `Ready` carries the `PinnedTable`, whose `table()` is what `TickInput::assets` journals and whose handles need no second trip to the store, so the pin that replaces `Cooked::pin` cannot lose a race with an unloading. `release(hold)`. A second hold at the new priority, then a release of the first, to follow the anchor. `Readiness::Failed(AssetFailure)` from `pinned`, with `ErrorKind::ResourceExhausted` for a budget's refusal, which is the failure that reaches both ends; `ResidencyStats` for the counters. `RegionBaseline::lookup` in `lactose-asset` takes the catalogue a `&dyn AssetResidency` coerces to |
| The renderer's entry for a region (`Renderer::admit`, `Renderer::release`, branch `scene-design`) | A region's assets whole, as the store pinned them, without naming the store; and no promise extracted from it at a release | `PinnedTable::handles()`: the slice `RegionArrival::assets` borrows. "A region's set reaching a renderer and leaving it" |
| `client-worlds`: a client's two worlds in `lactose-app` (D201) | To keep resident exactly the versions a table it was sent names, for as long as it shows the region, and to let them go when the region leaves, with two regions that name one version each letting go by itself; to retry a region's failed content once and tell the retry's failure from the one before it | `hold_table(table, priority)` and its `HoldId`, one for each region and each try, which the client keeps under the `RegionId`; `pinned(hold)`, which is `Pending` while the hold's retry is in flight and never the failure before it; `release(hold)`. It places no claim, so it counts none and never calls `unload`. The region's baseline, which is one content-addressed asset and in no table, it holds as a set of one. "Residency", *A hold on a table* |
| `io-measure` (rows 127 and 129) | To vary the pool and the bound on loads in flight independently, and read the peak | `IoBudget::in_flight_bytes` through `set_budgets`; `ResidencyStats::in_flight_peak`. `lactose-io` is unchanged: its queue stays first in, first out, and a request carries no priority, since the store submits a read only when the window admits its load |
| The directory watch, at milestone 5 (rows 139 and 143) | A superseded version to leave memory, and a replaced pack to leave the mount order and close | A hold keeps the current version only, so a re-cooked asset's old version is unloaded in the step that makes the new one current, unless a request claimed it; `unload` withdraws a claim. `Store::retire` in `lactose-asset`. Cooked packs may overlap, so replacing a set of them with no shadowed version named in between may need a primitive on `lactose-asset` that replaces a set in one step, which the watch owes (`crates/asset/README.md`, "Retiring a pack") |
| `budgets` (row 138; plan decision 5.14) | Each streaming budget as a number it can set, a refusal that is a value and a counter, a test that provokes it, and the peaks to choose the number from | `Budgets` through `set_budgets`; `ResourceExhausted`; `refused_resident` and `refused_in_flight`; `charged_peak` and `in_flight_peak`; the checks `the_resident_budget_refuses_a_load` and `a_load_larger_than_the_window_is_refused`. The count of regions resident at once is the driver's own budget, over its holds. The numbers are `Budgets::STREAMED` (D194) |
| The headless binary (plan decision 5.11) | To resolve and pin a region's set that names meshes and textures, with no renderer linked and no art read | A kind with no loader is published from the index: `resolve` and `pinned` are `Ready`, the entry is an index-only handle, nothing is read and nothing is charged |
| `ecs`, `sim`, `bundle`, `persist`, `anim`, the binaries and tests that implement `PublishedAssets` | To build unchanged | The two earlier traits gain no required method: `PublishedAssets::pin_table` is provided, and its body makes the lookups `PinnedTable::pin` made before. A store that does not implement `AssetResidency` unloads nothing |

## Behaviour the signatures cannot express

Every sentence here is one a dependent crate may rely on and a store must meet. Where a rule
belongs to one type, its doc comment states it too; this section is the whole.

### Identity, versions and dependencies

**Identity.** An `AssetId` is the hash of a name, like `ComponentKey`. RICOTTA checks every
name it publishes for collisions, in the same pass that builds the pack index, and treats zero
as taken. Kind names are checked where loaders are registered.

**Versions are content hashes.** `CookedHeader::version_of` hashes the cooked header and
bytes, so `(AssetId, AssetVersion)` names the same content on the server, on every client, in
a replay and after any number of cooks, and no cook keeps a ledger. A store verifies the hash
of what it reads, with `ErasedLoader::load` or with a `VersionCheck`; a mismatch is a failure
value. Versions have no order. "Newest" and "current" mean the version a store's pack index
names at the moment, which may be one that was current before.

**Dependencies are by `AssetId`, not by version.** A loaded asset keeps `AssetRef`s to its
dependencies and the reader resolves them through its own table. A loader is therefore a
plain function over decompressed bytes and never receives another asset.

### Three traits, and who holds what

`PublishedAssets` answers only what `(AssetId, AssetVersion)` fixes. `AssetCatalog` adds what
depends on load timing. `AssetResidency` adds how long a published version stays. `app` hands
a boundary world the first, code outside the boundary the second, and its streaming driver
the third; a `&dyn AssetResidency` coerces to a `&dyn AssetCatalog`, and that to a
`&dyn PublishedAssets`.

| Holder | Holds | Sees |
|---|---|---|
| A component | `AssetRef<T>` | nothing by itself; it is an ID |
| A region | `VersionTable`, and the `PinnedTable` pinned from it | exactly the table's versions, until the table is replaced at the input sync point |
| A system inside the boundary | `&T` borrowed from its region's `PinnedTable`, for `T: SimulationAsset` | the pinned version; it has no way to name "newest" |
| Code outside the boundary | `AssetHandle<T>` from `AssetCatalog::newest_typed` | the version that was current when it asked; it asks again to see a reload |
| The streaming driver | a `HoldId` for each region's set | the set's table when it is published, from `pinned` |

- `AssetHandle<T>` is the loaded-asset handle. It is `Arc`-backed: the content of its version
  stays in memory, unchanged, while any handle or pinned table refers to it.
- A handle keeps content. It does not keep the store answering: a store that unloads a
  version stops answering `get` with it whoever has handles, and the handles read as before.
  Only a standing request or a hold keeps a version resident ("Residency").
- `lactose_core::Handle<T>` is not used for assets. It is an index that needs a borrow of the
  table that issued it, and a `dyn` store shared between threads cannot lend `&T` out of a
  table it is concurrently publishing into. A store is free to use `HandleTable` internally.
- An `AssetHandle` holds a pointer, so it cannot be a component field. The compiler enforces
  that half of the policy.

**Simulation assets.** `PinnedTable::get` is bounded on `SimulationAsset`. Implementing the
marker promises that the kind's loader is a pure decoder of its bytes, bit-identical on every
host, or lives in a boundary crate: loaders run outside the boundary, and what such a loader
returns is simulation input. `cargo xtask boundary` checks the promise by name (D99's
addendum).

### Loading and answers

Lookups never start a load and never block. `request`, `request_newest`, `hold` and
`hold_table` ask for loads; the answer to a later lookup is `Ready`, `Pending` or `Failed`.
An answer changes only
when a load ends, when a published version becomes current, or when a version is unloaded,
and `AssetCatalog::generation` moves in the same step (D136): a change of the pack index, a
call that accepts a load, a load in flight and a load cancelled change none, so a failure
stays the answer until a later load's outcome replaces it. A caller that retries a failure
waits for the generation to move and looks again. Every retry ends in a move, a failed one
too, so a caller retries on a decision and never on every move. One answer is not the
recorded failure meanwhile: `pinned(hold)` is `Pending` where `resolve` of the hold's set
then `pin` would answer `Failed` and a load of the hold's own is in flight for an asset the
set lacks ("Residency", *A hold's own loads*), so a caller that retries through a new hold
reads the outcome of its retry and never the failure that made it ask. `AssetId::NONE` names
no asset in any store: a request for it does nothing and a lookup of it is `Failed` with
`NotFound`.

`Pending` is the answer for what nobody asked for, for what is loading for the first time,
for a version a store has unloaded, and for one whose load was cancelled before any load of
it had ended. An asset whose current version was unloaded has none: `newest` of it is
`Pending`, or the failure its rule gives if a load of a version the index named has failed
since the unloaded one was published. An asset that a change of the index leaves named by
no version, with no current version, while a load of the version it named is in flight, is
not `Pending`: `newest` of it is `Failed` with `NotFound` from the step of that change, as
`request_newest` would record, whatever wanted the load; a load that a claim keeps going
then ends as an answer for `get` alone.

**What the store decides.** Which loads a store starts beyond the ones a request or a hold
names: whether and when it reloads an asset whose newest version was asked for once the
index names another, and whether it goes on to an asset's other dependencies once one has
failed. The failure a load reports is the same in every store, for an index that does not
change while the load is in flight: the kind of its first failing dependency in ascending
`AssetId` order, before any failure of its own.

**Failure.** A missing or failed asset is an `AssetFailure { id, version, kind }`: plain
comparable data that reuses `lactose_core::ErrorKind`, with a fixed 17-byte encoding
(`to_bytes`, `from_bytes`) for the journal and the wire. `sim` stamps it with a tick to make
the event of architecture section 14. It converts into `lactose_core::Error`. A budget's
refusal is one of these, with `ErrorKind::ResourceExhausted`, and is retried like any other.

### A kind with no loader

A version whose kind the store has no loader for is published from the store's index alone
(plan decision 5.11). Its handle is index-only: it carries the identity, the version and the
kind the index records, and no content. None of its bytes is read, so its content is not
hashed and its cooked format version is not looked at. In every other respect it is a
published version: its declared dependencies are published first, a failed dependency fails
it, it is current, `resolve` and `pinned` name it, a hold keeps it and a release unloads it.
Its size is zero.

A read of it fails where it is made. `UntypedHandle::downcast`, `get_typed`, `newest_typed`
and `PinnedTable::get` fail with `Unsupported` for the kind the index records, which is where
a binary that lacks a loader it needs finds out, and with `InvalidData` for any other kind,
as for a loaded asset. Nothing fails earlier: a region whose set names art resolves on a
server that links no renderer.

### Residency

The words, as `AssetResidency`'s doc comment defines them.

- A published version is **resident** while the store answers `get` with it.
- A **standing claim** is what a `request` or a `request_newest` places: on the version it
  names (for the newest, the version the index names at the call), whether the call starts a
  load or finds the version resident; on every dependency's version a load accepted for it
  brings in; and on every version the store later loads by itself for an asset the request
  follows. It lasts for the store's life or until `unload` names its version.
- A **live hold** is one taken and not released. One on a set (`hold`) keeps the current
  version of each member of its set, and no other version. One on a table (`hold_table`)
  keeps each version its table names, current or not, and no other (*A hold on a table*).
- A **dependant** keeps its dependencies: a kept version that is resident and current, and a
  wanted load in flight, each keep the current version of every dependency they declare.
- A version is **kept** while a claim, a hold or a dependant keeps it. Keeping starts from
  claims and holds alone: versions that keep only one another, as later versions of two
  assets can come to, are kept by nothing.
- A version that nothing keeps is **unloaded** in the step that ends its last keeping.
- A load in flight is **wanted** while a claim is on its version, while it loads the version
  the index names for a member of a live hold, while it loads a version a live hold's table
  names, or while a wanted load or a kept resident current version declares its asset and it
  loads the version the index names for that asset. A load that nothing wants is
  **cancelled** in the step that ends its last wanting,
  and what a change of the index renames is asked for again ("Renaming").
- A store **accepts** a load in the step of the call that asks for it, a dependency's in the
  step that accepts its dependant's. A load **starts** when the store lets it
  into the window, and **ends** when it is published, fails, is refused or is cancelled.
  Every accepted load ends, and nothing waits on a cancelled load: a dependant that waited
  for one waits for its replacement ("Renaming") or is cancelled with it.

**Unloading.** After the step, `get` of the version is `Pending`; if it was its asset's
current version the asset has none; the generation has moved, in that step; the version
counts in `ResidencyStats::unloaded`. Recorded failures are untouched, and so is every answer
for another version or another asset. Asking for the version again loads it again. The store
keeps nothing of what it unloaded. Content is dropped by one of two things only: the step's
own effects, which drop the store's references, and the published states that held it, after
the store's lock and every slot are let go and before the call that made the step returns; or
the last handle or pinned table that refers to it, on the thread that drops that, when one
outlives the step. A lookup drops nothing but what it hands its caller ("Lookups and steps").

**Cancelling.** A load that has not started never starts: nothing of it is read and its
loader never runs. One that has started may run to the end of its loader's call, and its
result is dropped. Either way it publishes nothing and records nothing, the answers for its
version stay what they were before it was accepted, the generation does not move, what it
charged is given back in the step, and it counts in `ResidencyStats::cancelled`. A cancelled
load can be asked for again.

**Renaming.** Once the index names another version of an asset, a load of it is no longer
wanted as the load of the version the index names, for a member of a live hold or for a
dependency of a wanted load or a kept version; a load that was wanted only so is cancelled in
the step that renames it. In that step, for each live hold and each wanted load or kept
version that so wanted a load of the asset, the store asks for the asset again, as
`request_newest` does at that load's priority, and places no claim: it accepts the load of the
newly named version, wanted on the same terms as the old one; or makes that version current,
if it is published; or, if the index names no version and the asset has no current version,
records the failure `request_newest` records, which moves the generation. A load a claim also
wants is not cancelled and goes on, and the store asks again all the same: the claim is on
the old version, and the hold or the dependant follows the new one. A dependant that waited
for the renamed load waits for its replacement, and fails with the replacement's failure as
with any dependency's. So a hold whose load was renamed still ends in a move of the
generation, and every accepted load ends. A hold on a table is outside this rule: it wants
the load of each version its table names whatever the index comes to name, and nothing is
asked for again on its account (*A hold on a table*).

**What a set reaches (amended with D175).** A set **reaches** its members, and every
dependency that the current version of an asset it reaches declares. It **lacks** each asset
it reaches that has no current version. A member is lacked until a version of it is current.
A dependency is lacked where a version was made current without it, which is the case of a
version that stayed resident by a claim while another was current, whose dependency was
unloaded meanwhile, and that a `request_newest`, a hold or a change of the index then made
current again. `resolve` answers for what a set lacks, members first:

1. `Failed`, with the failure of the lowest `AssetId` among the members whose `newest` is
   `Failed`;
2. otherwise `Pending`, if the set lacks a member;
3. otherwise, if the set lacks a dependency, `Failed` with the failure of the lowest
   `AssetId` among the lacked dependencies whose `newest` is `Failed`, and `Pending` if
   `newest` is `Failed` for none of them;
4. otherwise `Ready`, with the current version of everything the set reaches.

The `Failed` of the third answer is the amendment's, and no other answer moves. Before it a
lacked dependency was `Pending` whatever had become of its load. So a set whose member was
made current again, and whose dependency's load then failed, was `Pending` for good: no
lookup named the failure, and no hold asked again, the member being current. A load in
flight changes none of the four, as it changes no answer. A caller with no hold retries the
third answer's failure with `request_newest` of the asset it names.

**A hold.** `hold` does for every member of its set, in ascending `AssetId` order and in one
step, what `request_newest` does at the hold's priority, the failure recorded for a member the
index does not name included, and places no claim. In the same step it then does the same
for each dependency its set lacks, the lowest `AssetId` first, until the set lacks none the
step has not asked for (amended with D175): a member the step found current, or made
current, may be current without a dependency (*What a set reaches*). Each of those asks is
made whole before the next is chosen: what `request_newest` of the asset asks for in turn,
its own dependencies among them, comes before the step looks again at what the set lacks
and takes the lowest dependency it has not asked for. Under a budget the order in which
loads are accepted decides which of them is refused, so this is one order in every store.
So at the end of a hold's step every asset its set lacks has a load in flight or a failure
that step recorded for the version the index names for it, or for the asset where the index
names none. A hold never fails and may be empty. Its name is never given twice by one
store. A hold follows its set: when another version of a member or of a dependency becomes
current, the hold keeps that one and not the one it replaced, in the same step.
`pinned(hold)` is what `resolve` of the set followed by `PinnedTable::pin` would answer if
no step could come between them: `Failed` and `Pending` by `resolve`'s rule, otherwise
`Ready`, and the same answer while the generation is unchanged. It differs in one case, *A
hold's own loads* below: it is `Pending` where `resolve` of the hold's set then `pin` would
answer `Failed` and a load of the hold's own is in flight for an asset the set lacks. `None`
means the name is not a live hold of this store. `release` of such a name is `NotFound` and
changes nothing.

**The ask at a step's end (amended with D175).** A hold's set **comes to lack** an asset in
a step when it lacks the asset at the end of that step and did not lack it at the end of
the step before; in the step that takes the hold it comes to lack every asset it lacks at
that step's end. At the end of every step the store asks for each asset that a live hold's
set has come to lack in that step and that has neither a load in flight as the load of the
version the index names for it nor a failure that step recorded for the version the index
names for it, or for the asset where the index names none. It asks as a hold's step asks
for a dependency: it does what `request_newest` does, at the highest priority among the
live holds whose sets lack the asset, and places no claim. It takes the lowest such
`AssetId` first, whichever holds lack it, makes that ask whole, and looks again, until no
such asset is left. The asks are part of the step, and so is whatever they make current or
end: where an ask lets a load that waited be published in the same step, the store looks
again after it, and the step ends after the last look. So what an ask accepts for the asset
is in flight at the step's end, and is the own load of every hold whose set came to lack
the asset in that step (*A hold's own loads*); and at the end of every step, each asset a
live hold's set came to lack in it has a load in flight or a failure that step recorded for
the version the index names for it, or for the asset where the index names none, as *A
hold* says of a hold's own step. The order is one over all the holds: it takes nothing from
their names or from the order they were taken in.

The ask is for what no call asks for. A step asks for the dependencies of a version it
makes current, and not for what a dependency that is current lacks in turn; a hold's own
step goes on to those (*A hold*), and only for what its set reaches at that step. So a set
can come to lack an asset in a step that accepts no load of it, finds none in flight and
records no failure for it: an asset the set comes to reach through a dependency that was
already current without it (*What a set reaches*). The publication of a load the hold
waited for can be such a step, and so can a version made current again. Without the ask the
hold would answer with the failure recorded for that asset, which can be older than the
hold, with nothing in flight, for good; and so would a hold taken after the first was
released, whose set reaches the asset only once its member is published again. An asset
with a failure that the step itself recorded for the version the index names for it, or for
the asset where the index names none, is not asked for a second time in that step: the hold
answers that failure, and a caller retries it as any other. That is the failure `newest`
answers, and a store keeps its record of the step's failures where it records that one: the
failure of a version the index does not name is not in the record and stops no ask, whoever
asked for that version.

**A hold's own loads (amended with D175).** A load is a hold's **own** when, at the end of
the step that took the hold, it was in flight as the load of the version the index names for
an asset the hold's set lacked, whether that step accepted it or found it in flight. So is a
load accepted or found in flight, in any later step, for an asset the hold's set comes to
lack in that step: the load that is in flight at the end of that step as the load of the
version the index names for the asset, whoever's step it is. A load stops being the hold's
own when the index renames it, and the load of the newly named version, where the store
accepts it or finds it in flight in that step on the hold's account, is the hold's own in
its place. A store **renews** a load when it ends the load failed and, in the same step,
accepts another load of the same version in its place. The load that renews one of the
hold's own is the hold's own in its place. No other load accepted after the hold's step is
the hold's own, whoever asked for it.

`pinned(hold)` is `Pending` where `resolve` of the hold's set then `pin` would answer
`Failed` and a load of the hold's own is in flight for an asset the set lacks. In every
other case it is what `resolve` then `pin` would answer.

`newest`, `get` and `resolve` are not masked so: a load in flight changes none of them, and
each keeps the failure recorded before. `pinned` decides both parts from one published
state, so no step comes between them. The dependencies of a member's load need no word of
their own: that load is the hold's own, and it ends only after theirs. The rule's second
sentence is for a version made current after the hold's step, by a change of the index or
by another call's `request_newest` or hold. The store asks for each dependency of that
version that has no current version (both stores do, from D173's bodies), the hold's set
comes to lack it in that step, and the load that step accepts or finds in flight is the
hold's own. It is also for an asset the set comes to lack with no call asking for it, whose
load the ask at that step's end accepts (*The ask at a step's end*). So the hold is
`Pending` while that load is in flight, whatever failure was recorded for the dependency
before, and then answers with its outcome. A version that a renaming makes current is one
case of it, which is why the third sentence names the newly named version's load and
nothing of its dependencies. The sentence on a renewal is for a failure the store is itself
retrying. `lactose-asset` renews a load whose version a mount gave a source with another
header while the load was in flight (`crates/asset/README.md`, "Mounting"); the reference
store renews nothing. The renewed load's failure is recorded, moves the generation, and is
what `newest` and `resolve` answer until the renewal ends. The hold waited for the one load
and waits for the other: it is `Pending` through both, and then answers with the renewal's
outcome. Four things follow, and a caller may rely on each.

- *A retry is never answered with the failure before it.* A hold's step asks again for
  every member and every dependency its set lacks (*A hold*): it accepts the retry, finds
  it in flight, or records the retry's own failure there. What its set comes to lack in a
  later step has a load in flight or a failure that step recorded for the version the index
  names for it, or for the asset where the index names none: the ask at that step's end
  asks for whatever has neither (*The ask at a step's end*). So a hold taken after a
  failure is `Pending` from its first look until the last of those loads has ended, and
  then answers with their outcome. Where it answers `Failed`, the failure is never one
  recorded before its own step.
- *A `Failed` from `pinned` is the outcome of the hold's own loads.* When `pinned` is
  `Failed`, no load of the hold's own is in flight for an asset the set lacks, and every
  member the set lacks has a recorded failure, so `newest` is `Pending` for no member. The
  hold's step accepts a load for such a member, finds one in flight or records a failure; a
  member's load ends by a publication or a recorded failure; and a renaming accepts the
  replacement, finds it in flight, makes a version current or records a failure. The same
  holds of each dependency the set lacked at the end of the hold's step, and of each it
  comes to lack later: where the step in which it comes to lack one accepts no load of the
  version the index names for it, finds none in flight and records no failure for that
  version, or for the asset where the index names none, the ask at that step's end does one
  of the three (*The ask at a step's end*). A failure the store is retrying by a renewal is
  not such an outcome yet: the renewal is the hold's own, and the hold is `Pending` until it
  ends.
- *The answer of a live hold still changes only with the generation.* What `resolve` then
  `pin` would answer changes only with it, so what is left to show is that a hold neither
  gains nor loses its last own load in flight for a lacked asset while the generation
  stands. A hold gains an own load in its own step, in a later step in which its set comes
  to lack an asset, or in place of one that the index renames or the store renews. One ends
  by a publication, a recorded failure or a refusal, each of which moves the generation; a
  renewal is accepted in the step that records the renewed load's failure, so the hold has
  an own load in flight before that step and after it. While
  the set lacks its asset the hold wants it, so it is cancelled only in a step in which the
  index renames it. That step ends its being the hold's own whether or not a claim keeps it
  going, and either accepts or finds a load that is the hold's own in its place, which
  leaves the hold `Pending`, or makes a version current or records a failure, which moves
  the generation. And a set comes to lack an asset, or stops lacking one, only where a
  version becomes current or is unloaded, which moves the generation too. The ask at a
  step's end is made only in such a step: what a set lacks in its hold's own step that step
  has asked for, unless a version became current after its asks. It asks for an asset once
  in a step at most. And a failure it records leaves the asset lacked as it was, and not
  lacked anew, so the ask is not made again while nothing else changes.
- *A later call's retry does not change an earlier hold's answer.* A hold that answered
  `Failed` goes on answering it while a retry accepted after its step is in flight, though it
  wants that load as any live hold on the member does, and takes the retry's outcome when the
  generation moves. So two holds on one set can answer differently at one generation, each
  for its own loads, and the rule that a live hold's answer changes only with the generation
  has no exception: accepting a load moves nothing, and changes no hold's answer. Nor does
  the renewal of such a retry: it takes the place of a load that was not the hold's own, and
  is not the hold's own.

No case is left outside the four. The one that the rule's second sentence does not reach by
itself, an asset the set comes to lack in a step in which no call asks for it, is closed by
the ask at that step's end (*The ask at a step's end*): the load it accepts is in flight at
the end of that step and is the hold's own by that sentence, and a refusal it meets is a
failure that step recorded for the version the index names for the asset. It takes a
version left current without a dependency whose load then failed, and so an index that
changed under the store.

Both stores keep these rules. Each keeps a hold's own loads beside the hold, takes a load
out of them when it ends or the index renames it, and hands the renamed load's place to the
load of the newly named version. `lactose-asset`, which alone renews, hands a renewed load's
place to its renewal, and publishes a hold's own loads with its set, so `pinned` reads both
from one published state. Each keeps, for the step under way, what it
has asked for and the failures it recorded where `newest` answers them, and at the step's
end looks at what each live hold's set lacks against what it lacked at the end of the step
before. The reference store walks every hold's reach again at each step's end;
`lactose-asset` follows into each hold's reach only the changes the step made to current
versions: none for a version replaced by one that declares the same dependencies, an
extension from what it adds for one replaced by a version that declares more, and a walk
again whole only of a hold that reached a version which was unloaded or replaced by one
that does not declare all it did ("What holds each rule" names the check).

**A hold on a table (D201).** `hold_table(table, priority)` takes a hold on exact versions
and returns its name. It is for a caller that is given a region's table and lets the region
go again, which a client is: its server names the versions, and no version it shows may be
one its own index chose. What the store's index still decides for such a hold is a limit
(*What a table hold does not pin*, below).

- *Its step.* In one step, for every entry of the table in ascending `AssetId` order, it
  does what `request` of the entry does at the hold's priority, the retry of a version that
  failed and the asks for its dependencies in the order of a call's asks included, and
  places no claim. Taking one never fails, and the table may be empty: such a hold keeps
  nothing, is still a hold, and is `Ready` with the empty table.
- *What it keeps and wants.* While it is live it keeps each version its table names,
  whichever load published it and whether or not it is current, and it wants the load of
  each. A version it keeps, or a load it wants, keeps the current version of what it
  declares exactly as a dependant does in the words above: a kept version only while it is
  resident and current. So a caller that needs a dependency at an exact version, whatever
  the index names, has it in the table, as a table `resolve` gave has: that one names the
  current version of everything its set reached.
- *What it does not follow.* It has no set, so it reaches nothing and lacks nothing: the ask
  at a step's end is never made on its account, a change of the index renames none of its
  entries' loads, and the store asks for nothing again for it ("Renaming"). It follows
  nothing, neither the assets its table names nor what their versions declare: a store
  that asks again for what it follows when its index changes, as `lactose-asset` does at
  a mount and at a retirement, asks for nothing on a table hold's account. The table it
  was given is its table for as long as it is live. The dependencies of its loads follow
  the index, as those of every wanted load do.
- *What a table hold does not pin.* The versions its loads wait for. A load of an entry
  waits for what the entry's version declares at the versions the store's own index
  names, as every load does, and not at the versions the table names for those assets. So
  with a table of A at version 1 and D at version 1, where A declares D and the index
  names D at version 2, a failure of D at version 2, a budget's refusal among them, fails
  the load of A at version 1 while D at version 1 is resident and kept, and a hold taken
  to retry fails the same way for as long as the index names that version. The limit is
  of loads: an entry that is published already is kept as it is. It needs the store's
  index to name, for something an entry declares, another version than the table does. A
  client's cooked data are its server's at the handshake (`crates/app/README.md`, "The
  session"), so it is first met where a program mounts a pack after its start, which none
  does before milestone 5.
- *Its own loads.* A load is the hold's **own** when, at the end of the step that took the
  hold, it was in flight as the load of a version the table names, whether that step
  accepted it or found it in flight. The load that renews one of its own is its own in that
  one's place. No other load is, whoever asked for it and whenever.
- *Its answer.* `pinned(hold)` is what `PinnedTable::pin` of the hold's table would answer,
  read from one published state, and `Pending` where that is `Failed` and a load of the
  hold's own is in flight. So it is `Ready` once every version the table names is
  published, and stays so, since the hold keeps each. A `Failed` is the outcome of every
  load the hold waited for, and never carries a failure recorded before the hold's own
  step: for each entry that step found the version published, accepted a load of it, found
  one in flight, or recorded a failure of its own, a refusal among them. `get` and `pin` of
  the table are not masked so, and keep the failure recorded before.
- *Its answer and the generation.* While the generation is unchanged and the hold is live
  the answer is the same. An own load ends by a publication, a recorded failure or a
  refusal, each of which moves the generation; a renewal takes its place in the step that
  ends it; nothing cancels a load a live hold wants; and nothing unloads a version one
  keeps. A retry another call makes after the hold's step is not the hold's own: the hold
  goes on answering `Failed` while it is in flight and takes its outcome when the
  generation moves, as a hold on a set does.
- *Two holds on one table, and a hold of each kind.* A second hold on the same table asks
  again and retries what failed, and is `Pending` until that retry ends; the first is then
  released with nothing unloaded or cancelled that the second keeps or wants. That is how
  a caller retries, and how it changes a priority. A hold on a set and a hold on a table
  share what both keep: a version is loaded once and charged once, and stays until the last
  hold that keeps it is released. `release` ends either kind, `None` and `NotFound` mean
  the same of either, and `ResidencyStats::holds` counts both.

Why a hold and not requests. A caller that requests a table's entries by exact version
cannot retry and read the retry: `get` answers the failure recorded before until the retry
ends, the generation moves for any load's end, a failure carries no mark of which load it
was, and no call removes one. So after a retry such a caller cannot tell a second failure
from the first still standing. Its claims are also not counted, so two regions that name
one version must be counted by the caller before either calls `unload`. The hold answers
both: its `Pending` is its own retry, and its release lets go what no other hold keeps.

**Two holds on one set.** A second hold shares what the first loaded: a version is loaded
once and charged once, and stays until the last hold that keeps it is released. A second
hold is also how a caller asks again: it retries what failed, and is `Pending` until that
retry ends (*A hold's own loads*); it asks for a version the index has come to name; and at a
higher priority it raises the waiting loads both want. A release
takes back what its hold raised. So a caller re-prioritises, or retries, by taking the new
hold and then releasing the old one, and nothing the new hold keeps or wants is unloaded or
cancelled in between.

**A request and a hold together.** A `request` of a version that is published or loading for
a hold alone makes it stay when the hold is released. `unload` withdraws the claim on one
version and nothing else: a version a hold or a dependant keeps stays, the load of one a
hold wants goes on, and whether the asset is followed does not change.

**A pinned table and the store.** A `PinnedTable` reads without the store, whatever the store
unloads afterwards. A table `pinned` gave pins again through `PinnedTable::pin` for as long
as its hold is live and no step has made another version of one of its entries current; a
caller that must not lose that race hands on the `PinnedTable` it was given.

**A table a caller was given.** A caller that is given a region's table and lets the region
go again, a client, takes a hold on the table (*A hold on a table*), reads the region's
content through `pinned` of it, and releases it when the region leaves. It places no claim.
A caller that is given a table and unloads nothing, a replay, requests each entry by exact
version and pins the table, as before. Each request is a standing claim, and claims are not
counted: a caller with two regions that name one version withdraws it with `unload` only
when neither names it, which is the count the hold spares the first kind of caller.

### What a store charges

Both budgets are in one unit. The **size** of a version is the length of its cooked bytes as
a loader is handed them, which a store knows from its index before it reads anything. An
index-only version has size zero. A store starts with `Budgets::UNBOUNDED`, under which it
behaves as a store without budgets.

**The memory budget.** A store charges the size of every resident version and of every load
it has accepted that has not ended; a version is charged once however many keep it. A load
whose size would take the charge past `MemoryBudget::resident_bytes` is refused where it is
accepted: it ends there, failed with `ResourceExhausted`, with nothing read and no loader
run, and it counts in `refused_resident`. The failure is recorded like any other: it is the
answer of `get`, `newest`, `resolve` and `pinned`, a dependant fails with it, nothing retries
it by itself, and asking again retries it, as a request does, a hold's step, and the ask at
the end of a step in which a live hold's set comes to lack the asset ("Residency", *The ask
at a step's end*). A store unloads nothing to make room. Which of two loads is refused is
settled by the order of the calls that ask, never by priority. The charge follows residency
and nothing else: content that only a handle keeps alive after its version was unloaded is
not charged.

**The order of a call's asks (amended with D175).** Where a call asks for dependencies of a
version, it asks for them in ascending `AssetId` order and makes each ask whole, with that
dependency's own dependencies in the same order, before the next. That is so whether the
call accepts the version's load or makes the version current, and for every call that asks:
`request`, `request_newest`, each ask of a hold's step, the ask a renaming makes and the
ask at a step's end ("Residency"). So one order runs through a store: the members of a
hold, the dependencies its step asks for, the dependencies of each version asked for, and
the failure a load reports ("Loading and answers", *What the store decides*) are all lowest
first. Where the memory budget has room for some of a version's dependencies and not for
all, that order decides which is refused; and since a store starts loads of one priority in
the order it accepted them (*The order of starts*), it decides which of them starts first.
Whether a store goes on to a version's other dependencies once one has failed is still its
own.

**The window.** A load is in the window from the moment the store starts it, before its read
is submitted, until its loader's call has returned, or until it fails or is cancelled before
that. A load that only waits for its dependencies is outside. A started load that is
cancelled leaves the window at the cancellation, so that the next waiting load can start at
once; what it had begun runs on outside the window: a read already running on an IO thread
to its end, and a loader's call already under way, or the task that would make it, until the
call returns or the task next yields. So the window bounds the loads a store has in flight,
and not the bytes their work holds: those are within the window, plus one loader's call for
each `Background` worker and one read for each IO thread, each at the size of the load it
serves. A loader may be called again for a version while a cancelled call for it still
runs (`Loader`). A store starts a load only while the sizes
in the window, with its own, stay within `IoBudget::in_flight_bytes`. A load larger than the
whole window could never start: it is refused where it is accepted, as the memory budget
refuses, and counts in `refused_in_flight`. The memory budget is applied first, so a load
past both limits is refused by it and counted once.

**The order of starts.** Of the loads that wait to start, the store starts the one of the
highest `LoadPriority` first and, among equals, the one it accepted first. It starts none
ahead of one before it in that order, also not a smaller one that would fit. A load's
priority is the highest among the requests and holds that want it when the store picks, and
a dependency is wanted at its dependant's, a resident current version's as a load's.
Priority decides nothing else.

**Setting the budgets.** The new limits apply to every load accepted or started from that
step on. Nothing is unloaded or cancelled, and nothing started is stopped. A memory limit
below the present charge refuses every later load until releases bring the charge down. A
larger window starts waiting loads in the step. A smaller one refuses, in the step, each
waiting load larger than the whole new window, so that no accepted load waits for ever; the
generation moves with each failure it records and not otherwise.

**The reading.** `stats` is one consistent reading, of the state after some whole step.
`resident_bytes`, `charged_bytes`, `in_flight_bytes`, `holds` and `left_running` are gauges,
which rise and fall with the state; the five counts are of the store's whole life, and the three
peaks are the highest values their gauges have had, and neither ever falls. They change with
steps that leave every other answer alone, so the generation does not say when to read them
again. `left_running` is what no budget sees: a started load that was cancelled has left the
window, and its task has not ended.

### Lookups and steps

Every method of the three traits may be called from any thread, and none waits for IO, for a
load or for a loader.

| Call | Is a | Takes | May wait behind | Called from |
|---|---|---|---|---|
| `get`, `newest`, `resolve`, `generation`, `pinned`, `stats`; the typed forms; `PinnedTable::pin`, through `pin_table`, which reads the state once for the whole table | lookup | a read lock of one of the published state's two slots, tried and never waited for, held for the lookup's read of the state | nothing: a try that fails moves to the other slot, and a lookup tries again only while the step's writer moves between the slots; never a step, a load, IO or a loader | any thread: the frame thread and frame-critical work outside systems, a tick driver at a sync point, a background task. Never a system, which reads through its region's `PinnedTable` |
| `request`, `request_newest`, `hold`, `hold_table`, `release`, `unload`, `set_budgets` | step | the store's lock for the whole step, then each slot's write lock in turn, to put in place the state the step built | another step, whose length follows what it accepts or ends; at a slot, the reads under way there when it marks the slot: at most one answer on each thread that reads | setup and teardown: the driver's background task, a tool, a test, and a frame thread only where no frame deadline holds. Never a system or a frame-critical job |
| A store's own steps: a load's start and its end, and in SILO a mount's indexing and `Store::retire` | step | as a step | another step | the store's background tasks; the watch loop or a tool |
| A read through an `AssetHandle`, an `UntypedHandle` or a `PinnedTable` | neither | nothing | nothing | any thread, systems included |

- A lookup answers from one published state: the state after some whole step. The generation
  and the reading of `stats` are fields of it, so a lookup never sees a change the generation
  does not show, nor the reverse (D136's one linearisation point).
- A step is atomic with respect to every lookup and every other step.
- The published state is held in two slots, each a `std::sync::RwLock` over one `Arc` of it.
  A step, under the store's lock, puts the state it built into the first slot and then into
  the second, each with `mem::replace` under that slot's write lock, held for the exchange
  and no longer, and never both at once; the states it took out are dropped in the step's
  effects, after every lock is let go, so no slot is held across a drop. Each slot carries
  a mark, an `AtomicBool` the writer sets before it waits for that slot's write lock and
  clears once it holds it, both `Relaxed`: the mark carries no data, and what a lookup
  reads is ordered by the lock alone. A lookup passes a slot whose mark it sees set, and
  otherwise `try_read`s it: the first slot, then the second if that try fails, and again
  the first if both fail. It reads the state through the slot's read guard for its whole
  read, clones only the handles it returns, never clones the `Arc` of the state, and never
  waits on a slot. Only a mark seen set and `TryLockError::WouldBlock` are failed tries: a
  poisoned slot is read through `PoisonError::into_inner`, since the state in it is whole,
  every exchange being one assignment.
- A lookup is linearisable. A step takes effect when its writer's release of the first slot
  returns. The writer is the only one that writes, one step at a time, so a try of a slot
  fails only while the writer has marked that slot, waits for it or holds it, or just after,
  for a mark seen late; then the other slot holds the state before the step being written or
  a later one, since the writer clears a mark before it lets the slot go, and every state a
  lookup reads was the latest at some instant within the lookup. Both tries fail only if the
  writer left the slot tried first and reached the other in between, so each round a lookup
  repeats is paid for by a slot write that ended during the lookup, two for each step, and
  steps are made one at a time: a lookup is lock-free, not wait-free, and repeats only while
  steps end around it. A writer preempted inside a slot holds that slot alone, and the other
  answers.
- The cost is the writer's. A step's writer, on a `Background` worker and under the store's
  lock, waits at a slot for the reads under way there when it marks it, and for a read that
  had loaded the mark just before: at most one answer on each thread that reads. Without the
  mark, lookups that overlap from several threads could keep the writer out for as long as
  they overlap, since the standard library's lock, in its futex and its queue forms, does
  not hand the slot to a writer it wakes. A read is one entry, or a table's closure for
  `resolve`, `pinned` and `pin_table`; while the writer waits, other steps wait behind the
  store's lock. A frame thread preempted inside its read holds the writer up for that time,
  and a reader's unlock may make a wake call when the writer waits. Neither is a frame's
  hazard: no lookup waits.
- The two slots are the locks a store puts on the per-frame path, of the class architecture
  section 3 permits there outside systems: held for a constant-time exchange of one
  reference, or for one lookup's read of one state, never across a wait, IO, a loader, the
  dropping of a state or of content, or code a caller supplies. A frame thread only tries
  them; their other holder is a step of the store, on a `Background` worker or a tool's
  thread. D173 proposes the sentence that names them, with the per-frame bound of the
  driver's poll: one `generation` and one `stats`, then one `pinned` for each hold it
  looks at.
- A lookup drops nothing but what it hands its caller. The published state holds the
  handles of the published versions, and the store's own state, under its lock, holds them
  too; a lookup clones the handles it answers with under the slot's read guard and drops no
  state, since it never holds one. So content, and every published state a step replaced,
  is dropped by a step's effects, or by the last handle outside the store.
- Long steps are not split. A driver with a frame deadline makes its steps from a
  `WorkerClass::Background` task and reads the results with lookups;
  `crates/asset/tests/sketch.rs` shows it. A hold or a release of a region's set is such a
  step: its length follows the set's closure, and on a `Background` worker it is one call
  longer than architecture section 5.1's 0.5 ms slice, as a loader's call is (D173). The
  driver takes the step's result, a `HoldId` or a release's `Result`, from the task's
  completion slot with one poll a frame:
  a lock the frame thread takes, not tries, held only to store or take the output or to
  clone the waker, never across a wake, whose other holder is the `Background` worker that
  ends the task, of the class D159 names.
- What is shared between threads: the store's own state under its lock (its index, loads,
  holds, claims, budgets, charges, the loads that wait, and the strong references to
  published content); the published state, immutable, held in its two slots and read
  through their guards; loaders, which are `Send + Sync` and run on background workers
  outside every lock; published content, immutable behind its handles; handles and pinned
  tables, which are `Send + Sync` values; and a task's completion slot, between the worker
  that ends it and the thread that polls it. A `HoldId` is plain data.
- `ReferenceStore` is the one store not held to the second column: it has one lock and no
  workers, so a lookup of it waits for a step. It is for tests.

### A region's set reaching a renderer and leaving it

The store and the renderer never name each other. `lactose-app`'s driver names both, and what
passes between them is this crate's `UntypedHandle`.

1. The driver takes a hold on the region's `AssetSet`.
2. The driver asks `pinned(hold)` once when it records the hold, and again whenever the
   generation moves. The first look is owed because no move may come: the hold's loads may
   all have ended before its name was recorded, or its set was resident and nothing moved.
   `Ready` carries the region's `PinnedTable`: the set and everything it reaches, each at its
   current version, in one state of the store. `Pending` is also the answer of a hold taken
   to retry, until the retry ends ("Residency", *A hold's own loads*). When a `Failed` is
   acted on is the driver's rule (`crates/app/README.md`, "Streaming", *Failures*).
3. `PinnedTable::handles()` is that set as a slice, in ascending `AssetId` order, one handle
   for each entry of the table and closed under declared dependencies, as the table of a
   hold on a set is; the table of a hold on a table is the one its caller gave, closed
   only where the caller made it so. It is what
   `RegionArrival { region, assets }` borrows for `Renderer::admit`. The renderer clones the
   handles it means to keep. A refused admission is that region's alone: the driver keeps
   the `PinnedTable` it was given and offers the region again in a later frame, and the
   refusal costs no `pinned` call; it goes on to the next region in the same frame. Which
   later frame follows the refusal's kind (`crates/app/README.md`, "Streaming", *The scene*,
   D175).
4. When the region leaves, the driver calls `Renderer::release(region)` and
   `AssetResidency::release(hold)`. The two are independent: either order, the same frame or
   different ones.

The store's release waits for nobody and assumes nothing of who still has handles. It ends
the store's keeping and no more: a version another hold keeps stays resident, and a version
nothing keeps is unloaded in that step whether or not a renderer is still carrying it. What
the renderer still holds it holds by its own handles, each read as before the release and
each let go when the renderer has finished with it. So a renderer that goes on carrying an
asset another region shares, after the release of the region that brought it, needs nothing
from the store, and the store asks nothing of the renderer. Nobody counts the memory of
content alive only by such a handle yet: the store's charge let it go at the unloading, and
the renderer's report counts its device pools alone. D194 budgets it by accounting and
no number refuses for it: the reading is a row of `docs/verification.md`.

The reload path is `stream-design`'s (D175). After a reload, a renderer refuses a new region
that names a shared asset at its new version while an older region holds the old one
(`VersionMismatch`, `crates/renderer/README.md` at 4fd3134), so the driver offers a renderer
no table that disagrees with one it holds: that admission waits until the older region has
taken the new version or left. How a region already admitted takes a reloaded version, and
what is drawn meanwhile, is `crates/app/README.md`, "Streaming", *The scene*.

After a device is lost the driver admits every loaded region again into the renderer made
anew, from the tables it kept, and asks the store nothing: a refusal leaves that region
alone out of the scene, and nothing is loaded twice. An index-only handle reaches a renderer
only in a binary that lacks a loader for one of its own kinds, and the renderer's typed read
of it fails with `Unsupported`.

### Checking a version in pieces

`ErasedLoader::load` hashes and decodes in one call. For a large asset the hash alone is
longer than a background worker's slice (row 136 of `docs/verification.md`), so a store may
feed a `VersionCheck` between yields. However the content is cut, empty pieces included,
`finish(header, version)` succeeds exactly when `header.version_of(content) == version`, and
otherwise fails with `InvalidData`, the failure `load` gives. An `update` costs time linear
in its piece and allocates nothing. `CheckedVersion` can be made in no other way, and
`load_checked(id, checked, header, bytes)` is `load` less the hash: the same checks of kind
and cooked format, the same decode, the same failures. The decode stays one call: a
`Loader::load` is not sliced.

### Determinism

No new type and no new call crosses the determinism boundary. A boundary world still
receives `dyn PublishedAssets` alone and reads through a `PinnedTable`; the boundary's lint
file bans `HoldId` and `AssetResidency` there. What a region sees still enters as a
`VersionTable` at the input sync point, journaled. A `HoldId` is the
store's own name for a hold in this process: it is never written to a save, a journal or the
wire, never orders anything and never keys an RNG; a region is named by its `RegionId` and a
reference by a `StableKey`, and the driver's map from region to hold is keyed by `RegionId`.
Unloading, cancelling, the budgets and the order of starts change when a table becomes
`Ready` and whether it fails, which is input the driver journals, and never what the pinned
table of a given `VersionTable` reads.

One change reaches what a world reads: a kind with no loader. Before D173 the load of such a
version failed and its region's table never became `Ready`; now the version is published
from the index, the table is `Ready`, and a system's typed read of the entry fails with
`Unsupported`. Which loaders a binary registers is not an input, so two processes running
one world with different loaders would diverge there. The rule that closes it: the binary
running a world registers a loader for every `SimulationAsset` kind its worlds read, and this
is checked where the store is built. `stream-design` or the app implements the check;
`a_kind_without_a_loader_is_published_from_the_index` pins what a missing loader looks like
until then.

## What holds each rule

Each rule above is held by a check of `conformance::run_residency` that fails when a store
drops it. For each rule a store here breaks, the reference store with that one rule broken
fails the check on the check's own message: the tests in `src/conformance/reference/broken.rs`,
one per store in the last column. A rule breaks inside a step, where a wrapper around the
traits such as the twelve of `tests/conformance.rs` cannot reach, so the switch is the
reference store's own and private, and `ReferenceStore::new` breaks nothing. Where the
reference store cannot break a rule, because it runs one load at a time on the caller's
thread or because it never renews a load, the row names the SILO test and mutation instead. SILO's own tests are listed in
`crates/asset/README.md`, "Residency".

| Rule | Check in `run_residency` | The store that breaks it |
|---|---|---|
| A hold loads its set and what it reaches; `pinned` is `resolve` then `pin`; an unknown name is `None` and `NotFound`; an empty hold is a hold | `a_hold_publishes_its_set` | A hold that asks for its members and not their dependencies |
| A release unloads what only it kept, in its step, and moves the generation; a handle and a pinned table read on; a released name answers nothing; a name is never given twice; unloaded content loads again | `a_release_unloads_what_only_it_kept` | A store that never unloads; a store that numbers a new hold with a released one's name |
| The store keeps nothing of what it unloaded | `unloaded_content_is_dropped_with_its_last_handle` | A store that keeps unloaded content in a table of its own |
| A request's claim outlives a hold; `unload` withdraws it, and does nothing where there is none | `a_standing_request_outlives_a_hold` | A release that unloads what a request claimed |
| Two holds share one load and one charge; the last release unloads | `two_holds_share_one_version` | A release that unloads a version another hold keeps |
| `pinned(hold)` is `Pending` where `resolve` of the hold's set then `pin` would answer `Failed` and a load of the hold's own is in flight for an asset the set lacks: a hold that accepted a retry, one that found it in flight, a hold with another member already failed, and through a renaming; an earlier hold's `Failed` stands meanwhile, and `newest` and `resolve` keep the failure. A hold's step asks for each dependency its set lacks, each ask whole before the next, and `resolve` is `Failed` with a lacked dependency's recorded failure once every member is current. A load in flight for an asset the set comes to lack in a later step is the hold's own too, and so is the load the ask at a step's end accepts for it. At the end of every step the store asks for each asset a live hold's set came to lack in it that has neither a load in flight nor a failure that step recorded for the version the index names for it, or for the asset where the index names none: the lowest first over all the holds, looking again after each ask. A call asks for a version's dependencies in ascending `AssetId` order, each ask whole (amended with D175) | `a_hold_is_pending_while_a_load_of_its_own_is_in_flight`: a member's load, then the ten cases of a dependency's load and three beside them, which the check's comment describes | One for each message of the check: a `pinned` that answers by `resolve`'s rule alone; one that counts only the loads its own step accepted; one that waits for the failed member's load alone; one that is `Pending` for every hold while any member's load is in flight; one that forgets its loads at a renaming; one that counts the loads of members alone; a hold that asks for its members alone; a `resolve` that leaves a lacked dependency `Pending` whatever failure is recorded for it; one that gives a hold no load of its own after its step but at a renaming; a hold's step that asks for every dependency its set lacks before any of theirs; a store that asks for nothing at a step's end; a call that asks for a version's dependencies from the highest `AssetId` down; a store that asks at a step's end hold by hold; one that keeps what the holds' sets came to lack as one record over all of them; one that looks once at a step's end; one that passes over an asset for a failure of any of its versions; a `pinned` that is `Pending` while any load of the hold's own is in flight, for an asset the set lacks or not; a renaming that keeps the renamed load as the hold's own while a claim keeps it going; a store that does not make the load the ask at a step's end accepts the hold's own (the fifth case, with the gate closed). A hold that asks for its members alone fails only where another hold comes to lack an asset in the hold's step (the eleventh case): wherever none does, the ask at the step's end makes the asks the hold's own step makes, in the same order. The eleventh case makes an asset the other hold reaches current through a kind with no loader whose dependency another call made current, and renames nothing, so it takes the same path in a store that asks again for what a renaming leaves named at another version, as `lactose-asset` does for every asset a live hold reaches, as in one that does not |
| A load that renews one of a hold's own is the hold's own in its place, and the renewal of any other load is not (D173's addendum of lane `residency-amend`) | None in `run_residency`: its harness gives a version one source, so no check can make a store renew | The reference store renews nothing, so it cannot break this. `lactose-asset`'s `tests/mounts.rs`: `a_hold_is_pending_through_the_renewal_of_its_own_load` and `a_hold_is_pending_through_a_renewal_renewed_again`, with the mutation that takes a renewed load out of each hold's own loads and hands its place to nothing, and the second with that mutation for a renewal's own renewal alone; `a_renewal_of_another_calls_load_is_not_an_earlier_holds_own`, with the mutation that makes a renewal the own load of every hold whose set lacks its asset; and `a_renewal_refused_at_its_acceptance_takes_no_place`, with the mutation that makes a renewal refused at its acceptance the owners' all the same |
| A dependant keeps its dependencies | `a_dependant_keeps_its_dependencies` | An `unload` that ignores dependants |
| A wanted load in flight keeps its dependencies' current versions | `a_wanted_load_keeps_its_dependencies` | An `unload` that counts only resident dependants |
| Keeping starts from claims and holds | `versions_that_keep_only_each_other_are_unloaded` | A store that counts keepers, so that a cycle keeps itself |
| A hold follows the current version and drops the one it replaced | `a_hold_follows_the_current_version` | A hold that keeps the version it first saw |
| A load the index renames is cancelled and replaced in the renaming step, wanted on the same terms | `a_load_the_index_renames_is_replaced` | A renaming that cancels a hold's load and accepts nothing in its place, so the hold waits for ever |
| A load a claim also wants goes on when the index renames it, and the hold is asked for again all the same | `a_claimed_load_the_index_renames_goes_on_and_is_asked_again` | A renaming that asks again only where it cancelled, so a hold whose load a claim keeps going waits for ever on a version that is never current |
| A release leaves recorded failures | `a_release_keeps_recorded_failures` | A release that forgets the failures of its set |
| A load nothing wants is cancelled: it never starts, records nothing, gives back its charge, and can be asked again | `a_released_hold_cancels_what_only_it_wanted` | A release that lets its hold's loads run |
| A release cancels a dependency's load that only that hold's dependant wanted | `a_release_cancels_what_only_its_dependants_wanted` | A release that cancels only its members' loads |
| A cancelled load that had started publishes nothing, charges nothing at its end, and its result is dropped | `a_cancelled_load_that_had_started_publishes_nothing`: in a store whose `ResidencyHarness::loads_on_workers` is `true`, it waits until the load is inside its loader's call before the release, and after opening the gate waits until the call's result is dropped; in one whose answer is `false`, it checks that no loader's call began before the release or after `settle`. Its `settle` also waits until the task of every load accepted before the call, a cancelled one's included, has ended, and the cancelled load was accepted at the hold, before `settle`, so a late step it makes is always seen | The reference store starts nothing before `settle`, so it cannot break this. SILO under the suite, with the mutation that publishes a load whose cancellation came during its loader's call (the result stays alive and the generation moves), and with the mutation that drops the result and moves the generation in a later step (the generation has moved at `settle`) |
| `unload` cancels the load of a claimed version, unless a hold wants it | `an_unload_cancels_a_standing_load` | An `unload` that cancels a load a hold wants |
| Waiting loads start highest priority first, equals in the order accepted | `the_window_starts_the_highest_priority_first` | A store that starts loads in the order it accepted them |
| A load's priority is the highest among those that want it | `a_waiting_load_takes_its_highest_priority` | A load that keeps the priority it was accepted at |
| A release takes back what its hold raised | `a_released_hold_lowers_what_it_raised` | A load that keeps the highest priority it ever had |
| A dependency is wanted at its dependant's priority | `a_dependency_waits_at_its_dependants_priority` | A dependency left at the priority of its own request |
| A hold's priority passes through a resident current version to what it declares: a held asset's dependency that a mount renames is reloaded at the hold's priority | `a_held_dependencys_reload_waits_at_the_holds_priority` | A store whose priorities pass from a hold to its members' loads and from a load to its dependencies' loads only, never through a current version |
| No load starts ahead of one before it in the order | `a_waiting_load_is_not_overtaken` | The reference store has one load in its window at a time, so it cannot break this. SILO under the suite, with the mutation that starts any waiting load that fits |
| The memory budget refuses at acceptance, in the step that asked, which moves the generation, as a value and a counter, with no loader run; a dependant fails with it; nothing is retried by itself; a budget below the charge unloads nothing | `the_resident_budget_refuses_a_load` | A store with no memory limit; a store that unloads to make room; a refusal recorded without a move of the generation |
| An accepted load is charged before it ends, and the order of the calls decides the refusal, which moves the generation in its step | `an_accepted_load_is_charged_before_it_ends` | A store that charges a load when it is published |
| A hold accepts its members in ascending `AssetId` order | `a_hold_accepts_its_members_in_ascending_order`, through which member the memory budget refuses | A hold that accepts its members in descending order |
| A load larger than the window is refused, in the step that accepts it, which moves the generation; one of its size fits; past both limits the memory budget refuses, once | `a_load_larger_than_the_window_is_refused` | A store that ignores the window's size; a store that counts a refusal against both budgets |
| A smaller window refuses what can no longer start, in the step, which moves the generation | `a_smaller_window_refuses_what_can_no_longer_start` | A `set_budgets` that leaves waiting loads alone |
| A kind with no loader is published from the index, unread and unhashed, and a read of it fails where it is made | `a_kind_without_a_loader_is_published_from_the_index` | A store that fails such a kind with `Unsupported`, which is the rule before D173; a store that hashes what it publishes from the index |
| A withdrawn version stays while kept, and is `NotFound` by exact request once unloaded | `a_withdrawn_version_stays_while_kept` | A store that unloads a version when its source goes |
| A withdrawal renames a load a hold wanted by the renaming rule: it is cancelled, and the hold is asked for again, which records the failure of an asset the index names no more | `a_withdrawn_load_a_hold_wanted_is_asked_for_again` | A store that lets a hold's load whose version is withdrawn run to its end and records nothing |
| A withdrawal that leaves an asset only a claim asked for named by no version records `NotFound` for `newest` in its step, and cancels nothing | `a_withdrawn_load_only_a_claim_wanted_runs_on_unnamed` | A store that records nothing there, so `newest` stays `Pending` |
| A version made current again asks for each dependency that has no current version, since one may have been unloaded while it was not current; `resolve` is `Pending` until that dependency is current, no failure being recorded for it (a recorded failure of a lacked dependency is the check `a_hold_is_pending_while_a_load_of_its_own_is_in_flight`'s) | `a_version_current_again_asks_for_its_dependencies` | A store that makes a resident version current and asks for nothing, so `resolve` stays `Pending` |
| *A hold on a table*, *Its step* (D201): what `request` of each entry does, the lowest first, each ask whole before the next, the retry of a failed version included, and no claim; a version no source holds fails in the step; an empty table is a hold, `Ready` with the empty table | `a_hold_on_a_table_requests_each_entry_and_claims_none`, whose orders are read from which load the memory budget refuses | One for each message: a hold that asks for its entries from the highest down; one that asks for the newest version of each asset; one that retries no failed version; one that asks for no dependency; one that asks for every entry before any entry's dependencies; one that claims as a caller's requests would; an empty table that is no hold; a store that counts the holds on sets alone |
| *What it keeps and wants*: each version its table names, current or not and whatever the index names, and the load of each at the hold's priority for as long as it is live; what a version it keeps declares, while that version is current; and the hold's priority on what an entry declares; two versions of one asset that two tables name; nothing past its release | `a_hold_on_a_table_keeps_the_versions_it_names`: through another hold's newer version, the withdrawal of both, the `unload` of a claim on a load the hold found in flight and of one on a resident version, beside a hold on a table that names another version, and a release with its loads in flight | One for each message: a hold that keeps a version only while it is current; one whose version keeps nothing it declares; one whose version keeps what it declares when it is not current; one that wants no load it found in flight; one that gives its priority to no load; one whose priority stops at the versions its table names; a store that keeps one version of an asset for all its tables; an `unload` that unloads what a hold on a table keeps; a release that lets the loads only its hold wanted run |
| *What it does not follow*: nothing is asked for on its account when the index names newer versions of an entry and of what it declares, or none; none of its entries' loads is renamed; and it lacks nothing at a step's end | `a_hold_on_a_table_follows_nothing` | A store that asks again for an asset a live table names; one that cancels the load the index renames where only a hold on a table wants it; one whose step's end asks for what an entry declares and has no current version |
| *What a table hold does not pin*: an entry's load waits at the version the index names, so a refusal of that one fails the entry beside the table's own version, resident and kept, and fails a retry the same way; a published entry is kept as it is | `a_table_holds_load_waits_at_the_versions_the_index_names` | A store whose loads wait at the version a live hold's table names |
| *Its own loads*: those in flight at the end of its step for a version its table names, accepted or found there, through a change of the index, and no load of what an entry declares | `a_table_holds_own_loads_are_those_of_its_entries` | A hold that owns only the loads its step accepted; one that owns its entries' dependencies' loads; one that loses a load the index renames |
| The renewal of a load that is a table hold's own is its own in that one's place | None in `run_residency`, for the reason above | The reference store renews nothing. `lactose-asset`'s `tests/mounts.rs`, `a_table_hold_is_pending_through_the_renewal_of_its_own_load`, with the mutation that hands a renewed load's place to the holds on sets alone |
| *Its answer*: the pinning of the table it was given, and `Pending` where that is `Failed` and any load of its own is in flight, so never a failure recorded before its step; `get` and `PinnedTable::pin` keep that failure | `a_hold_on_a_table_answers_as_its_tables_pin` | A `pinned` that is the pinning alone; one that waits for the failed entry's own load alone; one that answers with the current versions of the table's assets |
| *Its answer and the generation*: a `Failed` stands while another call's retry is in flight, and takes that retry's outcome when the generation moves | `a_table_holds_answer_stands_while_the_generation_does` | A `pinned` that is `Pending` while any load of a version the table names is in flight |
| *Two holds on one table, and a hold of each kind*: a second hold retries, and the first is released with nothing unloaded or cancelled that the second keeps or wants; a version a hold of each kind keeps is loaded and charged once and goes with the last of them, in either order; `release` and `stats` know both kinds | `holds_share_the_versions_their_tables_name` | A release that unloads what another hold on the table keeps; one that cancels what it wants; a hold that charges its resident entries again |
| A check fed in pieces is the whole check | `pipeline::tests::a_check_in_pieces_is_the_whole_check` | Mutation: a `finish` that drops the carried bytes |
| `load_checked` is `load` less the hash | `pipeline::tests::a_checked_load_skips_the_hash_and_nothing_else` | Mutation: a `load_checked` that skips the cooked format check |
| The type-level promises | the static assertions in `lib.rs` and in `crates/asset/src/lib.rs` | A store that is not `Sync`, or a `HoldId` that can be zero, does not compile |
| A lookup waits behind no step and drops no content; answers and the generation change together | SILO's, in `crates/asset/README.md`: the lock-rule test of three cases, and `readers_never_see_two_answers_under_one_generation` re-run with unloading | Mutation: one lookup read under the store's lock; a slot waited for; content dropped by a lookup |

## Conformance

A backend lists `lactose-asset-api` with the `conformance` feature under
`[dev-dependencies]`, implements `conformance::Harness` around its store and calls
`conformance::run`. A store that implements `AssetResidency` implements
`conformance::ResidencyHarness` as well and calls `conformance::run_residency`, whose `make`
is given the suite's loaders and must build a store that starts with `Budgets::UNBOUNDED`.

`Harness` is unchanged by D173, and so is `conformance::run` but for one check:
`mismatched_cooked_data_is_refused` expects a kind with no loader to be published from the
index, where it expected `Unsupported`. `ResidencyHarness` and `run_residency` stand beside
them with forty-one checks.
`run_residency` needs loads to stay in flight in a store that loads on workers, so its
loaders wait inside their calls while the check holds the suite's gate closed, and record the
order in which calls began. With the window set to one load's size, the load that entered
first holds every later one back in any store until the check opens the gate; a store that
starts nothing before `settle` passes through an open gate and gives the same answers. Every
wait of the suite is bounded: a loader's call held at the gate longer than the suite's limit
is let go, and the check that closed the gate then fails with "a call waited for a loader
held at the gate". A check never asserts on a store's choice: whether a store ran a loader
for a load whose dependency was refused is left open, and whether a cancelled load's loader
was reached is asserted only of a store that says, through
`ResidencyHarness::loads_on_workers`, that it starts a load on its workers in the step that
admits it.

`ReferenceStore` is the in-memory store the suite is tested against, and a stand-in for tests
of crates that need a store. It is not a backend: no IO, no workers, one lock, and its
accepted loads run one at a time inside `settle`, highest priority first. Where the traits
leave a choice to the store it makes the smallest: it never reloads by itself, and asks for a
declared dependency only when the dependency has no current version. Its residency is found
again whole, from the claims and holds, at the end of every step that can change it: a
statement of the contract more than a fast one. The suite, not the reference store, is the
statement of the contract: `tests/conformance.rs` runs `run` against twelve stores that each
break one rule, to show it notices, and the reference store's own tests run `run_residency`
against eighty-five ("What holds each rule"). The five oldest break broad rules and fail
several checks. The seven that break a rule D136 added each fail exactly one check, on that
check's own message, and each of the six checks D136 added fails at least one of them; the
first of the six fails two, a store whose generation stands still at a cook and one whose
generation moves.

The feature is for dev-dependencies only. No normal or build dependency edge may enable it,
so that nothing which ships can name `ReferenceStore`.

## Deferred

Named so that nobody builds on them by accident. None has a signature here.

| Deferred | Why, and until when |
|---|---|
| A method that changes a hold's priority | A second hold and a release do it with rules the suite already holds. A method would save one step for each move of an anchor, and is worth adding only if the streaming scenes show that step |
| A request that stops following an asset | `unload` ends a claim on one version; a followed asset whose index entry changes is loaded again by a store that reloads. No milestone 3 consumer stops following; the directory watch's dev session, at milestone 5, is where it would show |
| Shedding host copies once a renderer has carried them | The renderer's handles keep the content it carries; what the store keeps resident for a region is the region's set whole. Splitting host and GPU residency is a renderer and budget question no lane has: D194 budgets the content whole |
| Eviction by the store | A store refuses and never unloads to make room. Which region gives way is the driver's decision, which knows the anchors |
| Bytes charged to one hold | `ResidencyStats` is the store's whole. A region's budget by `AllocTag` is the driver's, `StreamBudget::region_bytes` of `lactose-app` (plan decision 5.14, D194), from the allocator's tags |
| A slice entry for the decode | `Loader::load` stays one call. `residency-impl` measures the baseline's load against the slice with the hash sliced; whether a decode that still exceeds it needs one is reopened by row 136 (`residency-impl`'s figure) |
| `ErasedLoader::format_version` | A store that slices the hash learns of a cooked format mismatch after hashing, from `load_checked`. An accessor would let it refuse first; nothing needs the order |
| A table shared between `pinned` answers | `pinned` builds its table for each call. A driver asks once for each move of the generation and each hold whose `resolve` changed; if `region-cycle` shows the cost, the table is shared behind `PinnedTable` with no change of signature |
