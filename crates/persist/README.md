# SKIM (`lactose-persist`)

The save system: the persistence policy as this crate reads it from the registry, the
world overlay diffed from a region's export against its cooked baseline into the typed
records of `lactose-bundle`, the save container that holds one such record set per region
(CARTON, its name on the tools that read it), and the migrations that bring a document
written under an older schema to the registry's.

| | |
|---|---|
| Tier | backend; it names no backend crate, and `crate-tiers.toml` gives it no `[exceptions]` edge: a baseline is an argument (D175) |
| Determinism boundary | outside. It reads what the boundary exported and builds what the boundary loads, so it computes no float, reads no clock and orders everything by key, and its outputs are functions of its inputs on every machine ("Determinism" below); no boundary crate may depend on it |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: implemented** (milestone 1). The tests under "Proof for milestone 1" hold this
file's contract, and every sentence under "Behaviour the signatures cannot express" is
one a dependent crate may rely on. Architecture sections 4, 6, 7, 8.2, 9.3, 14, 15.1, 15.2, 15.3, 15.4, 15.5, 19
and 22 are the design; where this file and the architecture disagree, the architecture
wins and this file is wrong. Decision D129 records the choices those sections left open and
what the design review changed. `crates/ecs/README.md` ("Snapshots and bulk copy":
`export_region`, `load_region`, transient presence), `crates/sim/README.md` ("Saves and
loads", "Regions": `save_point`, `RegionExport`, `RegionBundle`, the load path) and
`crates/bundle/README.md` (the documents, their canonical form, `check_against` and
`rebase`) are the contracts this crate builds on and never restates; `crates/net-api/
README.md` ("The relevance message") is the one consumer contract it meets.

D142 added `Loader::binds`, which "Proof for D142" holds.

**Streaming's part of a save (D175) is implemented.** `RegionRecords::{cooked, assets,
binds, encode_section_with}`, `Loader::stage`, `EncodedSection::{binds, decode}`,
`ContainerIndex::binds` and `Container::{carry, binds}` run, with container format 3: the
binds beside the index and each section's asset table. The rules are under "Streaming"
below and "Proof for D175" names the tests that hold them. This build writes and reads
format 3 alone; a format-2 file is `VersionMismatch`, and no save had shipped.

Amending a signature is allowed in the change that needs it. Say so in the change
description and list what changed, because `app`, the game crates (their migrations), the
journal tooling and the section 15.5 tests are written against this surface, and `net`
sends what `app` builds here. `tests/sketch.rs` is a compile-only sketch of what each of
them writes: a change that breaks one is a signature change to list.

## Surface

| Item | Purpose |
|---|---|
| `SchemaTable`, `Schemas`, `LayoutDigest`, `SchemaHash` | The policy as a value: built once from a `Registry`, which types a save carries, the `ComponentSchema` every document carries for each, its `LayoutDigest` (`lactose-ecs`'s, re-exported), and the hash a container records |
| `diff` | The one diff of a region's export against its cooked baseline into an `Overlay` |
| `RegionRecords` | A region's part of a save, and what the relevance message carries: the overlay (or none) against the baseline named by its hash, with the seed, the persistent resources with their schemas and the transient resource keys beside it; `from_export`, `check`, `to_relevance`, `rebase`, `encode_section` |
| `Container`, `ContainerHeader`, `Sections`, `EngineVersion`, `CONTAINER_FORMAT_VERSION` | The save: a header (format, engine, schema hash, tick, `NetId` counter) over one section per region; `insert`, `encode`, `decode` |
| `EncodedSection`, `Container::{assemble, check_sections}` | One region's section made on a worker, the file assembled from sections, and the check of sections against each other and the header that `decode` runs and a writer runs before `assemble` |
| `ContainerIndex`, `RegionIndexEntry`, `PREAMBLE_BYTES`, `Container::{index_len, index, decode_section, decode_region}` | The per-region index of architecture section 15.4, read from the front of the file without any section, and one region's section read alone |
| `MAX_CONTAINER_BYTES`, `MAX_SECTION_BYTES` | The size caps a reader enforces before it allocates |
| `Migrations`, `Migration`, `MigrateFn`, `FieldValues`, `FieldIds` | One registered step per (type, version) and the value a step edits by field ID; `migrate` for one value, `migrate_overlay` for a document |
| `Loader` | The load side: records migrated to the registry's schemas, validated, and built into the `RegionBundle` the input sync point loads; `Loader::binds`, the binds of a saved world, which the world holds before its first region loads (D142) |
| `RegionRecords::cooked` | The records of a region in its cooked state: what a region with no section loads from (D175) |
| `RegionRecords::assets`, `Loader::stage`, `StagedRegion` | The assets a region's records name beyond its baseline, and the load's first half against the region's current baseline: migrate, rebase, and the region's whole asset set (D175) |
| `RegionRecords::encode_section_with`, `EncodedSection::decode`, `SectionContent` | A section with the region's asset table in it, written and read (D175; container format 3) |
| `RegionRecords::binds`, `EncodedSection::binds`, `ContainerIndex::binds`, `Container::binds` | The binds beside the index: every bind of a save without a section read (D175; container format 3) |
| `Container::carry` | A section taken from one save to the next without being decompressed (D175) |

Hidden plumbing: none. The private fields of every type are the implementation's to
reshape.

## What each consumer needs, and where this surface gives it

| Consumer | Needs | Where |
|---|---|---|
| `app` (server, the save) | One table per registry; the save copy at a sync point; one diff and one section per region on worker tasks; the bytes to write through `io` | `SchemaTable::from_registry(simulation.world().registry())` once; `Simulation::save_point` (`lactose-sim`); per `SavePoint::regions` entry, on a background task, `RegionRecords::from_export(export, &baseline, &schemas)`, then `Container::check_sections(&header, &records)` and per region `encode_section()`; then `Container::assemble(&header, sections)` with `header = ContainerHeader::of(&save, &schemas)`; the slot write is `app`'s ("Saving and loading" below). In memory: `Container::new`, `insert`, `encode` |
| `app` (server, the relevance message) | The message for a region that became relevant to a client, through the same records a save holds | `RegionRecords::from_export(export, &baseline, &schemas)?.to_relevance(stamp, mode, table)`, on the export `app` takes for the region between runs; `net` sends it. One rule for `Cooked` and one canonicalisation, both `from_export`'s |
| `app` (a fresh process) | The tick, the counter and the save's binds into the builder; one bundle per region into the first frame | `Container::decode` (a whole file in memory), `ContainerHeader::{tick, next_net_id}` into `SimulationBuilder::{tick, next_net_id}`; `Loader::new(&schemas, &migrations)`, `Loader::binds` over every section, migrated, into `SimulationBuilder::binds` (D142); `Loader::bundle(records, baseline, mode, assets)` per section into `TickInput::loaded`; every player joins again through `TickInput::sessions` |
| `app` (a reload in place, one frame or two) | The same bundles, from the save or from the unload's exports | One frame: `unloaded` every loaded region and `loaded` the bundles of the save; two frames: `unloaded`, then `RegionLifecycle::take_exports` through `RegionRecords::from_export` and `Loader::bundle` into the next frame's `loaded` |
| `app` (a save-slot browser; a streaming load); a tool that recovers what it can | What a save holds without reading a section; one region alone; what is readable of a damaged file, which `lactose-app`'s `load` does not ask: it refuses the file | `Container::index_len` over the first `PREAMBLE_BYTES`, `Container::index` over that prefix; `ContainerIndex::entry`, the section's bytes at its `offset`, `Container::decode_section`, then `Loader::bundle`; a damaged section fails alone and the others decode |
| `app` (a patched baseline) | Carry a save over to re-cooked baselines | `Loader::migrate`, then `RegionRecords::rebase(&patched, &table)` per section before `Loader::bundle`, which refuses a mismatched hash; the dropped records go to the re-homing pass ("Not in this crate yet") |
| `app`'s streaming driver (lane `stream-impl`) | A save read at start without its sections; a section read when its region is wanted; the region's records brought to its current baseline, and the set to hold for it; a save written with the regions it never loaded untouched; the binds of all of it | `Container::index_len`, `index`, `ContainerIndex::binds` and `Container::carry` per entry at start; `EncodedSection::decode`, `Loader::stage`, then `Loader::bundle` with the table the store pinned, each on a background worker; `RegionRecords::cooked` for a region with no section; `from_export` and `encode_section_with` on an unload and at a save, `assemble` over the encoded and the carried sections; `Container::binds` for a journal's checkpoint ("Streaming" below) |
| `measure-m3`'s `region-cycle` | The unload's diff and the reload's decode and apply as separate calls it can time | `from_export`, `encode_section_with`, `EncodedSection::decode`, `Loader::stage`, `Loader::bundle`: each pure, each one call |
| `lactose-net` (client) | Nothing: the client never diffs | It caches overlays by digest as the bytes of `Overlay::encode` (`lactose-bundle`) and builds its bundle with `RegionRelevance::to_bundle` |
| `lactose-sim` | Nothing new | `RegionExport` is the input, `RegionBundle` the output, `SavePoint::{tick, next_net_id}` the header's |
| Game crates | A migration per schema version bump, as plain functions | `register_migrations(&mut Migrations)` beside `register_types`; `Migration { component, from, run }`; `FieldValues::{read, write, take, get, set}` ("The registration a game crate writes" below) |
| The journal (`lactose-app`'s module `journal`; D201) | A checkpoint's regions as a save records them; the server's binds at the checkpoint | Each loaded region of the server's save point becomes a `lactose_sim::journal::JournalLoad` of the bundle that a save's record of the region loads as (`RegionRecords::from_export`, then the path a load takes), so a checkpoint is read back as a load is; `Checkpoint::binds` is `Loader::binds` over the records of the server's save point, loaded and kept regions alike (D142); a journal is no `Container`: its bytes, its header, its session state and `Checkpoint::services`, where the physics snapshot goes, are `lactose-sim`'s and the tooling's (D124, D201) |
| The section 15.5 tests and D124's reload paths | A real save and load behind every path | "Proof for milestone 1" below; `tests/sketch.rs` sections 4 and 5 |

## The registration a game crate writes

A schema version bump (`version = N` on the type, the old field IDs under `retired`) ships
with the step that reads version `N - 1` and writes `N`, in a function `app` calls on the
one `Migrations` it hands the loader, the way `register_types` fills the `TypeTable`:

```rust
use lactose_core::{FieldId, Result};
use lactose_persist::{FieldValues, Migration, Migrations};
use lactose_reflect::{Reflect, component};

