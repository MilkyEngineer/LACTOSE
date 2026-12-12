//! A save under streaming (README, "Streaming"; D175): the records of a cooked region, the
//! assets a region's records name, the load of records against the region's current
//! baseline, a section's asset table, a section carried unread, and the binds beside the
//! index; and section 15.5's "unload and reload a region; persistent columns match" for
//! each record kind, through a section, `stage` and `bundle`. Format 3's golden bytes are
//! in `format.rs`.

#![forbid(unsafe_code)]

use crate::common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::*;
use lactose_asset_api::{AssetId, AssetRef, AssetSet, AssetVersion, VersionTable};
use lactose_bundle::{Baseline, BaselineRow, ComponentSchema, Overlay, Record};
use lactose_core::{
    ErrorKind, FieldId, NetId, PlainArray, PlayerId, PredictionKey, StableKey, Tick, xxh64,
};
use lactose_ecs::{
    OwnedBy, PredictedOrigin, RegionConfig, RegionId, RegionMode, World, WorldBuilder, WorldKind,
};
use lactose_persist::{
    Container, ContainerHeader, ContainerIndex, Loader, Migrations, PREAMBLE_BYTES,
    RegionIndexEntry, RegionRecords, SchemaTable, SectionContent,
};
use lactose_reflect::{Reflect, Registry, component, resource, value};
use lactose_sim::RegionExport;

/// A marker for typed asset references.
struct Model;

/// A component that names an asset.
#[component(key = "stream_test::skin", persistent)]
#[derive(PartialEq, Debug)]
struct Skin {
    #[field(id = 1)]
    model: AssetRef<Model>,
}

/// A region resource that names one.
#[resource(key = "stream_test::backdrop", persistent)]
#[derive(PartialEq, Debug)]
struct Backdrop {
    #[field(id = 1)]
    model: AssetRef<Model>,
}

/// A value that names an asset behind a plain field.
#[value]
#[derive(PartialEq, Debug)]
struct Look {
    #[field(id = 1)]
    tint: u64,
    #[field(id = 2)]
    model: AssetRef<Model>,
}

/// Assets below the top level: in a `#[value]` struct and in an array, after a plain field.
#[component(key = "stream_test::dressed", persistent)]
#[derive(PartialEq, Debug)]
struct Dressed {
    #[field(id = 1)]
    count: u64,
    #[field(id = 2)]
    look: Look,
    #[field(id = 3)]
    spares: PlainArray<AssetRef<Model>, 2>,
}

/// An asset first and a plain field after it, so a `SetField` of the second names nothing.
#[component(key = "stream_test::pair", persistent)]
#[derive(PartialEq, Debug)]
struct Pair {
    #[field(id = 1)]
    model: AssetRef<Model>,
    #[field(id = 2)]
    count: u64,
}

/// A transient component that names an asset, which no save holds.
#[component(key = "stream_test::glow", transient)]
#[derive(PartialEq, Debug)]
struct Glow {
    #[field(id = 1)]
    model: AssetRef<Model>,
}

fn model(bits: u64) -> AssetRef<Model> {
    AssetRef::new(AssetId::from_bits(bits))
}

fn skin(asset: u64) -> Skin {
    Skin { model: AssetRef::new(AssetId::from_bits(asset)) }
}

fn asset(bits: u64) -> AssetId {
    AssetId::from_bits(bits)
}

fn version(bits: u64) -> AssetVersion {
    AssetVersion::from_bits(bits).unwrap()
}

fn net(id: u64) -> StableKey {
    StableKey::Net(NetId::from_bits(id).unwrap())
}

fn key(ordinal: u32) -> PredictionKey {
    PredictionKey { player: PlayerId(4), input_tick: Tick(6), ordinal }
}

/// The game's registry with the two types that name assets.
fn registry_with_assets() -> Registry {
    let mut registry = registry();
    registry.register::<Skin>().unwrap();
    registry.register::<Backdrop>().unwrap();
    registry.register::<Dressed>().unwrap();
    registry.register::<Pair>().unwrap();
    registry.register::<Glow>().unwrap();
    registry
}

fn table_with_assets() -> SchemaTable {
    SchemaTable::from_registry(&registry_with_assets()).unwrap()
}

const REGION: RegionId = RegionId(7);
const OTHER: RegionId = RegionId(8);

