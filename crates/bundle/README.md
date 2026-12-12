# lactose-bundle

The region bundle format shared by RICOTTA, SILO, SKIM and MILKMAN: how a cooked entity gets
its identity, what a region's cooked baseline is, what an overlay against it is, and which
regions a cooked world has.

| | |
|---|---|
| Tier | foundation |
| Determinism boundary | inside |
| Unsafe | none, `#![forbid(unsafe_code)]` |

It depends on `lactose-core` and on `lactose-asset-api`: for `AssetSet`, and for what makes
the region layout an asset of a store (`Asset`, `AssetId`, `AssetKind`, `CookedAsset`,
`Loader`). It does not depend on `lactose-reflect` or `lactose-ecs`: component and field
bytes are opaque here, stored under their `ComponentKey` and `FieldId`, and a region and its
cell are plain integers.

**Status: implemented (D175).** The baseline at format 3, with its spawnable set, the
overlay at the bytes it had, and the region layout at format 1, each with golden bytes in
`tests/format.rs`. `tools/cook` writes a world's baselines and its layout from a scene
source (`tools/cook/README.md`, "The step from a scene source to its regions").

## What it holds

| Item | Purpose |
|---|---|
| `AuthoredGuid`, `cooked_net_id` | The one derivation of a cooked entity's `NetId` (architecture section 7) |
| `ComponentSchema`, `FieldLayout` | A component's schema version, size, layout digest and field layout, carried by every document that holds its bytes |
| `write_table`, `read_table` | A schema table's bytes as the documents carry them, for a format that embeds one (`lactose-persist`'s section) |
| `Baseline`, `Archetype`, `Column`, `BaselineRow` | A region's cooked entities as columns of raw component bytes per archetype, with the region's asset set |
| `Baseline::assets`, `Baseline::spawnable`, `Baseline::with_spawnable` | The two asset sets a baseline declares: what the cooked region holds, and what may be spawned in it (D175; the second from baseline format 3) |
| `RegionLayout`, `LayoutEntry`, `RegionLayoutLoader` | The cooked region layout: each region's cell, seed and current baseline, one asset under `RegionLayout::NAME` (D175) |
| `BASELINE_FORMAT_VERSION`, `OVERLAY_FORMAT_VERSION`, `LAYOUT_FORMAT_VERSION` | The format version of each kind of document, each its own |
| `Overlay`, `Record` | The seven record kinds of architecture section 15.2, keyed by `NetId` |
| `ComponentData` | One component's bytes |
| `Baseline::encode`, `Baseline::decode`, `Baseline::content_hash` | Canonical bytes and the baseline content hash |
| `Overlay::encode`, `Overlay::decode`, `Overlay::digest` | Canonical bytes and the overlay digest |
| `Overlay::check_against`, `Overlay::rebase` | Whether an overlay fits a baseline, and the patched-baseline rule |
| `MAX_COMPONENT_BYTES`, `MAX_DOCUMENT_BYTES` | The size limits |

## What each consumer needs

| Consumer | Needs | Where |
|---|---|---|
| `cook-region` (RICOTTA) | Write a baseline with both asset sets, and the layout of the world it cooked, as assets of a pack | `Baseline::from_rows(.., assets, ..)` then `with_spawnable`; `lactose_asset::RegionBaseline::cook`; `RegionLayout::from_entries` and `cook`, the pair `PackBuilder::add` takes |
| `lactose-sim` | The atlas of a cooked world without parsing anything | `RegionLayout::entries`, read by `RegionAtlas::from_layout` |
| `lactose-app`'s streaming driver (`stream-impl`) | Which baseline and seed a region loads with; the assets to hold for it | `RegionLayout::entry(region)`; `Baseline::assets` and `Baseline::spawnable`; `RegionLayoutLoader` for the store |
| `lactose-persist` (`persist-stream`) | Sections whose bytes do not move when the baseline's format does | `OVERLAY_FORMAT_VERSION` is the overlay's own |
| `lactose-net` (milestone 4) | The same overlay bytes on the wire | `Overlay`, unchanged |

## Rules a caller should know

**Cooked identity.** `cooked_net_id(scene, placement, child_path)` hashes three kinds of
authored GUID: the scene's own, the placement's, and the chain leading to the entity inside
what was placed. Nothing in it is a name, a path or an index, so renaming a scene file or
reordering siblings changes no ID. Every entity inside a multi-entity prefab needs an authored
GUID. RICOTTA checks the IDs of a whole world for collisions.

