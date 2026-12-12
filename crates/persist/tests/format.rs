//! The container's bytes (README, "The container"): a small container written out field by
//! field from the layout `src/container.rs` states, then pinned as golden bytes, so any
//! change to the encoding fails here and moves `CONTAINER_FORMAT_VERSION`. The section's
//! schema table is written by `lactose_bundle::write_table`, the encoding a document embeds,
//! byte for byte. The golden file of format 2 is kept, refused.

#![forbid(unsafe_code)]

use crate::common;

use std::num::NonZeroU64;
use std::sync::Arc;

use common::*;
use lactose_asset_api::{AssetId, AssetVersion, VersionTable};
use lactose_bundle::{ComponentData, Overlay, Record};
use lactose_core::{ErrorKind, NetId, PlayerId, Tick, xxh64};
use lactose_ecs::{PredictedOrigin, RegionId};
use lactose_persist::{
    CONTAINER_FORMAT_VERSION, Container, ContainerHeader, EngineVersion, PREAMBLE_BYTES,
    RegionRecords, SchemaHash, SchemaTable, SectionContent,
};
use lactose_reflect::{Reflect, Registry};

fn table() -> SchemaTable {
    let mut registry = Registry::new();
    registry.register::<Position>().unwrap();
    registry.register::<Health>().unwrap();
    registry.register::<Weather>().unwrap();
    registry.register::<Score>().unwrap();
    registry.register::<Rain>().unwrap();
    registry.register::<PredictedOrigin>().unwrap();
    SchemaTable::from_registry(&registry).unwrap()
}

const REGION: RegionId = RegionId(5);

/// The content hash of the baseline the golden records are made against. A constant, as
/// `lactose-bundle`'s golden overlay names its baseline by one: these bytes pin the
/// container's encoding and nothing of a baseline's, so a change of the baseline's format
/// moves no byte here (D175). The value is the hash of the one-row baseline this test
/// built until then, at baseline format 2, so the golden bytes below did not move.
const BASELINE_HASH: u64 = 0x8b51_683e_c65c_b09e;

fn origin(ordinal: u32) -> PredictedOrigin {
    PredictedOrigin { player: PlayerId(4), input_tick: Tick(6), ordinal }
}

/// Records with an overlay, two resources and a transient key, and two predicted spawns
/// whose keys ascend the other way from their `NetId`s.
fn records(table: &SchemaTable) -> RegionRecords {
    let spawned = NetId::from_bits(3).unwrap();
    let records = [
        Record::Spawn { id: spawned, components: vec![data(Health(7))] },
        Record::Spawn {
            id: NetId::from_bits(4).unwrap(),
            components: vec![data(origin(2)), data(Health(1))],
        },
        Record::Spawn {
            id: NetId::from_bits(5).unwrap(),
            components: vec![data(origin(1)), data(Health(1))],
        },
        Record::AddComponent { id: NetId::cooked(77), data: data(Health(2)) },
    ];
    let overlay = Overlay::new(BASELINE_HASH, table.schemas().cloned(), records).unwrap();
    let mut resources = vec![data(Weather(3)), data(Score(9))];
    resources.sort_by_key(|data| data.component);
    let resource_schemas =
        resources.iter().map(|data| table.schema(data.component).unwrap().clone()).collect();
    let records = RegionRecords {
        region: REGION,
        seed: 0x1122_3344,
        baseline_hash: BASELINE_HASH,
        overlay: Some(Arc::new(overlay)),
        resources,
        resource_schemas,
        transient_resources: vec![Rain::KEY],
    };
    records.check().unwrap();
    records
}

/// The region's asset table: two entries.
fn assets() -> VersionTable {
    let entry = |id, version| (AssetId::from_bits(id), AssetVersion::from_bits(version).unwrap());
    [entry(0x12, 0x22), entry(0x11, 0x21)].into_iter().collect()
}

fn header() -> ContainerHeader {
    ContainerHeader {
        format: CONTAINER_FORMAT_VERSION,
        engine: EngineVersion { major: 1, minor: 2, patch: 3 },
        schema_hash: SchemaHash(0x0123_4567_89ab_cdef),
        tick: Tick(77),
        next_net_id: NonZeroU64::new(9).unwrap(),
    }
}