/// A baseline of `registry_with_assets`: one cooked row with a skin, whose asset the set
/// names as the cooker's rule requires, and one without.
fn skinned_baseline(region: RegionId, model: u64) -> Baseline {
    let schemas = registry_with_assets()
        .iter()
        .map(|info| lactose_ecs::document_schema(info).unwrap())
        .collect::<Vec<_>>();
    let rows = [
        BaselineRow { id: cooked(region, 1), components: vec![data(skin(model))] },
        BaselineRow { id: cooked(region, 2), components: vec![data(Health(5))] },
    ];
    Baseline::from_rows(AssetSet::from_iter([asset(model)]), schemas, rows).unwrap()
}

fn world_with(regions: &[(RegionId, &Baseline)]) -> World {
    let mut world =
        WorldBuilder::new(WorldKind::Server, Arc::new(registry_with_assets())).build().unwrap();
    for &(region, baseline) in regions {
        let config =
            RegionConfig { id: region, seed: seed_of(region), mode: RegionMode::Simulated };
        world.create_region(config).unwrap();
        world.load_region(region, baseline, None).unwrap();
    }
    world
}

fn saved(world: &World, region: RegionId, baseline: &Baseline) -> RegionRecords {
    let export = RegionExport { region, rows: world.export_region(region).unwrap() };
    RegionRecords::from_export(&export, baseline, &table_with_assets()).unwrap()
}

/// A region with every kind of resident that names an asset: a runtime spawn, a cooked
/// entity that migrated in, a skin added to a cooked row, a resource; and one that names
/// none. `home` is the migrant's region.
fn played(home: &Baseline, here: &Baseline) -> RegionRecords {
    let mut world = world_with(&[(OTHER, home), (REGION, here)]);
    world.spawn(net(0x10), REGION, (skin(900),)).unwrap();
    world.spawn(net(0x11), REGION, (skin(AssetId::NONE.to_bits()),)).unwrap();
    world.move_to_region(StableKey::Net(cooked(OTHER, 1)), REGION).unwrap();
    world.insert(StableKey::Net(cooked(REGION, 2)), skin(902)).unwrap();
    let backdrop = Backdrop { model: AssetRef::new(asset(903)) };
    world.insert_region_resource(REGION, backdrop).unwrap();
    saved(&world, REGION, here)
}

/// The records of a region in its cooked state are what a fresh load starts from.
#[test]
fn the_records_of_a_cooked_region_pass_check_and_bundle_over_their_baseline() {
    let region = region_at(1, 1);
    let baseline = baseline(region);
    let records = RegionRecords::cooked(region, seed_of(region), baseline.content_hash());
    records.check().unwrap();
    assert!(records.overlay.is_none() && records.resources.is_empty());
    let migrations = Migrations::new();
    let loader = Loader::new(schemas(), &migrations);
    let bundle = loader.bundle(&records, baseline, RegionMode::Frozen, None).unwrap();
    assert_eq!(bundle.seed, seed_of(region));
    assert!(bundle.overlay.is_none() && bundle.transient_resources.is_empty());
    // A world's own export of a region just loaded from its baseline is the same value.
    let section = records.encode_section().unwrap();
    assert_eq!(Container::decode_section(section.entry(), section.bytes()).unwrap(), records);
}

/// Verification row 66: `assets` reads every asset a record or a resource names, at the
/// registry's schemas, and nothing a baseline row names untouched.
#[test]
fn the_assets_of_records_are_what_their_residents_name() {
    let (home, here) = (skinned_baseline(OTHER, 800), skinned_baseline(REGION, 700));
    let records = played(&home, &here);
    let named = records.assets(&table_with_assets()).unwrap();
    // The runtime spawn, the migrant's (its home baseline's asset), the added skin and the
    // resource; not 700, which only an untouched row of this baseline names, and not NONE.
    let expected = [800, 900, 902, 903].map(asset);
    assert_eq!(named, AssetSet::from_iter(expected));
    let cooked = RegionRecords::cooked(REGION, 1, here.content_hash());
    assert!(cooked.assets(&table_with_assets()).unwrap().is_empty());
    // Records of a type the table does not hold are refused, not half read.
    let error = records.assets(schemas()).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound, "{error}");
}

/// Records by hand over `baseline`, at `schemas`.
fn by_hand(
    baseline: &Baseline,
    schemas: impl IntoIterator<Item = ComponentSchema>,
    records: impl IntoIterator<Item = Record>,
) -> RegionRecords {
    let overlay = Overlay::new(baseline.content_hash(), schemas, records).unwrap();
    RegionRecords {
        overlay: Some(Arc::new(overlay)),
        ..RegionRecords::cooked(REGION, seed_of(REGION), baseline.content_hash())
    }
}