/// Version 1 held `i32` points under field 1; version 2 holds `u16` points under 2 and a
/// maximum under 3.
#[component(key = "game::health", persistent, replicated, version = 2, retired = [1])]
pub struct Health {
    #[field(id = 2)]
    pub points: u16,
    #[field(id = 3)]
    pub max: u16,
}

fn health_v1_to_v2(value: &mut FieldValues) -> Result<()> {
    let points: i32 = value.read(FieldId(1))?;
    value.take(FieldId(1)); // a step takes what it retires
    let points = u16::try_from(points.max(0)).unwrap_or(u16::MAX);
    value.write(FieldId(2), points);
    value.write(FieldId(3), points);
    Ok(())
}

pub fn register_migrations(migrations: &mut Migrations) -> Result<()> {
    migrations.register(Migration { component: Health::KEY, from: 1, run: health_v1_to_v2 })
}
```

A step is a plain `fn`, so the set of migrations is a function of the build; two crates
cannot register a step for one (type, version) (`InvalidData`). A step runs on one value at
a time, in version order, and never sees a world, a registry or another value. A nested
`#[value]` struct is one field of `FieldValues`, so a step over a nested layout change
reads the old nested offsets it hard-codes and writes the new value whole. Every layout
change to a saved persistent type is a version bump with a step, and so is renaming an
enum variant ("Schemas" below); a change to a type that stays transient is neither, since
its value is never saved ("Migrations" below).

## Behaviour the signatures cannot express

**Policy** (architecture sections 15.1, 15.3 and 8.3)

- A save carries, per loaded region: every `persistent` component of every entity, with
  reference fields as the ECS exported them (origin keys, so a reference to a predicted
  entity round-trips through `PredictedOrigin`); the presence of every `transient`
  component, never its value; the owner of every owned entity, as its `NetId`, the one
  reference a save writes by `NetId` and not as stored ("Binds" below); every `persistent` region
  resource; the presence of every `transient` region resource; the region seed; and the
  content hash of the cooked baseline the region was loaded from. Beyond the regions it
  carries the tick and the runtime `NetId` counter, so RNG streams and ordering survive a
  load (section 15.5). That is exactly what `World::export_region` yields plus the two
  header fields of `SavePoint`, and nothing is added here.