**Documents are immutable and canonical.** `Baseline::from_rows` and `Overlay::new` accept
their input in any order, sort it, and reject contradictions. Equal content means equal
values and equal bytes; a decoder accepts only the canonical bytes.

**Documents describe themselves.** Each carries a `ComponentSchema` for every component it
holds bytes of: schema version, element size, a 64-bit layout digest, and the offset and
size of each field by `FieldId`. The caller supplies schemas as plain data from the
reflection registry (`lactose_ecs::document_schema` is the one derivation), and may pass the
whole registry. This crate checks that each schema is well-formed and that the bytes stored
under it have its size. A save written under an old schema can therefore be decoded field by
field by a build that no longer knows that layout. The digest is opaque here: it sees what
the fields cannot (a reorder inside a nested struct, a same-size type change, renumbered
discriminants), it is part of a schema's equality and of the document's bytes, and the
loader compares it (`crates/ecs/README.md`, Regions).

**Baseline.** Rows are grouped by exact component set. Each column is the component's bytes
for every row, back to back, so loading an archetype is one copy per column: a reference is
loaded as exported, since it holds an origin key or an `AssetId`, each the same on every
machine, an owner excepted (architecture section 7). Rows are in ascending `NetId` order.

**A region's asset set.** A baseline declares two sets, disjoint and each ascending by ID.
`assets` is what the cooked region holds: every asset its rows name through an asset
reference at any depth of a component, and whatever the cook adds for the region itself (the
static-instance block, the collision mesh). `spawnable` is what may be spawned in the
region at run time and is not already in `assets`: the cooker's declaration, from the
region's spawners and what the game's data says they produce. `with_spawnable` leaves out
of it any ID `assets` holds, so the two never share one whatever the cooker passes. This
crate holds both sets and checks neither against the rows: component bytes are opaque here,
so the cooker, which has the registry, computes `assets` from the rows it writes, and a
cook whose set omits a row's asset is the cooker's defect and the cooker's test. Outside
this crate, the set a loaded region is given is the union of `assets`, `spawnable` and the
assets its residents name beyond both (`lactose_persist::RegionRecords::assets` for saved
records, `lactose_sim::RegionLifecycle::take_resident_assets` for a live region); the
store resolves that union to the region's version table. Both sets are part of the
baseline's bytes and so of its content hash: a baseline whose spawnable set changed is
another baseline, and records against the old one are rebased.

**The region layout.** One document per cooked world, the asset named
`RegionLayout::NAME`: for each region its `RegionId` bits, its atlas cell, the seed it is
created with when it loads in its cooked state, and the content hash of its current
baseline. Entries ascend by region; a region placed twice or two regions at one cell is
`InvalidData` when built and when decoded; two regions may name one baseline. The layout
does not declare its baselines as dependencies: a world reads the layout whole when it
starts and fetches each baseline, by `lactose_asset::RegionBaseline::id(entry.baseline)`,
when its region is wanted. A re-cook that changes a region publishes its new baseline
under a new name and the layout again, as a new version of the one layout asset. A region
that loads from saved records takes the seed its records carry and not the layout's, so the
random streams a save drew from go on after a re-cook.

**Formats.** Each kind of document has its own format version, in bytes four and five,
and a decoder refuses every other version of its kind with `VersionMismatch`; nothing
converts a document from one format to another.

| Document | Magic | This build | What moves it next | Rule when it moves |
|---|---|---|---|---|
| `Baseline` | `LBAS` | 3 | Nothing in milestone 3. Format 3 (`cook-region`, D175) added the spawnable set, a second ID list after the asset set | `lactose_asset::RegionBaseline`'s `FORMAT_VERSION` is `BASELINE_FORMAT_VERSION`, widened, by definition, and `lactose-asset`'s `the_kinds_version_is_the_documents` holds a cooked header's version to the bytes'; a baseline of another format is refused and re-cooked; the change pins golden bytes for the new format and a test that the old format's bytes are refused (`a_format_2_baseline_is_refused_and_a_format_2_overlay_is_read`) |
| `Overlay` | `LOVL` | 2 | Nothing in milestone 3 | An overlay names its baseline by content hash and holds none of its bytes, so the baseline's format 3 did not move it: a save's sections and a relevance message kept their bytes, and `overlay_matches_its_golden_bytes` did not change in `cook-region`'s diff |
| `RegionLayout` | `LLAY` | 1 | Nothing in milestone 3. New at format 1 (`cook-region`, D175) | `layout_matches_its_golden_bytes` pins its golden bytes; `RegionLayout`'s `Asset::FORMAT_VERSION` is `LAYOUT_FORMAT_VERSION` by definition |