/// A baseline with a `Pair` row and a `Dressed` row.
fn dressed_baseline() -> Baseline {
    let schemas = registry_with_assets()
        .iter()
        .map(|info| lactose_ecs::document_schema(info).unwrap())
        .collect::<Vec<_>>();
    let dressed = Dressed {
        count: 3,
        look: Look { tint: 4, model: model(601) },
        spares: PlainArray([model(602), model(603)]),
    };
    let rows = [
        BaselineRow {
            id: cooked(REGION, 1),
            components: vec![data(Pair { model: model(600), count: 1 })],
        },
        BaselineRow { id: cooked(REGION, 2), components: vec![data(dressed)] },
    ];
    let set = AssetSet::from_iter([600, 601, 602, 603].map(asset));
    Baseline::from_rows(set, schemas, rows).unwrap()
}

/// Verification row 66, "at any depth": `assets` reads a reference inside a `#[value]`
/// struct and inside an array, a `SetField` at its field's offset, and nothing of a
/// transient value.
#[test]
fn the_assets_of_records_are_read_at_any_depth_and_at_a_fields_offset() {
    let here = dressed_baseline();
    let table = table_with_assets();
    let dressed = Dressed {
        count: 777,
        look: Look { tint: 778, model: model(910) },
        spares: PlainArray([model(911), model(912)]),
    };
    let spawn =
        Record::Spawn { id: NetId::from_bits(0x50).unwrap(), components: vec![data(dressed)] };
    // `Pair`'s second field is a plain `u64` after the reference: its bits name nothing.
    let plain = Record::SetField {
        id: cooked(REGION, 1),
        component: Pair::KEY,
        field: FieldId(2),
        bytes: 999u64.to_le_bytes().to_vec(),
    };
    // `Dressed`'s second field is the `Look` at offset 8, its reference 8 bytes into it.
    let nested = Record::SetField {
        id: cooked(REGION, 2),
        component: Dressed::KEY,
        field: FieldId(2),
        bytes: [5u64, 950].map(u64::to_le_bytes).concat(),
    };
    // A transient value is no saved state: bytes that are not zero still name nothing.
    let glow = Record::Spawn {
        id: NetId::from_bits(0x51).unwrap(),
        components: vec![data(Glow { model: model(960) })],
    };
    let records = by_hand(&here, table.schemas().cloned(), [spawn, plain, nested, glow]);
    records.check().unwrap();
    let named = records.assets(&table).unwrap();
    assert_eq!(named, AssetSet::from_iter([910, 911, 912, 950].map(asset)));

    // Records at another version of a type the table holds are refused until migrated.
    let bumped = table.schemas().map(|schema| {
        if schema.component() != Pair::KEY {
            return schema.clone();
        }
        let fields = schema.fields().to_vec();
        let (size, digest) = (schema.element_size(), schema.layout_digest());
        ComponentSchema::new(Pair::KEY, schema.schema_version() + 1, size, digest, fields).unwrap()
    });
    let add = Record::AddComponent {
        id: cooked(REGION, 1),
        data: data(Pair { model: model(970), count: 2 }),
    };
    let error = by_hand(&here, bumped, [add]).assets(&table).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::VersionMismatch, "{error}");
}

/// Verification row 144: records made against a baseline since re-cooked are staged onto
/// the current one, and the set is the baseline's two sets with the residents' assets.
#[test]
fn stage_migrates_rebases_and_reads_the_set() {
    let (home, here) = (skinned_baseline(OTHER, 800), skinned_baseline(REGION, 700));
    let records = played(&home, &here);
    let table = table_with_assets();
    let migrations = Migrations::new();
    let loader = Loader::new(&table, &migrations);

    // Against the baseline they were made with: unchanged, nothing dropped.
    let staged = loader.stage(&records, &here).unwrap();
    assert_eq!(staged.records, records);
    assert!(staged.dropped.is_empty());
    assert_eq!(staged.assets, AssetSet::from_iter([700, 800, 900, 902, 903].map(asset)));

    // Re-cooked: the row the save added a skin to is gone, and the baseline names another
    // asset. The rebase drops that row's record and the set follows the new baseline.
    let schemas = here.schemas().to_vec();
    let rows = [BaselineRow { id: cooked(REGION, 1), components: vec![data(skin(701))] }];
    let patched = Baseline::from_rows(AssetSet::from_iter([asset(701)]), schemas, rows).unwrap();
    let staged = loader.stage(&records, &patched).unwrap();
    assert_eq!(staged.records.baseline_hash, patched.content_hash());
    assert_eq!(staged.dropped.len(), 1);
    assert!(
        matches!(staged.dropped[0], Record::AddComponent { id, .. } if id == cooked(REGION, 2))
    );
    assert_eq!(staged.assets, AssetSet::from_iter([701, 800, 900, 903].map(asset)));
    // What `stage` returns is what `bundle` takes.
    loader.bundle(&staged.records, Arc::new(patched), RegionMode::Frozen, None).unwrap();
}