/// The schema table as `lactose-bundle` encodes one: an overlay carrying exactly these
/// schemas, its table cut out after the shared frame and the baseline hash.
fn bundle_table(schemas: &[lactose_bundle::ComponentSchema]) -> Vec<u8> {
    let spawned = NetId::from_bits(1).unwrap();
    let components: Vec<ComponentData> = schemas
        .iter()
        .map(|schema| ComponentData {
            component: schema.component(),
            bytes: vec![0; schema.element_size() as usize],
        })
        .collect();
    let record = Record::Spawn { id: spawned, components };
    let encoded = Overlay::new(0, schemas.iter().cloned(), [record]).unwrap().encode();
    let mut len = 4;
    for schema in schemas {
        len += 8 + 4 + 4 + 8 + 4 + 10 * schema.fields().len();
    }
    encoded[16..16 + len].to_vec()
}

/// The section's content, written out from the layout the container's documentation
/// states.
fn expected_content(records: &RegionRecords, assets: Option<&VersionTable>) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&records.region.0.to_le_bytes());
    out.extend_from_slice(&records.seed.to_le_bytes());
    out.extend_from_slice(&records.baseline_hash.to_le_bytes());
    let overlay = records.overlay.as_ref().unwrap().encode();
    out.push(1);
    out.extend_from_slice(&(overlay.len() as u64).to_le_bytes());
    out.extend_from_slice(&overlay);
    lactose_bundle::write_table(&records.resource_schemas, &mut out);
    for data in &records.resources {
        out.extend_from_slice(&data.component.0.to_le_bytes());
        out.extend_from_slice(&data.bytes);
    }
    out.extend_from_slice(&(records.transient_resources.len() as u32).to_le_bytes());
    for key in &records.transient_resources {
        out.extend_from_slice(&key.0.to_le_bytes());
    }
    match assets {
        Some(table) => {
            out.push(1);
            out.extend_from_slice(&(table.len() as u32).to_le_bytes());
            for (id, version) in table.iter() {
                out.extend_from_slice(&id.to_bits().to_le_bytes());
                out.extend_from_slice(&version.to_bits().to_le_bytes());
            }
        }
        None => out.push(0),
    }
    out
}

#[test]
fn the_section_and_the_block_are_laid_out_as_stated() {
    let table = table();
    let records = records(&table);
    let bare = records.encode_section().unwrap();
    let content = zstd::bulk::decompress(bare.bytes(), 1 << 20).unwrap();
    assert_eq!(content, expected_content(&records, None));
    let section = records.encode_section_with(Some(&assets())).unwrap();
    let content = zstd::bulk::decompress(section.bytes(), 1 << 20).unwrap();
    assert_eq!(content, expected_content(&records, Some(&assets())));
    // One frame, its content size stated, no checksum.
    assert_eq!(
        zstd::zstd_safe::get_frame_content_size(section.bytes()).unwrap(),
        Some(content.len() as u64)
    );
    let descriptor = section.bytes()[4];
    assert_eq!(descriptor & 0b100, 0, "no content checksum");

    let file = Container::assemble(&header(), vec![section.clone()]).unwrap();
    let mut expected = Vec::new();
    expected.extend_from_slice(b"LSAV");
    expected.extend_from_slice(&CONTAINER_FORMAT_VERSION.to_le_bytes());
    expected.extend_from_slice(&0u16.to_le_bytes());
    // The header, one entry, its bind list of two, the hash.
    let block_len = 30 + 65 + 4 + 2 * 24 + 8;
    expected.extend_from_slice(&(block_len as u64).to_le_bytes());
    for part in [1u16, 2, 3] {
        expected.extend_from_slice(&part.to_le_bytes());
    }
    expected.extend_from_slice(&0x0123_4567_89ab_cdef_u64.to_le_bytes());
    expected.extend_from_slice(&77u32.to_le_bytes());
    expected.extend_from_slice(&9u64.to_le_bytes());
    expected.extend_from_slice(&1u32.to_le_bytes());
    expected.extend_from_slice(&REGION.0.to_le_bytes());
    expected.extend_from_slice(&records.seed.to_le_bytes());
    expected.extend_from_slice(&records.baseline_hash.to_le_bytes());
    expected.push(1);
    expected.extend_from_slice(&records.overlay.as_ref().unwrap().digest().to_le_bytes());
    expected.extend_from_slice(&((PREAMBLE_BYTES + block_len) as u64).to_le_bytes());
    expected.extend_from_slice(&(section.bytes().len() as u64).to_le_bytes());
    expected.extend_from_slice(&(content.len() as u64).to_le_bytes());
    expected.extend_from_slice(&xxh64(section.bytes(), 0).to_le_bytes());
    expected.extend_from_slice(&2u32.to_le_bytes());
    for (ordinal, net) in [(1u32, 5u64), (2, 4)] {
        expected.extend_from_slice(&4u64.to_le_bytes());
        expected.extend_from_slice(&6u32.to_le_bytes());
        expected.extend_from_slice(&ordinal.to_le_bytes());
        expected.extend_from_slice(&net.to_le_bytes());
    }
    let hash = xxh64(&expected[PREAMBLE_BYTES..], 0);
    expected.extend_from_slice(&hash.to_le_bytes());
    expected.extend_from_slice(section.bytes());
    assert_eq!(file, expected);
}