- It does not carry: `derived` columns and resources (rebuilt on load, so a `derived`
  column of a baseline keeps its cooked value after a reload); world resources
  (configuration or session state, `derived` by `lactose-sim`'s build rule); session state
  (`ClaimedBy`, `StreamingAnchor`, pending joins, the lifecycle's requests), so on a load
  every player joins again; `InRegion` (the section is the region); the structural log,
  change stamps and the entity table; events and channels, which are empty between ticks
  (D126), so the next step after a load reads exactly the state the save holds; the
  physics solver's state, which a journal checkpoint carries and a save does not (D124: a
  reload gets a fresh solver equal to a fresh process's); and a region's asset table and
  mode, which the loader's caller supplies (`app` resolves a table from its store;
  `Directed` control or the policy decides the mode). The world hash covers the table and
  the mode (section 8.3), so section 15.5's hash equality between a save and its load
  holds under the condition that the load resolves the same table (one store, no publish
  between the save and the load) and the mode the policy gives; a save taken after a
  tick-stamped publish and loaded against a later one hashes apart from the original, as
  it should, since the regions then see other assets. Carrying an optional table and mode
  per section is deferred ("Not in this crate yet").
- `SchemaTable::from_registry` is the policy as a value: a type is saved when its
  `Persistence` is `Persistent` or `Transient`, component or resource; `derived` types are
  known to the table (so the diff can ignore a baseline column of one) and never given a
  schema. It refuses, with `Unsupported`, a saved type whose layout holds at any depth a
  `FieldKind::Float` or a `FieldKind::Scalar` whose type tag is not
  `lactose_math::Scalar::NAME`, exactly the types `lactose-sim`'s `TypeTable::register`
  refuses, so no such type reaches a world.
- A saved value is at most `lactose_bundle::MAX_COMPONENT_BYTES`, 16 KiB, the one size a
  document carries. The ECS caps components there (a row fits a chunk) and refuses to
  build a world whose registry holds a persistent or transient resource over it
  (`WorldBuilder::build`, `InvalidData` naming the type, D129), so no world holds a value
  a save cannot carry; `from_registry` refuses the same with `InvalidData` for the whole
  table, for a registry no world was built from.

**Determinism** (architecture sections 8.1, 8.2 and 9.3)

- This crate is outside the boundary and no boundary crate names it, so nothing it does
  can change a simulation result. What it may assume of its inputs: an export is a pure
  function of region state (rows ascending by `NetId`, resources ascending by key,
  independent of chunk layout and worker count, `crates/ecs/README.md`), and a baseline
  and an overlay are canonical documents (`crates/bundle/README.md`). What it must give:
  every output is a function of its inputs, the same on every machine, under every
  layout and in every registration order. The diff's digest is what a client compares
  its cached overlay against (section 9.3) and what makes one record set per region state
  (D101), so the diff performs no float arithmetic (it copies bytes and rewrites scalar
  bits by `lactose_math`'s canonical rule), reads no clock, holds no global or thread-local
  state, and orders by key alone (`BTreeMap` and sorted vectors; never a hash map's
  iteration order). It is not held to the boundary lint file; the reviewer and
  `tests/diff.rs` (equal digests under SOUR's layouts and worker counts) hold it to this
  paragraph.
- Every value this crate writes is canonical: for each component or resource value in a
  record or beside it, every leaf at any depth whose kind is `Scalar` (tagged
  `lactose_math::Scalar::NAME`) has its little-endian bits replaced by
  `Scalar::from_canonical_bits(bits).to_canonical_bits()` (one pattern for every NaN,
  negative zero kept, D105), and every other byte is as exported. The ECS exports memory
  bytes uncanonicalised and says this crate canonicalises (`ExportedRow`); the world hash
  canonicalises the same way, so a save and a hash agree on what a value is. A NaN in a
  persistent value of a live world is a defect of the build that wrote it (architecture
  section 8.2): a debug build asserts on one at the live world's entry points, `diff` over
  export rows and `RegionRecords::from_export` over the export's resources, naming the byte
  and the type (D142), and a release build writes it canonical. The canonical rule itself
  is shared with the load, which takes a decoded value as it comes and asserts nothing: a
  step `Loader::migrate` runs writes its result canonical, and a value at the registry's
  schema and digest is kept as decoded.

**Schemas** (architecture section 15.4)

- The schema the table derives for a type, and that every document carries for it, is:
  the component key, `TypeInfo::version`, the layout's size, its `LayoutDigest`, and one
  `FieldLayout` per non-padding top-level field with its ID, offset and size, ascending by
  ID; padding fields and nested structure are not in the fields, a nested `#[value]`
  struct or an array being one field of its outer size. The table does not derive it: it
  calls `lactose_ecs::document_schema`, the one derivation, which `World::load_region`
  compares a document's schema against and refuses with `VersionMismatch` when it
  differs, so a document this crate builds from the table is accepted by the loader of
  the same registry; `tests/roundtrip.rs` holds the table's schemas equal to the
  loader's.
- What the fields cannot see, `LayoutDigest` does: xxh64, seed zero, over the layout
  part of `TypeInfo::write_schema`, the bytes it appends after its first fifteen (key,
  version, role, persistence, tracking), that is, from the layout's size on: size,
  alignment, each non-padding field's ID, offset, size, type tag and kind, nested layouts,
  enum sizes and discriminants, array lengths and element kinds; with two changes. A field
  or array element of kind `Struct` or `Enum` contributes an empty type tag (a zero
  length, no bytes) where `write_schema` writes its Rust name, since its structure follows
  and a name is not a layout; a primitive's tag stays, since it is what tells `u32` from
  `RegionId`. And an enum's variants are written, in declaration order, as each variant's
  value (`u32`) followed by its name (a `u32` length and the UTF-8 bytes), where
  `write_schema` writes the values alone: a saved discriminant means the variant of that
  name, so the name is part of the layout, and a permutation of discriminants among the
  variants, or of their names, is seen. A reorder inside a nested `#[value]` struct,
  renumbered discriminants and a same-size type change (`i32` to `u32`; `u64` to `Scalar`
  on a 64-bit scalar build, `u32` on a 32-bit one) leave the document schema equal and
  change the digest. The tracking bits are left out: marking a type replicated changes no
  saved byte. Free, because no saved byte depends on them: renaming a field (its ID stays)
  or a `#[value]` struct or enum type; neither is a layout change and neither needs a
  bump. Not free: renaming an enum variant changes the digest, so it is a version bump
  with a step that changes nothing (the saved value means the same variant under its new
  name), and so is reordering the variants' declarations, since the pairs are written in
  declaration order; the bump is the price of seeing a permutation. Every schema a
  document carries holds the digest, so a save carries the digest of every type its
  sections hold bytes of, and `World::load_region` and `Migrations::migrate` refuse equal
  versions with different digests (`VersionMismatch`). What no digest
  sees is a change of meaning under an unchanged layout (a field's unit; one `#[value]`
  struct replaced by another of the same layout; one enum by another of the same size
  with the same (name, value) pairs in the same order; one primitive by another of the
  same tag): only a version bump and a step carry that, and the build guard D129 names (a
  committed record of each saved type's version and `LayoutDigest`, compared per type by
  a test that fails when the digest changed and the version did not) is what keeps the
  bump from being forgotten. A cooked column or an overlay record written before a
  same-size layout change is refused by the ECS loader itself, whether or not it passes
  through this crate (`crates/ecs/README.md`, Regions).
- `SchemaHash::of(registry)` is xxh64, seed zero, over one stream holding, for every saved
  type ascending by key, its key (`u64`), version (`u32`), role (`u8`: 0 component, 1
  resource), persistence (`u8`: 0 persistent, 1 transient) and `LayoutDigest` (`u64`),
  little-endian. Registration order, `derived` types and the tracking bits change nothing;
  a version, a layout (through the digest), a role or a persistence change does. It is the
  container's one-comparison shortcut and what a tool prints; the loader never relies on
  it, since every section carries its own schemas and digests and `Migrations::migrate`
  compares per type. Nor would a shortcut save anything worth a second path: `Loader::
  migrate` over a section of 100k records whose types are all current costs about
  0.05 ms (Apple M1, release), against 10 to 26 ms to decode the section.

**The diff** (architecture section 15.2; `crates/bundle/README.md`, "Overlay")

`diff(rows, baseline, schemas)` compares the exported rows with the baseline's rows by
`NetId` and produces, against `baseline.content_hash()`, exactly these records and no
other, so a region state has one record set and the set is the same whatever produced the
export:

| Entity | Records |
|---|---|
| A baseline row the export lacks (destroyed, or moved to another region) | `Destroy` (a row that stayed and is owned by it keeps naming it) |
| An exported row the baseline lacks | `Spawn` (runtime ID) or `SpawnFromBaseline` (cooked ID) with every persistent component, canonical, and every transient component as zeroed bytes, ascending by key; `OwnershipChange { owner }` if the row has an owner |
| A row of both: a persistent component the export has and the baseline row lacks, or one both have whose canonical bytes differ | `AddComponent` with the whole component. Never `SetField`: a changed component is written whole (D129) |
| A row of both: a component the baseline row has and the export lacks | `RemoveComponent` |
| A row of both: a transient component | By presence alone: `AddComponent` with zeroed bytes when the export has it and the baseline row does not, `RemoveComponent` the other way, nothing when both have it, whatever the baseline's bytes |
| A row of both: the owner | `OwnershipChange { owner }` with the export's owner when it differs from the baseline row's `OwnedBy` (empty counts as none; a baseline `OwnedBy` whose reference is not a `Net` key is `InvalidData`). `ecs::owned_by` is never a component record |
| A row of both: a `derived` column of the baseline | Nothing: never compared, since the export does not carry it and the loader restores the baseline's value |

- Records within an entity are in the `Record` order `lactose-bundle` canonicalises, and
  the overlay is `Overlay::new(baseline.content_hash(), schemas.schemas(), records)`, so
  every check `Overlay::new` makes holds of the result or the diff fails. An export the
  ECS made never fails them, and a document made from one always loads: the world accepts
  no ownership state the format refuses, the format refuses no state the world accepts, and
  a cycle two regions' documents close between them is broken by the load
  (`crates/ecs/README.md`, Regions, "Ownership is a forest", and the invariant as stated
  under "Writing `OwnedBy` moves nothing"); the other checks hold of the diff by
  construction. A failing `from_export` is therefore a defect, never a state of the
  world, which is what `app`'s `server: None` on a failed unload export rests on.
- An empty record set is still an overlay; `RegionRecords::from_export` stores it as
  `None` ("cooked state"), and `to_relevance` sends it as `Cooked`.
- A component key the table does not know, on either side, is `NotFound` (the diff never
  drops data silently); a resource type among a row's components, or a value whose bytes
  are not its schema's size, is `InvalidData`.
- Whole components cost two things, stated here because D129 accepts them for the
  migration rule's sake: the unchanged fields of a changed component travel with the
  changed one (a 1 KiB component with one 8-byte field changed, over 1,000 rows, is a 1.04
  MB overlay against 27 KB with `SetField`, a factor of 38 before compression; a save is
  compressed, and so is the message a relevance overlay travels in, D200), and a content
  patch to a field the save never touched does not reach an entity whose component the
  save touched, because `Overlay::rebase` keeps an `AddComponent` whole and it overwrites
  the patched row (`SetField` would let the patch through). Both are measured and
  re-decided by the verification row D129 adds, at milestone 3.
- The cost is one pass over the exported rows and one over the baseline's index with a
  byte comparison per shared component; nothing is decoded through a `Reflect` impl. The
  implementation measures a 100k-row region (`docs/verification.md`, the save-cost item).

**Records and the relevance message** (architecture sections 9.3 and 15.2)

- `RegionRecords` is one region's part of a save and the content of a relevance message:
  the overlay carries the rows, and the seed, the persistent resources (canonical, with
  the schema each was written with, its digest included) and the transient resource keys
  travel beside it, since `Overlay` has a field for none of them
  (`docs/verification.md`); the digest of every type the overlay carries bytes of is in the
  overlay's own schema table. `to_relevance(stamp, mode, table)` is the message: the same
  fields copied, the overlay as `Full` or `Cooked`, the tick the export was made at, the
  server's mode of the region then and its table as the caller gives them, since no save
  holds any of the three (D200), and the resource schemas left behind since both ends share
  a build by the handshake's protocol hash. So the message's
  resources are the save's, canonical, and the one rule for `Cooked` is `from_export`'s.
- The canonical form is `RegionRecords::check`: `overlay` is `None` or holds a record,
  never `Some` of an empty overlay; `baseline_hash` equals the overlay's; `resources` is
  strictly ascending by key, with `resource_schemas` one per resource in the same order,
  each naming its resource and stating its size; `transient_resources` is strictly
  ascending and names no type `resources` holds (a resource is saved by value or by
  presence, never both). `from_export`, `Loader::migrate` and `decode_section` produce
  it; `Container::insert`, `encode_section`, `Loader::bundle` and `decode_section` refuse
  records that fail it with `InvalidData` naming the first failure; so "equal state gives
  equal records" holds for every `RegionRecords` this crate handles, except that records
  migrated from an older build keep the saved bytes of a now-transient component, which no
  loader reads; a caller that assembles records by hand runs `check` first.
- An unload, a save and a relevance message are one path: the ECS's export, `from_export`,
  and the bundle or the message built from the records. The server's `app` runs it on the
  export of a region that became relevant and `net` sends the message; co-located clients
  share one export and one overlay (`crates/net-api/README.md`). The client never diffs
  and caches overlays as bytes by digest.
- `rebase(&patched, &table)` carries records over to a re-cooked baseline whose hash
  differs, and its result is the record set `from_export` would give the same state
  against `patched`: `Overlay::rebase` decides what is kept and what is dropped
  (architecture section 15.2: every runtime-spawned and migrated entity kept, every record
  of a cooked entity that is no longer a row dropped, a `RemoveComponent` or `SetField` of
  a column the row lacks dropped); the kept records are applied to the patched rows into
  the export's form (the owner from `OwnershipChange`, else the row's `ecs::owned_by`
  column; persistent components; transient components by presence; a derived column is
  the baseline's) and diffed by the rule of "The diff" against `patched`. So an
  `AddComponent` equal to the patched value, a transient the row already has, a derived
  column and `ecs::owned_by` leave no record, a different `AddComponent` stays whole, a
  component the save never touched takes the patched value, and a changed owner is an
  `OwnershipChange`: one state has one record set whichever path made it, and a rebased
  section's digest equals a fresh export's. The records must pass `check` (`InvalidData`)
  and be at the table's schemas, as `Loader::migrate` leaves them (`VersionMismatch` for a
  type the overlay carries at another schema or digest, `NotFound` for one the table
  lacks); the records are unchanged on failure.
  Afterwards `baseline_hash` is `patched.content_hash()`, the overlay passes
  `check_against(patched)` or is `None` if nothing is left, the dropped records are
  returned in order, and the new overlay carries the table's schema of every type it holds
  bytes of; a region with no overlay only takes the new hash. A patch whose cooked ownership closes a cycle with a saved `OwnershipChange`
  within one region is refused at `load_region`, since the cycle lies within the document
  (the cook and the save contradict); one that crosses regions is broken by the load like
  any other (`crates/ecs/README.md`, Regions, "Ownership is a forest"). Neither is repaired
  by `rebase`; the re-homing pass (milestone 5) is the place to decide it. The re-homing of dropped records to the region whose patched
  baseline now has the entity is not in this crate yet.

**Migrations** (architecture section 15.4)

- A transient type is taken by presence, never by value: `Migrations::migrate` returns the
  all-zero value of the registry's size for a type whose persistence is `Transient`,
  whatever the document's schema, digest and bytes, with no version check and no step; a
  layout change to a type that stays transient therefore breaks no save and needs no bump
  (one made persistent since the save is read from its saved version and digest, next
  bullet). `migrate_overlay` never reads such a component's bytes: when the overlay's
  schema of it equals the table's they are kept as they are, whether the zeroes this
  crate's diff wrote or a value saved while the type was persistent, since
  `World::load_region` zeroes a transient component whatever a document says, so the
  overlay is returned as the same `Arc`; when the schema differs, the component is
  rewritten as zeroes of the registry's size under the table's schema, since the loader
  requires every schema of a document to match the registry's. `Loader::migrate` moves a
  resource the registry now says is transient from `resources` to `transient_resources`.
- A type that became persistent is restored from a zero value, by two rules, since a
  document records which resources were transient (`transient_resources`) and not which
  components were: a transient key whose type is now persistent leaves
  `transient_resources` and joins `resources` as the all-zero value under the registry's
  schema and digest, and no step runs (a key has no saved version for one to start from);
  a component is read by the persistent rule below from the schema and digest it was saved
  under, like any component, so a type made persistent loads only if it kept the version
  and layout it was saved under, or has the steps from that version, which run over the
  all-zero old value (a bump or a layout change made while the type was transient breaks
  the older saves once it is persistent). `Loader::bundle` then validates the restored
  value like any other, so one that is invalid refuses the region with `InvalidData`. A
  type the registry now says is `derived`, component or resource, saved by value or by
  presence, is dropped: a derived value is rebuilt on load and never comes from a
  document, and the build declared it so; the component leaves its `Spawn` or
  `SpawnFromBaseline` record, which stays, an `AddComponent`, `RemoveComponent` or
  `SetField` of it is dropped whole, and an overlay left with no record becomes `None`. A
  transient type the registry lacks is `NotFound` like any removed type, since the
  document does not say it was transient.
- For a persistent type, a section's schema and digest of it are compared with the
  registry's (the table's). `Migrations::migrate` decides, in this order: a document
  version above the registry's is `VersionMismatch` (a newer save than the build); equal
  versions with an equal `LayoutDigest` are the fast path (the value is used as it is, the
  ECS's bulk copy of a row's bytes; no step, no validation here); equal versions with
  different digests are `VersionMismatch`, a layout changed without a bump, which the
  macros cannot see, so it is caught here; else every step from the document's version up
  to the registry's version minus one must be registered (`VersionMismatch` naming the
  first missing one), the value is split into a `FieldValues` by the document schema's
  fields, the steps run in version order, and the result is assembled by the registry's
  layout: every non-padding field of the type takes the bytes of its ID, which must be
  present and of its size (`VersionMismatch` naming the field), a field left over that the
  type lacks is `VersionMismatch` naming it (a step takes what it retires), padding is
  zeroed and the value validated through `TypeInfo::validate` (`InvalidData`). The
  document's digest is not compared on the step path: the step is written against the old
  layout and the assembly is by ID. A step's own error fails the load as returned.