/// Verification rows 66 and 144: the set `stage` reads holds the current baseline's
/// spawnable set (format 3, D175), the part of a region's set its asset set leaves out.
#[test]
fn stage_holds_the_baselines_spawnable_set() {
    let (home, here) = (skinned_baseline(OTHER, 800), skinned_baseline(REGION, 700));
    let records = played(&home, &here);
    let table = table_with_assets();
    let migrations = Migrations::new();
    let loader = Loader::new(&table, &migrations);

    // Re-cooked with a spawnable set: 950 is spawnable alone, and 701, which the asset set
    // already holds, is left out of the spawnable set by `with_spawnable`.
    let schemas = here.schemas().to_vec();
    let rows = [BaselineRow { id: cooked(REGION, 1), components: vec![data(skin(701))] }];
    let spawning = Baseline::from_rows(AssetSet::from_iter([asset(701)]), schemas, rows)
        .unwrap()
        .with_spawnable(AssetSet::from_iter([asset(950), asset(701)]))
        .unwrap();
    assert_eq!(spawning.spawnable(), &AssetSet::from_iter([asset(950)]));
    let staged = loader.stage(&records, &spawning).unwrap();
    assert_eq!(staged.assets, AssetSet::from_iter([701, 800, 900, 903, 950].map(asset)));
}

/// A section carries the region's table, and its bytes cover it.
#[test]
fn a_section_carries_the_regions_asset_table() {
    let (home, here) = (skinned_baseline(OTHER, 800), skinned_baseline(REGION, 700));
    let records = played(&home, &here);
    let assets: VersionTable =
        [(asset(700), version(1)), (asset(900), version(2))].into_iter().collect();
    let section = records.encode_section_with(Some(&assets)).unwrap();
    let content = section.decode().unwrap();
    assert_eq!(content, SectionContent { records: records.clone(), assets: Some(assets) });
    let bare = records.encode_section().unwrap();
    assert_eq!(bare.decode().unwrap().assets, None);
    assert_ne!(bare.entry().hash, section.entry().hash, "the table is content of the section");
    // The reader that takes no table still reads the records.
    let read = Container::decode_section(section.entry(), section.bytes()).unwrap();
    assert_eq!(read, records);
}

/// A world with predicted entities bound in two regions, `key(n)` to `NetId` `0x20 + n`
/// for each `n` of `here` in `REGION` and of `there` in `OTHER`, and its two sections.
fn bound_sections(here: &[u32], there: &[u32]) -> (ContainerHeader, Vec<RegionRecords>) {
    let (a, b) = (skinned_baseline(REGION, 700), skinned_baseline(OTHER, 800));
    let mut world = world_with(&[(REGION, &a), (OTHER, &b)]);
    for (region, ordinals) in [(REGION, here), (OTHER, there)] {
        for &n in ordinals {
            let n64 = u64::from(n);
            world.spawn(StableKey::Predicted(key(n)), region, (skin(899 + n64),)).unwrap();
            world.bind(key(n), NetId::from_bits(0x20 + n64).unwrap()).unwrap();
        }
    }
    let sections = vec![saved(&world, REGION, &a), saved(&world, OTHER, &b)];
    let header = ContainerHeader::new(
        Tick(9),
        std::num::NonZeroU64::new(0x100).unwrap(),
        table_with_assets().hash(),
    );
    (header, sections)
}

/// Verification row 159: the block states each section's binds, so a reader has every
/// bind of the save from the index alone, equal to `Loader::binds` over every section.
#[test]
fn the_index_holds_every_bind_of_the_save() {
    let (header, records) = bound_sections(&[1], &[2]);
    let table = table_with_assets();
    let migrations = Migrations::new();
    let expected = Loader::new(&table, &migrations).binds(&records).unwrap();
    assert_eq!(expected.len(), 2);
    assert_eq!(records[0].binds().unwrap(), [(key(1), NetId::from_bits(0x21).unwrap())]);

    let sections: Vec<_> = records.iter().map(|r| r.encode_section().unwrap()).collect();
    assert_eq!(sections[1].binds(), [(key(2), NetId::from_bits(0x22).unwrap())]);
    assert_eq!(Container::binds(&sections).unwrap(), expected);
    let bytes = Container::assemble(&header, sections).unwrap();

    // The front of the file alone.
    let block = Container::index_len(&bytes[..lactose_persist::PREAMBLE_BYTES]).unwrap();
    let index = Container::index(&bytes[..block]).unwrap();
    assert_eq!(index.binds().unwrap(), expected);
    // The whole-file reader agrees with its own index.
    let whole = Container::decode(&bytes).unwrap();
    assert_eq!(Loader::new(&table, &migrations).binds(whole.regions()).unwrap(), expected);
}