Before D175 the two documents shared one private version constant, both at 2. Splitting it
changed no byte: the golden bytes of `tests/format.rs` are the ones they were.

**Overlay.** Each state of a region has one record set:

| Entity | Records |
|---|---|
| Runtime-spawned, residing here | `Spawn` with every persistent component, optionally `OwnershipChange` |
| Cooked in another region, residing here | `SpawnFromBaseline` with every persistent component, optionally `OwnershipChange` |
| Row of this region's baseline, changed | `AddComponent` (a whole component, also over one the row has), `RemoveComponent`, `SetField`, `OwnershipChange` |
| Row of this region's baseline, destroyed or moved away | `Destroy`, alone |

A cooked entity that moves from region A to region B is `Destroy` in A's overlay and
`SpawnFromBaseline` in B's, so B loads without A. `Overlay::new` and `Overlay::decode` enforce
what can be judged from the records alone, including that no entity is its own owner and that
the ownership records form no cycle among themselves. A `Destroy` says only that the entity is
no longer a row of this region, which a move to another region or an unload also is, so an
owner this overlay destroys is accepted; whether an owner exists is the applier's. These are
the format's only judgements of ownership, and a new one must be one the world refuses too
(`crates/ecs/README.md`, Regions, "Writing `OwnedBy` moves nothing"), or an export could fail
to be an overlay. `Overlay::check_against` judges what needs the baseline. Left to whoever
applies an overlay: that each owner exists, ownership cycles that pass through the baseline's
own ownership or through other regions, schema agreement or migration, and cross-region
references.

**Patched baselines.** An overlay records the content hash of the baseline it was made
against. If that differs from the baseline at hand, `Overlay::rebase` produces an overlay that
fits the patched one and returns the records it dropped, so `persist` can re-home those of an
entity the patch moved elsewhere. It keeps every runtime-spawned and migrated entity; drops
every record of a cooked entity that is no longer a row; drops `RemoveComponent` and
`SetField` of a component the row no longer has; and keeps `AddComponent`, which overwrites.
A migrated entity that the patch made a local row is rewritten as component records. The
result is a valid overlay for the patched baseline with the same meaning, not the one record
set of that state: a migrated entity the patch made a local row is rewritten as an
`AddComponent` per component it carries and a `RemoveComponent` per column it lacks, whatever
the values and whatever the column; `lactose-persist`'s `RegionRecords::rebase` applies the
result and diffs it again to the canonical set.

**Encoding.** Little-endian, `u32` counts, a magic and format version in front and the xxh64
of everything before it at the end. This build writes and reads format 3 of the baseline,
which added the spawnable set, format 2 of the overlay, which added the layout digest to each
schema of the table, and format 1 of the layout; a document of another format is refused
with `VersionMismatch`, so a document cooked before it is re-cooked ("Formats" above has
each kind's version and what moves it). That trailing hash is the content hash, and a
document keeps it, so `content_hash` and `digest` cost nothing. The layout tables are in the
crate documentation and on `Baseline`, `Overlay` and `RegionLayout`; golden bytes for the
baseline, with and without a spawnable set, the overlay and the layout are pinned in
`tests/format.rs`. Compression is not part of the format: `io` and `persist` wrap these
bytes.

**Untrusted input.** `decode` returns `lactose_core::Error` and never panics. It refuses more
than `MAX_DOCUMENT_BYTES` (256 MiB) before reading anything, checks every count against the
bytes that remain before allocating or looping, and takes data sizes from the schema table.
The hash detects damage; it is not a signature, so the structural checks do not rely on it.

**What a size cap buys.** On a 64-bit host decoding allocates at most eight times the encoded
length, and runs in time proportional to the length times its logarithm. The densest inputs
are an overlay of `Destroy` records (9 bytes each, held as 48-byte records) and a baseline of
one-row archetypes without components (16 bytes each, held in 96 bytes). A caller that
caps the byte length it passes to `decode` at N therefore caps the memory at 8 N; `net` should
choose N for overlays well below `MAX_DOCUMENT_BYTES`.