#[test]
fn the_schema_table_is_the_bundle_encoding() {
    let table = table();
    let records = records(&table);
    let content = zstd::bulk::decompress(records.encode_section().unwrap().bytes(), 1 << 20);
    let content = content.unwrap();
    let overlay_len = records.overlay.as_ref().unwrap().encode().len();
    let at = 8 * 3 + 1 + 8 + overlay_len;
    let expected = bundle_table(&records.resource_schemas);
    let mut written = Vec::new();
    lactose_bundle::write_table(&records.resource_schemas, &mut written);
    assert_eq!(written, expected, "the export is the table a document embeds");
    assert_eq!(&content[at..at + expected.len()], expected.as_slice());
    // Each schema carries its type's layout digest.
    for schema in &records.resource_schemas {
        let digest = table.layout(schema.component()).unwrap();
        assert_eq!(schema.layout_digest(), digest.0);
    }
    // And for every schema of the game's table at once, the check being blind to roles.
    let all: Vec<_> = schemas().schemas().cloned().collect();
    let every = RegionRecords {
        overlay: None,
        resources: all
            .iter()
            .map(|schema| ComponentData {
                component: schema.component(),
                bytes: vec![0; schema.element_size() as usize],
            })
            .collect(),
        resource_schemas: all.clone(),
        transient_resources: Vec::new(),
        ..records
    };
    every.check().unwrap();
    let content = zstd::bulk::decompress(every.encode_section().unwrap().bytes(), 1 << 20);
    let expected = bundle_table(&all);
    assert!(all.len() > 10 && all.iter().any(|schema| schema.fields().len() > 1));
    assert_eq!(&content.unwrap()[8 * 3 + 1..8 * 3 + 1 + expected.len()], expected.as_slice());
}

/// The golden file of container format 2, the last this crate wrote before format 3: the
/// records of [`records`] without its two predicted spawns, under a table without
/// `ecs::predicted_origin`. A format-3 reader refuses it by its version alone.
const FORMAT_2: &str = concat!(
    // The preamble: magic, format 2, zero, a block of 103 bytes.
    "4c534156",
    "0200",
    "0000",
    "6700000000000000",
    // The header: engine 1.2.3, schema hash, tick 77, counter 9, one entry.
    "010002000300",
    "efcdab8967452301",
    "4d000000",
    "0900000000000000",
    "01000000",
    // The entry: region 5, seed, baseline hash, an overlay and its digest, offset 119,
    // 178 bytes compressed, 269 decompressed, the section's hash.
    "0500000000000000",
    "4433221100000000",
    "9eb05cc63e68518b",
    "01",
    "b18a3bf915508f54",
    "7700000000000000",
    "b200000000000000",
    "0d01000000000000",
    "54a26b66a56745b3",
    // The block's hash.
    "b486175fce555a21",
    // The section: one zstd frame.
    "28b52ffd600d00450500c4060500443322119eb05cc63e68518b01740000004c4f564c020000002e56cab3",
    "f382b2fe040000000f0a5ff9b74020910103074d000080b18a3bf915508f54d16d465f758a0a327cc96c20",
    "349a2217afd58182e37d7a5f08000000f8063b7ab0cc619e0809224213b3a189627719001c63a42a01c402",
    "3cc15cb029298b83e46778feb21cd50a387f72ee81c55a3dd3e921e662562b7222ec0cccb4f462799ecc63",
    "1a62b1640058",
);