/// A section goes from one save to the next unread, with its binds, and a damaged one is
/// refused where it is carried.
#[test]
fn a_section_is_carried_to_the_next_save_without_being_read() {
    let (header, records) = bound_sections(&[1], &[2]);
    let table: VersionTable = [(asset(901), version(3))].into_iter().collect();
    let sections = vec![
        records[0].encode_section().unwrap(),
        records[1].encode_section_with(Some(&table)).unwrap(),
    ];
    let bytes = Container::assemble(&header, sections.clone()).unwrap();
    let block = Container::index_len(&bytes[..lactose_persist::PREAMBLE_BYTES]).unwrap();
    let index = Container::index(&bytes[..block]).unwrap();

    let slice = |region: RegionId| {
        let entry = index.entry(region).unwrap();
        let (at, len) = (entry.offset as usize, entry.compressed_bytes as usize);
        &bytes[at..at + len]
    };
    let carried = Container::carry(&index, OTHER, slice(OTHER)).unwrap();
    assert_eq!(carried, sections[1], "the section as it was made, `offset` zero");
    assert_eq!(carried.binds(), index.binds[1], "the binds the block states");
    let content = SectionContent { records: records[1].clone(), assets: Some(table) };
    assert_eq!(carried.decode().unwrap(), content);

    // The next save: one region played on and encoded again, the other carried.
    let next = Container::assemble(&header, vec![sections[0].clone(), carried]).unwrap();
    assert_eq!(next, bytes);

    let mut damaged = slice(OTHER).to_vec();
    damaged[0] ^= 1;
    let error = Container::carry(&index, OTHER, &damaged).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    let error = Container::carry(&index, OTHER, &slice(OTHER)[1..]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    let error = Container::carry(&index, RegionId(99), slice(OTHER)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound, "{error}");

    // `carry` reads no content: under an index whose entries state another seed than
    // their sections, which `decode` refuses, the bytes are still carried as they lie.
    let reseeded = |entry: &RegionIndexEntry| RegionIndexEntry { seed: entry.seed ^ 1, ..*entry };
    let lying =
        ContainerIndex { regions: index.regions.iter().map(reseeded).collect(), ..index.clone() };
    let carried = Container::carry(&lying, OTHER, slice(OTHER)).unwrap();
    assert_eq!(carried.bytes(), slice(OTHER));
    assert_eq!(carried.decode().unwrap_err().kind(), ErrorKind::InvalidData);
}

/// The file of `bound_sections(here, there)`.
fn bound_file(here: &[u32], there: &[u32]) -> Vec<u8> {
    let (header, records) = bound_sections(here, there);
    let sections = records.iter().map(|r| r.encode_section().unwrap()).collect();
    Container::assemble(&header, sections).unwrap()
}

/// Where the block's lists start in a file of two regions: after the preamble, the
/// header's 30 bytes and two entries of 65, as `src/container.rs` lays them out.
const LISTS_AT: usize = PREAMBLE_BYTES + 30 + 2 * 65;
/// A bind in a list: the player as a `u64`, the input tick, the ordinal and the `NetId`.
const BIND: usize = 24;

/// Seals the block again after an edit, so the edit reaches the check under test rather
/// than the block hash.
fn reseal(file: &mut [u8]) {
    let len = Container::index_len(file).unwrap();
    let hash = xxh64(&file[PREAMBLE_BYTES..len - 8], 0);
    file[len - 8..len].copy_from_slice(&hash.to_le_bytes());
}

/// The block's lists are checked where they are read: each well-formed by the index's
/// reader, a full set by `ContainerIndex::binds`, and each equal to its section's own
/// binds by every reader of a section's content.
#[test]
fn a_block_list_that_is_not_its_sections_binds_is_refused() {
    let file = bound_file(&[1], &[2]);
    let index = Container::index(&file).unwrap();
    let (first, second) = (index.binds[0][0], index.binds[1][0]);

    // `REGION`'s bind moved beside `OTHER`'s: the union is the same, so only the check of
    // each section against its own list refuses it.
    let mut moved = file.clone();
    let bind = |n: usize| &file[LISTS_AT + 4 + n * (4 + BIND)..][..BIND];
    let lists = [&0u32.to_le_bytes()[..], &2u32.to_le_bytes(), bind(0), bind(1)].concat();
    moved[LISTS_AT..LISTS_AT + lists.len()].copy_from_slice(&lists);
    reseal(&mut moved);
    let index = Container::index(&moved).unwrap();
    assert_eq!(index.binds().unwrap(), BTreeMap::from([first, second]));
    // Every reader of a section's content refuses each of `regions` in `file`.
    let refused = |file: &[u8], index: &ContainerIndex, regions: &[RegionId]| {
        for &region in regions {
            let error = Container::decode_region(file, region).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
            let carried = Container::carry(index, region, section_in(file, region)).unwrap();
            let error = carried.decode().unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
        }
        let error = Container::decode(file).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    };
    refused(&moved, &index, &[REGION, OTHER]);

    // `REGION`'s key stated under another `NetId`: the list's length and keys are its
    // section's, so only the comparison of whole binds refuses it.
    let mut renamed = file.clone();
    assert_eq!(renamed[LISTS_AT + 4 + 16], 0x21);
    renamed[LISTS_AT + 4 + 16] = 0x24;
    reseal(&mut renamed);
    let index = Container::index(&renamed).unwrap();
    assert_eq!(index.binds().unwrap()[&key(1)], NetId::from_bits(0x24).unwrap());
    refused(&renamed, &index, &[REGION]);

    // A player over `u32::MAX`, which a narrowing read would take for player 4.
    let mut over = file.clone();
    over[LISTS_AT + 4 + 4] = 1;
    reseal(&mut over);
    let error = Container::index(&over).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");

    // One list of two binds, out of order.
    let file = bound_file(&[1, 2], &[]);
    let at = LISTS_AT + 4;
    let mut swapped = file.clone();
    swapped[at..at + 2 * BIND]
        .copy_from_slice(&[&file[at + BIND..at + 2 * BIND], &file[at..at + BIND]].concat());
    reseal(&mut swapped);
    let error = Container::index(&swapped).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");

    // An index built by hand with a list fewer than its entries.
    let index = Container::index(&file).unwrap();
    let short = ContainerIndex { binds: vec![index.binds[0].clone()], ..index };
    let error = short.binds().unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
}

/// The binds a block states are checked as `Loader::binds` checks the sections': one key
/// under two `NetId`s, or one `NetId` under two keys, across two sections is refused by
/// `Container::binds` and by the index of the file they make; one key under two
/// `NetId`s within a section is refused where the section is made.
#[test]
fn binds_beside_the_index_refuse_what_no_export_holds() {
    let (header, records) = bound_sections(&[1], &[2]);
    // Records with one more predicted spawn, of `key(n)` at `id`.
    let with = |records: &RegionRecords, id: u64, n: u32| {
        let overlay = records.overlay.as_deref().unwrap();
        let origin = PredictedOrigin { player: PlayerId(4), input_tick: Tick(6), ordinal: n };
        let spawn = Record::Spawn {
            id: NetId::from_bits(id).unwrap(),
            components: vec![data(origin), data(skin(901))],
        };
        let after = overlay.records().iter().cloned().chain([spawn]);
        let rebuilt = Overlay::new(overlay.baseline_hash(), overlay.schemas().to_vec(), after);
        RegionRecords { overlay: Some(Arc::new(rebuilt.unwrap())), ..records.clone() }
    };
    // `REGION` binds `key(1)` to 0x21; `OTHER` binds it to 0x23, or binds `key(3)` to 0x21.
    for (id, n) in [(0x23, 1), (0x21, 3)] {
        let clashing = with(&records[1], id, n);
        let sections =
            vec![records[0].encode_section().unwrap(), clashing.encode_section().unwrap()];
        assert_eq!(sections[1].binds().len(), 2, "each section's own list is well-formed");
        let error = Container::binds(&sections).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
        let file = Container::assemble(&header, sections).unwrap();
        let error = Container::index(&file).unwrap().binds().unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    }
    let twice = with(&records[0], 0x23, 1);
    assert_eq!(twice.binds().unwrap_err().kind(), ErrorKind::InvalidData);
    assert_eq!(twice.encode_section().unwrap_err().kind(), ErrorKind::InvalidData);
}

/// A row owned by a predicted entity whose region is not loaded: a fresh world given the
/// binds beside the index reads the owner as the predicted key, as the world that saved
/// it does; without them it reads the `NetId`. The export is the same either way, so the
/// owner, not the export, is what the binds give a world.
#[test]
fn a_fresh_world_given_the_binds_reads_an_owner_whose_region_is_not_loaded() {
    let (a, b) = (skinned_baseline(REGION, 700), skinned_baseline(OTHER, 800));
    let mut world = world_with(&[(REGION, &a), (OTHER, &b)]);
    let (predicted, bound) = (key(3), NetId::from_bits(0x23).unwrap());
    world.spawn(StableKey::Predicted(predicted), OTHER, (skin(903),)).unwrap();
    world.bind(predicted, bound).unwrap();
    let owned = net(0x30);
    world.spawn(owned, REGION, (owned_by(bound),)).unwrap();
    let owner = |world: &World| world.get::<OwnedBy>(owned).and_then(|o| o.owner.get());
    assert_eq!(owner(&world), Some(StableKey::Predicted(predicted)));

    let table = table_with_assets();
    let header = ContainerHeader::new(Tick(9), world.next_net_id(), table.hash());
    let sections = [(REGION, &a), (OTHER, &b)]
        .map(|(region, baseline)| saved(&world, region, baseline).encode_section().unwrap());
    let file = Container::assemble(&header, sections.into()).unwrap();
    let block = Container::index_len(&file).unwrap();
    let index = Container::index(&file[..block]).unwrap();
    let binds = index.binds().unwrap();
    assert_eq!(binds, BTreeMap::from([(predicted, bound)]));
    let carried = Container::carry(&index, REGION, section_in(&file, REGION)).unwrap();
    let migrations = Migrations::new();
    let loader = Loader::new(&table, &migrations);
    let staged = loader.stage(&carried.decode().unwrap().records, &a).unwrap();
    let baseline = Arc::new(a.clone());
    let bundle = loader.bundle(&staged.records, baseline, RegionMode::Simulated, None).unwrap();

    let exported = world.export_region(REGION).unwrap();
    for given in [true, false] {
        let mut fresh = world_with(&[]);
        if given {
            for (&key, &id) in &binds {
                fresh.bind(key, id).unwrap();
            }
        }
        load_into(&mut fresh, REGION, &bundle);
        assert_eq!(fresh.export_region(REGION).unwrap(), exported);
        let expected = if given { StableKey::Predicted(predicted) } else { StableKey::Net(bound) };
        assert_eq!(owner(&fresh), Some(expected), "binds given: {given}");
    }
}

// ---- Section 15.5: unload and reload a region; persistent columns match ----

/// The name of a record's kind.
fn kind(record: &Record) -> &'static str {
    match record {
        Record::Spawn { .. } => "Spawn",
        Record::SpawnFromBaseline { .. } => "SpawnFromBaseline",
        Record::Destroy { .. } => "Destroy",
        Record::AddComponent { .. } => "AddComponent",
        Record::RemoveComponent { .. } => "RemoveComponent",
        Record::SetField { .. } => "SetField",
        Record::OwnershipChange { .. } => "OwnershipChange",
    }
}