- `migrate_overlay` migrates each component of every `Spawn`, `SpawnFromBaseline` and
  `AddComponent` record under the overlay's schema of that component and the digest the
  records carry for it, and rebuilds the overlay against the same baseline hash with the
  table's schemas; `Destroy`, `RemoveComponent` and `OwnershipChange` carry no component
  bytes and pass through. An overlay whose every carried type is at the registry's version
  and digest (a transient type whose overlay schema equals the table's counting as such)
  is returned as the same `Arc`, equal by content and by digest, so a client's cached copy
  still matches; a migrated overlay is a new document with a new digest. A `SetField`
  record of a persistent component whose version or digest differs is `Unsupported`: one
  field cannot be migrated without the rest of its value, and this crate's diff never
  writes one, so none is in a save it wrote. A transient type's `SetField` is dropped when
  its schema differs and kept when it is equal; either way its value loads zeroed. A
  component the registry does not know is `NotFound`, never
  dropped: deleting a type is a migration this crate does not have yet. Resources migrate
  the same way under the schema and digest the records carry for each.
- A baseline is never migrated: it is cooked by this build's cooker, so its schemas match
  by construction, and a save against an older cook is rebased onto the new baseline. A
  baseline whose schema the loader refuses is a cook that is out of date.
- For the engine's own types a layout change without a bump is caught before it merges, not
  only at a load: `crates/app/tests/schema_record.rs` compares the version, layout digest,
  field IDs and retired IDs of every type `SchemaTable::schemas()` holds for `Game::types()`
  of a game with no crate with `crates/app/tests/schema_record/engine.txt`, and fails a type
  whose digest moved at an unchanged version, transient types included (no load needs that
  bump, but one made persistent later is read from the version and digest it was saved
  under, first bullet), and a reused field ID (`crates/app/README.md`, "The saved-type
  record"). A game's own types have no record until a game binary's set gains one
  (milestone 5).

**The container** (architecture sections 15.3, 15.4 and 19)

- The shape is the type: a `ContainerHeader` (format, engine version, schema hash, tick,
  `NetId` counter) over one `RegionRecords` per region, ascending by region. `insert`
  replaces a region's section; `decode(encode(c)) == c` whenever `encode` succeeds;
  containers compare by content.
- The sections hold together and agree with the header: every runtime `NetId` a section
  spawns is below the header's `next_net_id`, since the server would otherwise hand that ID
  out again, and no `NetId` is held by two sections, since the second region's load would
  find the entity live. A section holds an entity it spawns (`Spawn`, `SpawnFromBaseline`)
  and a row of its baseline it changes (`AddComponent`, `RemoveComponent`, `SetField`,
  `OwnershipChange`); a `Destroy` holds nothing. `Container::check_sections(header,
  sections)` is the check, over a header and any sections, failing with `InvalidData` naming
  the `NetId` and the regions. `decode` runs it after every section has decoded and before
  anything is built from them, and `encode` before it writes; `insert` does not, and
  `assemble` cannot, since it never reads the records, so a writer that assembles runs it
  over the records first (`app`'s `Server::encode_save` does). A world's own export cannot
  fail it (D142): a world keeps its counter above every runtime `NetId` it is given, by a
  spawn, a load or a bind (`crates/ecs/README.md`, Regions), so the counter rule refuses
  spliced and damaged files alone. A reader of single sections (`decode_section`) runs it
  over the sections it holds. The check rests on two orders it does not enforce: an
  overlay's records strictly ascend by `NetId` (`lactose-bundle`'s canonical form) and a
  runtime `NetId` orders below every cooked one (`lactose-core`'s cooked bit), so a
  section's highest runtime spawn is one binary search and the duplicate pass sorts
  already-sorted runs; `tests/container.rs` pins both. A cooked entity a section spawns from
  the baseline while it is still an unchanged row of another section's baseline has no
  record there, so it is not seen here: that takes the baselines, which `lactose_app::load`
  does not read. The world refuses the second of the two regions when it loads
  ("Streaming" below).
- A region is a section of its own, made and read on its own. `RegionRecords::encode_section`
  is one zstd frame at level 3 (measured, D129), without zstd's own checksum since the
  entry's xxh64 covers the frame, carrying its content size, whose content is the region,
  the seed and the baseline hash, the overlay as `Overlay::encode` behind a presence
  byte, the resource schema table as `lactose_bundle::write_table` writes one (read back
  by `read_table`, so the two formats cannot drift), the resources as key and bytes of
  the schema's size, the transient keys ascending, and the region's asset table behind a
  presence byte (format 3, "Streaming" below). Format 2 (D129) dropped format 1's list of
  layout digests after the transient keys, since every schema now carries its digest;
  format 3 (D175) added the table and the binds beside the index; a file of another
  format is `VersionMismatch`. It returns an `EncodedSection`, which only it builds: the
  bytes, and a `RegionIndexEntry` that states the region, seed, baseline hash and overlay
  digest the content states too, the compressed and decompressed sizes and the xxh64 of
  the compressed bytes, with `offset` zero until placed; the fields are read through
  `entry()` and `bytes()`, so an entry and its bytes agree by construction. It is pure and
  independent per region, so `app` runs it beside `from_export` on a background worker.
  `Container::assemble(header, sections)` is the file: the preamble, the header-and-index
  block, and the sections' bytes back to back in index order, offsets assigned; `encode`
  is `encode_section` of every section then `assemble`.
- The encoding is the implementation's within these invariants, pinned by golden bytes in
  `tests/format.rs`, and `CONTAINER_FORMAT_VERSION` moves with any change
  (before the first shipped save freely; after it, with a converter): every integer
  little-endian, counts `u32`, sizes and offsets `u64`; the preamble is `PREAMBLE_BYTES`
  (16): a magic, the format version, a zero `u16` and the byte length of the
  header-and-index block; the block is the header, one index entry per section strictly
  ascending by region, and the xxh64 (seed zero) of the block's preceding bytes; the
  sections follow at the offsets the index states. There is no whole-file hash: the block
  is checked on its own and each section on its own, so a reader reads the preamble, then
  the block, then only the sections it wants, and damage to one section leaves the others
  readable.
- Reading untrusted bytes: `index_len(preamble)` needs the first `PREAMBLE_BYTES` and
  refuses fewer, a wrong magic, a non-zero reserved word or a block longer than
  `MAX_CONTAINER_BYTES` (`InvalidData`) and another format version (`VersionMismatch`);
  `index(prefix)` reads the block from a prefix of at least `index_len` bytes (a whole
  file will do) and refuses with `InvalidData` a block whose hash does not match, an index
  that is not strictly ascending by region, an entry whose section lies within the block,
  beyond `MAX_CONTAINER_BYTES` or over another's, or whose decompressed size exceeds
  `MAX_SECTION_BYTES`, and a bind list the block states out of order ("Streaming"
  below); `decode_section(entry, section)` takes exactly the entry's
  `compressed_bytes` at its `offset`, read by the caller, and refuses with `InvalidData` a
  slice of another length or hash (before decompressing), a frame that does not decompress
  to exactly `entry.bytes`, content that is not the canonical encodings `lactose-bundle`
  and this crate accept, content whose region, seed, baseline hash, or overlay presence
  and digest differ from the entry's (an index that disagrees with its section is never
  shown as the section), or records that fail `check`; a failure says nothing about any
  other section. Nothing is allocated on the word of a count alone, and decoding one
  section costs at most its stated size plus `lactose-bundle`'s bound on its documents.
  `decode_region` and `decode` are the in-memory shorthands over a whole file: the index,
  then one section (`NotFound` for a region the index lacks) or every section, each
  checked against the binds the block states for it, failing on the first that does; a
  tool that recovers what it can of a damaged file reads the index and each section itself
  (`tests/sketch.rs`, `recover`). `lactose-app` does not: it carries every section at
  `load`, which refuses a file with one section that is not the bytes its entry states
  (`crates/app/README.md`, "Saves and loads", *A corrupt save*).
- `assemble` is deterministic within one build (equal inputs give equal bytes) and not
  across builds (a zstd bump may change the bytes); a save's identity is the content of
  its sections (each overlay's digest, each baseline hash), never the file's bytes.
  `assemble` refuses two sections for one region (`InvalidData`) and a whole over
  `MAX_CONTAINER_BYTES` (`ResourceExhausted`); `encode_section` refuses records that fail
  `check` and a content over `MAX_SECTION_BYTES`.
- `EngineVersion::CURRENT` is the workspace version at compile time, recorded for tools;
  a load never refuses on it.

**Binds** (architecture sections 6, 7 and 15.5; D142)

- A save writes every reference field as the ECS stores it, an origin key, except one: an
  owner is written as its `NetId` (`ExportedRow::owner`, `Record::OwnershipChange`), and
  `World::load_region` stores the origin key that `NetId` names in the world it loads
  into, the key of the document's own row or what the world's binds say. An owner with a
  predicted origin that resides in another region is therefore stored as its predicted
  origin only by a world that holds its bind. A world that does not stores the `Net` key,
  holds other bytes and hashes apart from the world that saved until the owner's region
  loads, which under `Anchored` may be never (the whole-project review's finding D1). So a
  world that starts from a save holds the save's binds before its first region loads,
  through `SimulationBuilder::binds` (`crates/sim/README.md`, "Saves and loads").
- `Loader::binds(sections)` is the binds of a saved world: the prediction key and the
  `NetId` of every entity the sections hold with a predicted origin. `sections` are the
  records of every region of one save, loaded at the save point or kept unloaded, each at
  the registry's schemas, as `Loader::migrate` leaves them. A save has no field for them
  and needs none. A section holds a predicted origin as the `ecs::predicted_origin`
  component of a record that carries whole components: a `Spawn`, since a predicted spawn
  is a runtime entity, or a `SpawnFromBaseline` or an `AddComponent` for a predicted
  entity bound to a cooked `NetId`, which only a direct `World::bind` makes. Each such
  record gives one pair, the key from the component's `player`, `input_tick` and
  `ordinal`, the `NetId` the record's own. No other record is read, and no baseline:
  `World::load_region` refuses a baseline that carries the component
  (`crates/ecs/README.md`, "Snapshots and bulk copy"), so a `RemoveComponent` or a
  `SetField` of it names a column no baseline has and its section cannot load. The pairs
  are therefore exactly the binds the loads of the sections would make, whichever load
  and in whatever order.
- They are every bind the saving world held. Between two steps, with no unjournaled edit
  since the last, a `Server` world holds a bind for exactly the entities with a predicted
  origin that reside in a loaded region or in the kept state of an unloaded one
  (`crates/sim/README.md`, "Saves and loads", which also names the two cases outside
  it), and the sections of a save point are those regions: the loaded regions' exports
  and the server's store (`lactose_app::Server::save_point`). Which binds a save carries
  is therefore no choice of this crate's: the bind of every entity it holds, and none of
  a despawned entity, which no section holds and no server keeps past the step of a
  despawn made in a step. An entity despawned through `world_mut()` between steps, an
  unjournaled edit, keeps its bind until the next step ends, so a save taken in between
  starts a process without a bind the saving world still holds.
- The container did not change for it (`CONTAINER_FORMAT_VERSION` was 1 then), no golden
  byte and no pinned digest moved, and a save written before D142 loads as it is, since
  its sections always held the origins; what was missing was the load's use of them.
- It refuses what no export holds, with `InvalidData` naming the prediction key, the
  `NetId`s and the regions, in the order the sections were given: one prediction key
  under two `NetId`s, in one section or across two, and one `NetId` under two prediction
  keys across two sections. `lactose_app::load` runs it over every section before any
  world exists, so a spliced save fails there, not at the load of the second row hours
  in. Records that fail `check` are `InvalidData` (no value of `ecs::predicted_origin` is
  invalid: every bit pattern of its size is one, and an overlay holds no value of another
  size); a section that carries the component at another schema or layout digest
  than the table's is `VersionMismatch` (`Loader::migrate` first); a section that carries
  it under a table that lacks the type is `NotFound`.
- The cost is one pass over the records with a binary search among the components of each
  record that carries whole components; nothing else is decoded. It reads every section,
  which `lactose_app::load` holds in memory at milestone 1; a load that reads a section
  only when its region is wanted takes the same value from the block
  (`ContainerIndex::binds`, "Streaming" below).
- The relevance message carries no binds. A client stores an owner that a region document
  names under its `Net` key until it learns the owner's bind, from the stream or from the
  document of the owner's region, when `World::bind` rewrites the row; `OwnedBy` is
  neither replicated nor corrected on a client (D141), and nothing there is saved.

**Streaming** (architecture sections 14, 15.2 and 15.4; D175; `tests/stream.rs` holds each
rule)

- This crate still names no store. A baseline reaches `Loader::stage` and `Loader::bundle`
  as the `Baseline` it always was; the caller fetched it
  (`lactose_asset::RegionBaseline::lookup`) and holds it. So every function here stays
  pure over its arguments, runs on whichever worker the caller chooses, and is tested
  without a store; `crate-tiers.toml` gives it no edge to `lactose-asset`, the
  `[exceptions]` edge D175 left unused having gone with `persist-stream`.
- `RegionRecords::cooked(region, seed, baseline_hash)` is a region in its cooked state:
  no overlay, no resource, no transient key. It passes `check`, and it is what a region
  with no section in the save and none kept by an unload loads from, with the seed and
  the baseline hash the cooked layout gives (`lactose_bundle::LayoutEntry`).
- `RegionRecords::assets(schemas)` is every asset the records name: each asset reference,
  at any depth, in the components a `Spawn`, a `SpawnFromBaseline` or an `AddComponent`
  carries, in the field a `SetField` writes, and in each persistent resource, with
  `AssetId::NONE` left out. A transient component names nothing, being taken by presence.
  A baseline row no record touches is not read: its assets are in `Baseline::assets` by
  the cooker's rule. One rule decides which fields name a region's assets, for this
  reader and for the live one (`lactose_sim::RegionLifecycle::take_resident_assets`,
  `crates/sim/README.md`, "Streaming"): the fields a save writes, those of persistent
  components and of persistent region resources; a transient or a derived component is
  read by neither. The live reader learns of a value from the structural log, so a
  persistent region resource and a field written in place are read here and not seen
  there: a region that reloads has them in its set, and one that stayed loaded does not
  have them in its table. A test that compares the two tables keeps both out of what it
  names beyond the baseline's set. The records are at the table's schemas
  (`Loader::migrate` first): `NotFound` for a type the table lacks, `VersionMismatch` for
  another schema or digest.
- `Loader::stage(records, baseline)` is the first half of a load against the region's
  current baseline, in order: `migrate`; `RegionRecords::rebase` onto `baseline` if the
  records name another, returning what it dropped; then the region's set, the union of
  `baseline.assets()`, `baseline.spawnable()` and `assets` of the result. Records made
  against `baseline` at the registry's schemas come back equal. `Loader::bundle` over
  `StagedRegion::records` and the same baseline is the second half, once the caller's
  store has resolved and pinned `StagedRegion::assets`; `stage` validates nothing that
  `bundle` validates. The dropped records go nowhere yet ("Not in this crate yet", the
  re-homing pass): a caller counts and logs them.
- Container format 3 (`CONTAINER_FORMAT_VERSION` is 3; `tests/format.rs` pins a
  format-3 file's golden bytes and refuses the format-2 golden bytes with
  `VersionMismatch`; no save had shipped, so nothing converts one). Two things moved:
  - The block gains, after the last index entry and before its hash, one bind list for
    each entry, in index order: a `u32` count, then each bind as the prediction key's
    player (`u64`), input tick (`u32`) and ordinal (`u32`) and the `NetId` (`u64`),
    strictly ascending by key. A reader refuses a list out of order, a player over
    `u32::MAX` or a zero `NetId` (`InvalidData`). The block's hash covers the lists,
    and an entry count is refused unless the block holds an entry and a list's count for
    each.
  - A section's content gains, after the transient keys: the table's presence (`u8`,
    zero or one) and, when present, a `u32` count and each entry as asset ID and
    version (`u64` each), strictly ascending by ID, the ID never `AssetId::NONE` and the
    version never zero; a reader refuses anything else (`InvalidData`). The section's
    hash in its entry covers it.
  The preamble, the header fields, the index entry and everything else in a section
  are format 2's. The overlay inside a section keeps `lactose-bundle`'s own overlay
  format, which the baseline's format 3 does not move (`crates/bundle/README.md`,
  "Formats").
- A section's binds are `RegionRecords::binds` of its records: one pair for each record
  that carries whole components and `ecs::predicted_origin` among them, read through the
  schema the overlay itself carries for the component, by field ID, so no table and no
  migration is needed and a section written by an older build gives the same pairs.
  `encode_section` and `encode_section_with` compute them; `EncodedSection::binds`
  yields them; `assemble` writes them in the block in index order, and `index` reads
  them into the field `ContainerIndex::binds`, one list for each entry of `regions` in
  the same order, allocating a list only for an entry that has a bind.
  `ContainerIndex::binds()` is their union over a file, and `Container::binds(sections)`
  over sections not yet assembled; each is the value `Loader::binds` gives over every
  section of the same save, and each refuses what it refuses: one prediction key under
  two `NetId`s, one `NetId` under two prediction keys, `InvalidData` naming them and the
  regions.
- `EncodedSection::decode()` is `decode_section` with the table, and it checks that the
  records' own binds are the ones the section states (`InvalidData`): a block and a
  section that disagree are a spliced file. `Container::decode` runs the same check for
  every section. `decode_section` reads the records and passes over the table.
- The section's table is the one the region had entered the tick with when the section
  was written, which the writer passes to `encode_section_with`. It is not part of
  `RegionRecords`, as a bundle's table and a relevance message's are not: the caller
  supplies it, and `SectionContent` returns it beside the records. A load compares it
  with the table its store resolves for the region's set. Equal, the region sees the
  assets it was saved with, and section 15.5's hash equality between a save and its
  load is owed. Unequal, the store has published since, or the set has changed: the
  region loads with the store's table, since a store publishes one version of an asset
  at a time and cannot serve the saved one, and the caller counts it. The mode is not
  in a section: under `Anchored` the policy decides it at every sync point, and under
  `Directed` the caller does.
- The in-memory `Container` holds records and no table: `Container::decode` drops each
  section's table and `Container::encode` writes none. It is the whole-file form for
  tools and tests; a writer that must keep tables assembles from sections.
- `Container::carry(index, region, section)` is the section as `encode_section_with`
  made it, rebuilt from the index entry, the block's bind list and the section's bytes
  as they lie in the file, with `offset` zero. It checks the bytes' length and hash
  against the entry (`InvalidData`) and decompresses nothing. A carried section keeps
  the schemas it was written under: the header's schema hash is the writing build's,
  and each section's own schemas decide how it loads, as they always did.
- A streamed load, in the calls of this crate: at start, on any thread, `index_len` and
  `index` over the front of the file, `ContainerIndex::binds` for
  `SimulationBuilder::binds`, and `carry` for each entry, which is the integrity check
  of every section before a world exists. When a region is wanted, on a background
  worker: `EncodedSection::decode`, `Loader::stage` over the records and the region's
  current baseline, and, once the store has pinned the set, `Loader::bundle`. So a
  damaged file fails at start, and a section whose content cannot load (a migration that
  is missing, a record that does not fit) is refused when its region is wanted, alone,
  with nothing loaded; the others load. That second half is later than
  `lactose_app::load` refused it before D175, which decoded and validated every section
  first: the price of not reading every section and every baseline at start.
- A streamed save: `from_export` and `encode_section_with` for each region the session
  holds records of (loaded at the save point, or kept by an unload), `check_sections`
  over those records, and `assemble` over them and the carried sections of the regions
  the session never read. `check_sections` cannot read a carried section: it was
  checked by the save that wrote it, and a world's own exports cannot fail the check
  against it (D142), since a load gives the world its counter and its binds from the
  same file. A direct spawn under a `NetId` the carried section holds is the exception
  (`crates/app/README.md`, "Saves and loads").
- A cooked entity that one section spawns from the baseline while it is still an
  unchanged row of its home region's baseline is not found at start by a streamed load:
  a cooked `NetId` does not name its home region, so the check would take every
  baseline of the world, which is what streaming does not read. The world refuses the
  second of the two regions when it loads (`World::load_region` finds the entity live,
  a `LoadFailure`), and no world's own save holds such a pair: the home's section
  destroys a cooked entity that left.
- Determinism: every function here is a function of its arguments. A region's records,
  its staged set, its section's bytes and a save's binds are the same on every machine
  and whatever order the regions were worked in; the table a load ends with depends on
  what the store publishes, which is recorded input where it enters the tick
  (`crates/sim/README.md`, "Streaming").

**Saving and loading: who calls what, on which thread** (architecture sections 5.1, 15.3
and 15.5; D124, D126)

- The save, in order: at a sync point `Simulation::save_point` copies persistent columns
  of every loaded region on frame-critical workers (the save pass, one child per region)
  and hands the timer root a `SavePoint`; `app` then spawns background tasks
  (`Executor::spawn`, the background class), one per region, each `from_export` over its
  export, the region's `Arc<Baseline>` from the store and the shared `SchemaTable`; then
  `check_sections` over every region's records; then one `encode_section` task per region
  and one `assemble`; then the bytes are written to a temporary file beside the slot,
  synced, and renamed over the slot: `app` writes it with `lactose-io`'s `Io::replace`
  (`Headless::save`). Nothing in this crate touches a world, an executor or a
  file: every function is pure over its arguments, and every type crosses threads
  (`lib.rs` asserts it), which is what lets `app` place the work. A failed `from_export`,
  `check_sections`, `encode_section` or `assemble` loses nothing: each is a pure function
  that returns an error and no partial value, the simulation runs on, nothing has been
  written, and the slot keeps its previous save. Measured at 100k rows (Apple M1,
  release; `docs/verification.md`): `from_export` and `encode_section` together take
  about 19 ms per region with a tenth of its rows changed and 41 to 63 ms when every
  row is new to the baseline.
- The load: on a background task `index_len` and `index` over the front of the file, then
  `decode_section` over each wanted region's bytes (or `decode` over a whole file), then
  `Loader::bundle` per region; the bundles cross into the simulation through
  `TickInput::loaded` at an input sync point, the one path a region load has. A fresh
  process builds with `SimulationBuilder::tick(header.tick).next_net_id(header.next_net_id)`
  and `.binds(loader.binds(&sections)?)` over every section of the file, whether or not its
  region loads in the first frame ("Binds" above; D142), and loads every section in its
  first frame, every player joining again in the same frame; `Loader::bundle` validates
  everything before anything loads, and the sync point validates again before
  `create_region`, so a refused region changes nothing.
- `Loader::bundle(records, baseline, mode, assets)`, in order: `records` passes `check`;
  `baseline.content_hash()` must equal `records.baseline_hash` (`VersionMismatch`: rebase
  first); the records are migrated (above), the overlay kept as the same `Arc` when
  nothing differs; the overlay passes `Overlay::check_against(baseline)`; every value a
  record or a resource carries is validated against the registry, a transient component's
  by presence alone since the loader zeroes it; a baseline column whose schema is not the
  table's is `VersionMismatch` here rather than at the sync point. The bundle is then the
  seed, `mode`, the baseline, the migrated overlay and resources, the transient keys and
  `assets`. `mode` is honoured under `RegionControl::Directed` and ignored under
  `Anchored`; `assets` is the table `app` resolved from its store and pinned, or `None`,
  in which case the region waits `Frozen` for a table through `TickInput::assets`.
- The reload paths are all this one path. One frame in place: `unloaded` every loaded
  region and `loaded` the bundles of the save, or of the `RegionExport`s the unload left
  in the lifecycle (both are `from_export`). Two frames: the unload, then
  `take_exports` through `from_export` and `bundle` into the next frame. A fresh process:
  above. Section 15.5's first test holds through them because the save holds everything
  the next step reads (no channel entry is in flight between ticks, D126) and the
  physics sync rebuilds a fresh solver on a reload (D124), under the table-and-mode
  condition stated under "Policy"; its fourth test is hash equality without physics and
  D124's tolerance with it. For a fresh process that leaves a saved region unloaded, the
  first test holds because the world is built with the save's binds ("Binds" above; D142):
  without them a row whose owner has a predicted origin and resides in the region left
  unloaded is stored under the owner's `Net` key, and the fresh process hashes apart from
  the original.
- The relevance message is `from_export` then `to_relevance`, run by the server's `app`
  between runs on the export it takes for the region; `net` sends it and the client's
  `app` builds the bundle with `RegionRelevance::to_bundle`, never through `Loader` (the
  two sides share a build by the handshake's protocol hash, so nothing migrates on the
  wire).

## Not in this crate yet

- Field-level records: the diff writes a changed component whole and never `SetField`,
  and migration refuses a persistent component's `SetField` under a changed schema (a
  transient type's is dropped, its value loading zeroed), at the two costs stated under
  "The diff" (an overlay a large factor bigger, before the compression of the save or the
  message it is in, for a large component with one changed field; a content patch not
  reaching the untouched fields of a component the save touched). The verification row
  D129 adds measures both on the milestone 3 scenes and decides whether the diff gains a
  per-component rule and the migration a rule for partial values; the record kind and the
  loader already accept them.
- The re-homing pass after `rebase`: dropped records of a cooked entity the patch moved
  are applied to the section of the region whose patched baseline has it, a `Destroy`
  staying a `Destroy` there and an `AddComponent` an `AddComponent`, and a region the save
  lacks gets a new section; records of an entity no patched baseline has are discarded.
  Milestone 5, with content patches.
- Migrations with no `MigrateFn` expression, each refused today and additive to
  `Migrations` when a game needs it: a removed type (`NotFound`; a declared drop,
  `Migrations::drop_type`); a renamed type, whose new name is a new key (the old key is
  then a removed type; a declared rename); a component split into two or merged from two
  (a declared cross-type step). Fields within one component, a renamed field or `#[value]`
  type, the layout of a type that stays transient, and a persistence change (restored
  from a zero value or dropped, "Migrations"; a component made persistent is read from
  its saved version, so a bump since then needs its steps) need none of these; a renamed
  enum variant or a reorder of its variants' declarations needs only a bump and a step
  that changes nothing ("Schemas").
- A save that pins its regions' assets. Format 3 carries each region's table
  ("Streaming" above), which lets a load tell whether it got the same assets; it cannot
  make the store serve the saved versions, since a store publishes one version of an
  asset at a time and a hold follows it (`crates/asset-api/README.md`, "A hold on an
  exact `VersionTable`"). Until a store can, the condition under "Policy" holds, and the
  table is how a load knows it does not. A region's mode is not carried and is not
  planned: the policy or the caller decides it.
- The disk-full and corrupt-save policies of architecture section 19 (milestone 4): `app`
  holds the policy; this crate's part is that a damaged section is refused on its own,
  before anything is read into a world, and the other sections stay readable.
- A baseline fetched by this crate. D175 keeps the baseline an argument: the caller holds
  it in its store and hands it to `Loader::stage` and `Loader::bundle`, so this crate has
  no edge to `lactose-asset`; `persist-stream` removed the unused `[exceptions]` one.
- The cooked-home check of a streamed load, at start: "Streaming" above says why the
  world's refusal at the second region's load stands in its place. A tool that reads
  every baseline of a cooked world can run `lactose_app`'s milestone 1 check offline.
- Player portability between hosts (architecture section 22.1, milestone 4).
- A serde bridge in `lactose-reflect`: not needed by this crate, whose documents are
  `lactose-bundle`'s canonical encodings and the container's (D129 proposes the
  amendment).

## Proof for D175

Each row is a test, by its name and file, and the sentence it holds. None records under
SOUR, since none runs a simulation: the section 15.5 tests drive a `World` directly.

The golden records of `tests/format.rs` name their baseline by a constant hash
(`BASELINE_HASH`), as `lactose-bundle`'s golden overlay does, and not by the hash of a
baseline the test builds. So the container's golden bytes pin the container's encoding
alone: the baseline's move to format 3, which `cook-region` makes, moves none of them. The
version 1 container that `tests/migrate.rs` pins is another matter: it holds the hash of a
baseline the test builds, so a baseline format moves its bytes, and format 3 re-pinned them.

| Test | What it holds | File |
|---|---|---|
| `the_records_of_a_cooked_region_pass_check_and_bundle_over_their_baseline` | `RegionRecords::cooked` passes `check`, bundles over its baseline with the seed given, and round-trips through a section | `stream.rs` |
| `the_assets_of_records_are_what_their_residents_name` | Row 66: a runtime spawn's asset, a migrated cooked entity's, a component added to a cooked row and a resource's are read; `NONE` and what only an untouched baseline row names are not; a cooked region names nothing; a table that lacks a type is `NotFound` | `stream.rs` |
| `the_assets_of_records_are_read_at_any_depth_and_at_a_fields_offset` | Row 66 at any depth: a reference inside a `#[value]` struct and two inside an array, behind a plain field, are read; a `SetField` is read at its field's offset, so a plain field after a reference names nothing and a nested struct's reference is read; a transient value whose bytes are not zero names nothing; records at another version of a type the table holds are `VersionMismatch` | `stream.rs` |
| `stage_migrates_rebases_and_reads_the_set` | Row 144: against their own baseline the records come back equal with nothing dropped and the set is the baseline's with the residents'; against a re-cooked baseline the hash is the new one, the record of a row that is gone is returned as dropped, the set follows, and `bundle` takes the result. The set's third part, `Baseline::spawnable`, is held by the row below | `stream.rs` |
| `stage_holds_the_baselines_spawnable_set` | Rows 66 and 144: against a re-cooked baseline with a spawnable set (`Baseline::with_spawnable`, which leaves out what the asset set holds), the set is the baseline's asset set, its spawnable set and the residents' assets | `stream.rs` |
| `a_section_carries_the_regions_asset_table` | The table round-trips beside the records, `None` when none was given, the section's hash covers it, and `decode_section` still reads the records | `stream.rs` |
| `the_index_holds_every_bind_of_the_save` | Row 159: a section's binds are its records'; `Container::binds` over the sections and `ContainerIndex::binds` over the front of the assembled file each equal `Loader::binds` over every section | `stream.rs` |
| `a_section_is_carried_to_the_next_save_without_being_read` | `carry` gives the section as it was made; a save assembled from an encoded section and a carried one is byte for byte the save both were taken from; damaged bytes, short bytes and an unknown region are refused | `stream.rs` |
| `binds_beside_the_index_refuse_what_no_export_holds` | One prediction key under two `NetId`s, and one `NetId` under two keys, across two sections are `InvalidData` from `Container::binds` and from `ContainerIndex::binds` over the file the sections make; one key under two `NetId`s within one region's records is `InvalidData` from `RegionRecords::binds` and `encode_section` | `stream.rs` |
| `a_block_list_that_is_not_its_sections_binds_is_refused` | A bind moved from one region's list to the other's, the union unchanged, is read by `index` and `ContainerIndex::binds` and is `InvalidData` from `decode_region` and from `carry` then `EncodedSection::decode` for each region, and from `decode`, and so is a key stated under another `NetId`, its list's length and keys unchanged; a player over `u32::MAX` and a list out of order are `InvalidData` from `index`; an index with a list fewer than its entries is `InvalidData` from `ContainerIndex::binds` | `stream.rs` |
| `a_fresh_world_given_the_binds_reads_an_owner_whose_region_is_not_loaded` | A row owned by a bound predicted entity of a region not loaded: in a fresh world given the binds beside the index, the loaded row's `OwnedBy` is the predicted key, as in the world that saved it; without them it is the `NetId`; the export is the save's either way | `stream.rs` |
| `a_region_unloaded_and_reloaded_through_its_section_keeps_its_persistent_columns` | Section 15.5, "unload and reload a region; persistent columns match", for every kind an unload writes: `Spawn` (a runtime spawn with an owner and a transient value, and a predicted spawn bound to a runtime `NetId`), `SpawnFromBaseline`, `Destroy` (despawned, and moved away), `AddComponent`, `RemoveComponent` and `OwnershipChange`. Region A is saved beside B with a table, unloaded, and reloaded through `index`, `carry`, `EncodedSection::decode`, `stage` and `bundle`; its export equals the one it was saved from, in the world that unloaded it and in a fresh world. An export writes a bound key by its `NetId`, so the export does not show the binds; the row above does | `stream.rs` |
| `a_set_field_loads_through_its_section_to_the_column_it_writes` | The one kind no unload writes, since the diff writes a changed component whole (D129): a hand-built `SetField` of a baseline row's asset reference loads through a section, `stage` and `bundle` to the export of a world that wrote the whole component, and `stage`'s set names its asset | `stream.rs` |
| `golden_container_bytes` | The golden bytes of a format-3 file whose one section holds a table of two assets and two binds, the binds ascending by key the other way from their `NetId`s; the index, `carry` and `decode` read back the records, the table and the binds | `format.rs` |
| `the_format_2_golden_bytes_are_refused` | The last format-2 golden file is `VersionMismatch` from `index_len`, `index`, `decode` and `decode_region` | `format.rs` |
| `the_section_and_the_block_are_laid_out_as_stated` | The table after the transient keys, absent and present, and the bind list after the last entry, are where `src/container.rs` states them | `format.rs` |
| `the_index_is_read_from_exactly_its_prefix` | Reading the index allocates its entries, the overlap check's view of them, the lists' vector and one list for each entry that has a bind, and nothing for an empty list | `container.rs` |
| `content_that_is_not_canonical_is_refused` | A table's presence byte of two, descending or repeated IDs, a zero ID and a zero version are `InvalidData` | `container.rs` |
| `lying_counts_in_a_section_allocate_nothing_for_them` | A table's lying count allocates nothing for it | `container.rs` |

## Proof for D142

Each row is a test, by its name, and the sentence it holds. The first two are the
whole-project review's probe D1 and its control, adopted beside the section 15.5 tests; a
test that records under SOUR is added to `[harness] tests` in `tools/xtask/ci-policy.toml`
in the commit that adds it. Both record, under every mode of SOUR's matrix, repeat, chaos
and each layout capacity included.

| Test | What it holds | File |
|---|---|---|
| `a_fresh_process_that_leaves_a_predicted_owners_region_unloaded_hashes_equal` | Regions A and B loaded from their baselines; an entity with a predicted origin spawned in B and bound; a cooked row of A given to it; both regions saved through the container's bytes; B unloads in the original, which then reloads A in place from the save. A fresh process decodes the bytes, builds with the header's tick and counter and `Loader::binds` over both sections, and loads A alone. The row's `OwnedBy` is the predicted origin in both, before any step, and the hash of A is equal then and after each of K ticks; B then loads in both and they stay equal; the records the fresh process exports for A are the save's. Built without the binds the fresh process stores the owner's `Net` key and hashes apart, which is the failure the test names | `reload.rs` |
| `an_owner_with_a_net_key_in_an_unloaded_region_hashes_equal` | The control: the same history with an owner whose origin key is its `Net` key. Equal with the binds and without them, so the difference above is the bind | `reload.rs` |
| `the_binds_of_a_saved_world_are_what_its_loads_bind` | A world saved through `export_region` and `from_export`, never hand-built records, holding: a predicted spawn bound to a runtime `NetId` (a `Spawn` that carries the origin); a predicted entity bound by a direct `World::bind` to a cooked `NetId` that is no row of its region's baseline (a `SpawnFromBaseline` that carries it); one bound to the `NetId` of a cooked row of the baseline that was despawned first (an `AddComponent` of the origin); rows without an origin; and a region in its cooked state. `binds` gives exactly those three pairs; a world that loads every section, in either order, holds exactly those binds; and a world built with them loads each section alone to the export the save was made from, each of the three entities under its predicted origin | `binds.rs` |
| `a_save_points_binds_are_the_worlds` | After every step of 200 seeded histories of predicted spawns, despawns, moves, unloads and reloads over two regions, driven through `Simulation::step`: `binds` over the records of every region, the loaded ones' exports and the unloaded ones' kept records, holds a prediction key exactly when the world holds a bind for it, with the same `NetId`, for every key the history made | `binds.rs` |
| `binds_refuse_what_no_export_holds` | One prediction key under two `NetId`s in one section, and across two sections; one `NetId` under two prediction keys across two sections; each `InvalidData` naming the key, the `NetId`s and the regions in the order given. Records that fail `check` are `InvalidData`; nothing is returned. The same pairs once each are read. (A value that is not a valid `PredictedOrigin` cannot be built: every bit pattern of its size is one, and `Overlay::new` refuses a value of another size) | `binds.rs` |
| `binds_read_records_at_the_registrys_schema` | A section that carries `ecs::predicted_origin` under another layout digest than the table's, at the table's version, is `VersionMismatch` naming the type; one that carries it at an older version is `VersionMismatch`, and the same section through `Loader::migrate` with a registered step is read | `binds.rs` |
| `a_direct_runtime_spawn_above_the_counter_moves_it_and_its_export_passes_check_sections` | Replaces `a_direct_runtime_spawn_above_the_counter_fails_check_sections_though_assemble_writes_it`, which pins the behaviour D142 ends: the world's counter is above the spawned `NetId`, the header made from it passes `check_sections` over the world's own export, and a later allocation is not that `NetId`. The counter rule itself stays held by the spliced sections of the test beside it | `container.rs` |

The container's golden bytes (`tests/format.rs`) do not move, and no test of "Proof for
milestone 1" changes but the one named in the last row.

## Proof for milestone 1

The crate is listed under `[harness]` in `tools/xtask/ci-policy.toml`: its reload tests
step a simulation, so they record under SOUR (`tests/glue/mod.rs` is the glue). The tests:

| What | How |
|---|---|
| The diff | `tests/diff.rs`: a world with every change kind (a destroyed, a moved-in, a moved-out and a spawned entity; a component added, removed and changed; a transient component present and absent; an owner set, changed and cleared) exported and diffed gives exactly the records of the table above, in canonical order, with the transient's bytes zeroed; a NaN written to a scalar of a spawned, a moved-in and a gained component, and to a persistent resource, is asserted on by a debug build naming the byte and the type, and written canonical by a release build, while a NaN in a transient column asserts nothing and is zeroed, and an odd NaN decoded under an older version is written canonical by `Loader::migrate`'s step with no assertion; the digest is equal under every `layout_mode` capacity, order and seed and with one and four workers; the empty diff is `None`; a key the table lacks and a resource among components are refused as stated and nothing is produced; a baseline column under another schema is `InvalidData` from the diff and `VersionMismatch` from `bundle` when the type is persistent, and accepted by the diff but `VersionMismatch` from `bundle` when it is derived; a persistent resource's odd NaN is canonical in the bytes `Loader::migrate` returns for decoded records, and in the save in a release build, its negative zero kept; the relevance message's resources equal the save's and `Cooked` exactly when the overlay is `None`; an entity owned by a cooked owner that moved to the other region and one owned by a runtime entity there save with the owner's `Destroy` and their `OwnershipChange`, the same with the owners' region unloaded, and reload to the same records in either order; a self-owner and the write that closes a two-entity cycle are refused by the world and the region saves as before; 200 seeded histories of spawns, predicted spawns bound to a fresh `NetId`, owner writes, moves, despawns (one followed by a write that names the dead entity), refused alone forms, unloads and reloads over two regions, the server's horizon passed after each step, keep the world a forest with every live row listed in its live owner's `owned_by`, `from_export` never failing, every unload's records reload (a reload changes nothing but owner edges it breaks, each a row's edge to a live entity of the other region whose chain of owners returns to the row, and some history reaches one), and a restart in either order loads and round-trips exactly |
| Round trip | `tests/roundtrip.rs`: the diff's overlay loads back through `World::load_region` and `insert_region_resource_erased` into a world that exports the same `RegionRows` (the ECS's `bulk.rs` does this with a hand-built overlay); `SchemaTable`'s schemas are accepted by the loader for every type of a registry with nested structs, arrays, enums and padding; `decode(encode(c)) == c`; `index` and `decode_section` agree with `decode` section by section, and `assemble` of sections made in any order equals `encode`; golden container bytes in `tests/format.rs`; a type with a zero-size field is refused at registration, naming the type and the field, so the table builds and a world that could not register it refuses a baseline naming its key with `NotFound` rather than panicking |
| Canonical records | `tests/records.rs`: `check` refuses `Some` of an empty overlay, a `baseline_hash` other than the overlay's, unsorted or duplicate resources, schemas or keys, a schema that is not its resource's, a transient key that is also a resource's type, each naming the failure; `insert`, `encode_section` and `Loader::bundle` refuse the same and change nothing |
| Rebase | `tests/rebase.rs`: records rebased onto a patch that re-homes a moved-in entity with an equal component, a changed one, a derived column, a transient it has and the owner it has equal `from_export` of the same state against the patch, digest included, with no record naming `ecs::owned_by` as a component, where `Overlay::rebase` alone gives more; a re-homed entity with no owner, another owner and the cooked owner gives `OwnershipChange { None }`, `{ owner }` and nothing; a patch to a component the save never touched loads, a patch to the saved value leaves no record and a patch to another value keeps the saved one whole, each equal to the diff of the state the rebased records load to; what the rebase drops (a `Destroy`, an orphaned `RemoveComponent` and `SetField`, the records of a row the patch removed) is `Overlay::rebase`'s dropped list and none of it is kept; another NaN in the patch where the decoded save holds the canonical one leaves no record (and where a release build's save of a live NaN holds it), and negative zero where the save holds zero keeps it; a result with no record is `None` with the resources alone and a region with no overlay only takes the hash; rebased records bundled, loaded and exported diff back to themselves; records at another digest than the table's are `VersionMismatch` and unchanged, and records that fail `check` are `InvalidData` and unchanged; a persistent `SetField` over a component the patch changed is applied to the patched value, its digest equal to that of the records `Overlay::rebase` keeps, loaded and saved |
| Section 15.5 and D124 | `tests/reload.rs`, with a small game as `crates/sim/tests/common` writes one: the original reloads in place at tick T through this crate's bundles, a fresh process loads the container's bytes, an untouched twin never reloads, all K ticks hash-equal with one store and the policy's modes (test 1 and 4; `tests/physics.rs` does the same with `lactose-physics-api`'s components, a joint and a contact, over its test backend included by path, where the reload, the fresh process and the twin are bit-equal in the hash, the backend's bytes and the handle rows at every tick, since that backend keeps no solver state the rows lack; Rapier's twin within D124's tolerance is `lactose-physics-rapier`'s own test); the two-frame path likewise; an unload and reload through `from_export` and `bundle` exports the same `RegionExport` (test 2); the save taken while a left player's row is kept |
| Migrations | `tests/migrate.rs`: a container written under `Health` version 1 (bytes pinned) loads through the step of the README's example and the world hashes as one saved at version 2 would (test 3); a newer version, a missing step, a field left over, a field unset, an invalid value and a persistent component's `SetField` under a changed schema are each refused as stated and nothing loads; a transient type's `SetField` is dropped under a changed schema and kept under an equal one, its value loading zeroed either way; the two steps of a chain run in version order, the second reading a field only the first's output has; equal versions are refused with `VersionMismatch` by the digest where the document schema is equal, one change per case: a nested reorder, discriminants renumbered in declaration order, the variants' names swapped over unchanged values (`{A = 0, B = 1}` to `{B = 0, A = 1}`), at the top level and as an array element, which only the names catch, the variants' declarations reordered, each name keeping its value (`{A = 0, B = 1}` to `{B = 1, A = 0}`), a variant renamed, a same-size type change; a transient component and a transient resource with a changed layout load zeroed with no step and no bump, a transient component with an unchanged layout leaves the overlay as the same `Arc`, and a persistent resource that became transient moves to the transient keys; a transient key whose type became persistent loads as the zeroed value with no step; a transient component whose type became persistent loads from a zero value under its saved version and digest, through its steps when the version moved since, and is refused with `VersionMismatch` when its layout moved without a bump; a restored zero that fails validation is `InvalidData`; a type that became `derived` is dropped, an overlay it emptied becoming `None`, and the world rebuilds it; a resource migrates under the schema and digest the section carries; an overlay whose types match comes back as the same `Arc` with the same digest; a second step for one (type, version) is refused; a type the cooked baseline carries (`Health` cooked at version 1 and re-cooked at version 2): the version 1 save, through the container, is refused by `bundle` against either baseline and by `rebase` before it migrates, and migrated, rebased onto the re-cook and bundled it equals the native version 2 save (a changed value, one equal to the re-cook once migrated and left with no record, a removal, a spawn) and loads a world whose hash and export are the native world's |
| The schema hash and the digest | `tests/schema.rs`: a golden hash and golden digests for a small registry; equal across registration order and with a derived type added or a tracking flag set; the hash changed by a version bump, a field ID, offset, size, primitive tag or kind, a type's size, a role and a persistence change, the digest by every layout change and by none of the rest, one change per case against one base type: a nested reorder, discriminants renumbered in declaration order, the variants' names swapped over unchanged values (`{A = 0, B = 1}` to `{B = 0, A = 1}`), at the top level and as an array element, which only the names catch, the variants' declarations reordered, each name keeping its value (`{A = 0, B = 1}` to `{B = 1, A = 0}`), a variant renamed, a same-size primitive change (`u64` to `i64`, `u64` to `Scalar`), and an array element's primitive, nested order and enum changed, each changing the digest; a renamed field, `#[value]` struct or enum type leaving both equal; `from_registry` refuses a raw float, a foreign scalar tag and a 20 KiB persistent resource |
| The container's caps and the prefix read | `tests/container.rs`: a preamble too short, a wrong magic, a wrong version, a block over the cap, a damaged block hash, a non-ascending index, an entry inside the block, past the cap or overlapping another, an entry over the section cap, a section of another length, another hash or another decompressed size, and a section whose content states another region, seed, baseline hash or overlay digest than its entry are each refused as stated, with an allocation bound checked by a counting allocator in the test; `index` over exactly `index_len` bytes equals `index` over the file; one damaged section fails alone and every other section decodes; two sections that spawn one runtime `NetId`, two that spawn one cooked entity from the baseline, and a counter at or below a spawned runtime `NetId` are refused by `decode` and `encode` naming the `NetId` and the regions, while each section decodes alone and either alone is a save, and what each refusal prevents is shown: the second region's load finding the entity live, the server handing the ID out again; a section that spawns a cooked entity while another section changes it as a row of its baseline, with the spawning region above and below the home, and two sections that change one cooked row, are refused naming both, while the play the move happened in (the home destroys it) is a save, and a home that leaves the row unchanged passes `decode` and its region's load finds the entity live (`app::load` refuses it); a world's direct runtime spawn above its counter passes `assemble` and fails `check_sections`; the two orders the check rests on (records ascending by `NetId`, runtime below cooked) are pinned over a section with every record kind, its highest runtime spawn refused at a counter equal to it |
| The consumers | `tests/sketch.rs`, type-checked: `app`'s save with per-region sections, the relevance message, the loads (fresh, in place, two frames, one region from a prefix and a section, the corrupt-save read), a game crate's migration, the shape of the tests above |