/// The golden file: `encode_section_with` at the pinned level, with the region's table
/// and its binds, assembled. zstd is pinned by `Cargo.lock`; a zstd upgrade that changes
/// these bytes changes no content, and the test above still holds, so such an upgrade
/// re-pins this one (README: a save's identity is its content, never the file's bytes).
const GOLDEN: &str = concat!(
    // The preamble: magic, format 3, zero, a block of 155 bytes.
    "4c534156",
    "0300",
    "0000",
    "9b00000000000000",
    // The header: engine 1.2.3, schema hash, tick 77, counter 9, one entry.
    "010002000300",
    "efcdab8967452301",
    "4d000000",
    "0900000000000000",
    "01000000",
    // The entry: region 5, seed, baseline hash, an overlay and its digest, offset 171,
    // 263 bytes compressed, 454 decompressed, the section's hash.
    "0500000000000000",
    "4433221100000000",
    "9eb05cc63e68518b",
    "01",
    "f1ba48d95b139746",
    "ab00000000000000",
    "0701000000000000",
    "c601000000000000",
    "1f4604db1d332850",
    // The entry's bind list: two, ascending by key, each the player as a `u64`, the input
    // tick, the ordinal and the `NetId`: (4, 6, 1) to 5, then (4, 6, 2) to 4.
    "02000000",
    "0400000000000000",
    "06000000",
    "01000000",
    "0500000000000000",
    "0400000000000000",
    "06000000",
    "02000000",
    "0400000000000000",
    // The block's hash.
    "4be80767cb6efded",
    // The section: one zstd frame, the table of two assets at the end of its content.
    "28b52ffd60c600ed0700b4090500443322119eb05cc63e68518b01080100004c4f564c0279976723299a",
    "39370c000000488a74ee5dc1edbd03000000000004000000020300082e56cab3f382b2fe0f0a5ff9b740",
    "20910101070406010501044d80f1ba48d95b139746d16d465f758a0a327cc96c20349a2217afd58182e3",
    "7d7a5ff8063b7ab0cc619e0809224213b3a189627701000000210000001200000022000000000000002d",
    "209002a9b2f2080213e499037cecd96bae4ea1768047e69eb5bcaf85b4c5913ce8e7e7f2bb2b8ade1543",
    "3b5648eb602fe67758d128843101c79109ac4fe622020440c731089d77bd00e9c091531b88db3877992e",
    "9f2b30c208d89345b08905",
);

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(hex: &str) -> Vec<u8> {
    (0..hex.len()).step_by(2).map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap()).collect()
}

#[test]
fn golden_container_bytes() {
    let table = table();
    let records = records(&table);
    let section = records.encode_section_with(Some(&assets())).unwrap();
    let file = Container::assemble(&header(), vec![section.clone()]).unwrap();
    assert_eq!(hex(&file), GOLDEN);
    // Read back: the records, the table and the binds, and the whole-file reader passes
    // over the table.
    let index = Container::index(&file).unwrap();
    let net = |bits| NetId::from_bits(bits).unwrap();
    let key =
        |ordinal| lactose_core::PredictionKey { player: PlayerId(4), input_tick: Tick(6), ordinal };
    assert_eq!(index.binds, [vec![(key(1), net(5)), (key(2), net(4))]]);
    let carried = Container::carry(&index, REGION, &file[index.regions[0].offset as usize..]);
    let content = carried.unwrap().decode().unwrap();
    assert_eq!(content, SectionContent { records: records.clone(), assets: Some(assets()) });
    let mut container = Container::new(header());
    container.insert(records).unwrap();
    assert_eq!(Container::decode(&file).unwrap(), container);
}

#[test]
fn the_format_2_golden_bytes_are_refused() {
    let file = unhex(FORMAT_2);
    for error in [
        Container::index_len(&file).unwrap_err(),
        Container::index(&file).unwrap_err(),
        Container::decode(&file).unwrap_err(),
        Container::decode_region(&file, REGION).unwrap_err(),
    ] {
        assert_eq!(error.kind(), ErrorKind::VersionMismatch, "{error}");
    }
}