/// The bytes of `region`'s section in `file`, as a reader takes them at the entry's offset.
fn section_in(file: &[u8], region: RegionId) -> &[u8] {
    let index = Container::index(file).unwrap();
    let entry = index.entry(region).unwrap();
    &file[entry.offset as usize..(entry.offset + entry.compressed_bytes) as usize]
}

/// Section 15.5's test, as a streamed load runs it: region A holds a record of every kind
/// an unload writes, is saved beside B, unloaded, and reloaded from the file through
/// `carry`, `EncodedSection::decode`, `stage` and `bundle`; its export is the one it was
/// saved from, in the world that unloaded it and in a fresh one. (An export writes a
/// bound key by its `NetId`, so the fresh world's export does not show the binds beside
/// the index; `a_fresh_world_given_the_binds_reads_an_owner_whose_region_is_not_loaded`
/// does.) The kinds: `Spawn` (a runtime spawn with an owner and a
/// transient value, and a predicted spawn bound to a runtime `NetId`), `SpawnFromBaseline`
/// (B's row moved in and changed), `Destroy` (a row despawned, and one moved to B),
/// `AddComponent` (a component changed, one added, an owner set), `RemoveComponent` (a
/// component removed, an owner cleared) and `OwnershipChange`. `SetField` is not among
/// them: the diff writes a changed component whole and never `SetField` (D129), so no
/// unload makes one; the test below loads one built by hand.
#[test]
fn a_region_unloaded_and_reloaded_through_its_section_keeps_its_persistent_columns() {
    let Changed { mut world, table, .. } = changed();
    let predicted = PredictionKey { player: PlayerId(2), input_tick: Tick(8), ordinal: 5 };
    world.spawn(StableKey::Predicted(predicted), A, (pos(40, 40), Health(3))).unwrap();
    let bound = world.allocate_net_id().unwrap();
    world.bind(predicted, bound).unwrap();
    let (here, home) = (baseline_a(), baseline_b());

    let exported = world.export_region(A).unwrap();
    let records = |region, baseline: &Baseline| {
        let export = RegionExport { region, rows: world.export_region(region).unwrap() };
        RegionRecords::from_export(&export, baseline, &table).unwrap()
    };
    let (saved_a, saved_b) = (records(A, &here), records(B, &home));
    let kinds: Vec<&str> = saved_a.overlay.as_ref().unwrap().records().iter().map(kind).collect();
    for expected in [
        "Spawn",
        "SpawnFromBaseline",
        "Destroy",
        "AddComponent",
        "RemoveComponent",
        "OwnershipChange",
    ] {
        assert!(kinds.contains(&expected), "{expected} is among {kinds:?}");
    }
    assert!(!kinds.contains(&"SetField"));
    assert_eq!(saved_a.binds().unwrap(), [(predicted, bound)]);

    let assets: VersionTable = [(asset(5), version(6))].into_iter().collect();
    let header = ContainerHeader::new(Tick(4), world.next_net_id(), table.hash());
    let sections = vec![
        saved_a.encode_section_with(Some(&assets)).unwrap(),
        saved_b.encode_section().unwrap(),
    ];
    let file = Container::assemble(&header, sections).unwrap();
    world.unload_region(A).unwrap();

    // At start: the front of the file, its binds, and every section carried. When A is
    // wanted: its section decoded, staged over its current baseline, and bundled.
    let block = Container::index_len(&file).unwrap();
    let index = Container::index(&file[..block]).unwrap();
    let binds = index.binds().unwrap();
    let carried = Container::carry(&index, A, section_in(&file, A)).unwrap();
    Container::carry(&index, B, section_in(&file, B)).unwrap();
    let content = carried.decode().unwrap();
    assert_eq!(content.assets, Some(assets));
    assert_eq!(content.records, saved_a);
    let migrations = Migrations::new();
    let loader = Loader::new(&table, &migrations);
    let staged = loader.stage(&content.records, &here).unwrap();
    assert!(staged.dropped.is_empty());
    assert_eq!(staged.records, saved_a);
    let bundle =
        loader.bundle(&staged.records, Arc::new(here), RegionMode::Simulated, None).unwrap();

    load_into(&mut world, A, &bundle);
    assert_eq!(world.export_region(A).unwrap(), exported, "reloaded in the world it left");

    let mut fresh = bare_world();
    for (&key, &id) in &binds {
        fresh.bind(key, id).unwrap();
    }
    load_into(&mut fresh, A, &bundle);
    assert_eq!(fresh.export_region(A).unwrap(), exported, "loaded alone in a fresh world");
    assert_eq!(binds, BTreeMap::from([(predicted, bound)]));
}

/// The kind an unload never writes, `SetField`, built by hand: a field of a baseline row
/// written in place loads through a section, `stage` and `bundle` to the column a world
/// that wrote the whole component holds, and `stage` reads the asset the field names.
#[test]
fn a_set_field_loads_through_its_section_to_the_column_it_writes() {
    let here = skinned_baseline(REGION, 700);
    let table = table_with_assets();
    let row = cooked(REGION, 1);
    let set = Record::SetField {
        id: row,
        component: Skin::KEY,
        field: FieldId(1),
        bytes: 950u64.to_le_bytes().to_vec(),
    };
    let records = by_hand(&here, table.schema(Skin::KEY).cloned(), [set]);
    let content = records.encode_section().unwrap().decode().unwrap();
    assert_eq!(content.records, records);
    let migrations = Migrations::new();
    let loader = Loader::new(&table, &migrations);
    let staged = loader.stage(&content.records, &here).unwrap();
    assert_eq!(staged.assets, AssetSet::from_iter([700, 950].map(asset)));
    let baseline = Arc::new(here.clone());
    let bundle = loader.bundle(&staged.records, baseline, RegionMode::Simulated, None).unwrap();

    let mut loaded = world_with(&[]);
    load_into(&mut loaded, REGION, &bundle);
    let mut written = world_with(&[(REGION, &here)]);
    written.insert(StableKey::Net(row), skin(950)).unwrap();
    assert_eq!(loaded.export_region(REGION).unwrap(), written.export_region(REGION).unwrap());
    assert_eq!(loaded.get::<Skin>(StableKey::Net(row)), Some(&skin(950)));
}
