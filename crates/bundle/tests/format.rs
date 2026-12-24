//! The bundle format from the outside: golden bytes, round trips, canonical form, the
//! patched-baseline rule and decoder robustness.

#![forbid(unsafe_code)]
#![deny(clippy::modulo_arithmetic)]

use core::num::NonZeroU64;

use lactose_asset_api::{Asset, AssetId, AssetKind, AssetSet, Loader};
use lactose_bundle::{
    Archetype, BASELINE_FORMAT_VERSION, Baseline, BaselineRow, ComponentData, ComponentSchema,
    FieldLayout, LAYOUT_FORMAT_VERSION, LayoutEntry, MAX_COMPONENT_BYTES, MAX_DOCUMENT_BYTES,
    OVERLAY_FORMAT_VERSION, Overlay, Record, RegionLayout, RegionLayoutLoader, read_table,
    write_table,
};
use lactose_core::{ComponentKey, ErrorKind, FieldId, NetId, xxh64};

const A: ComponentKey = ComponentKey(0x0A);
const B: ComponentKey = ComponentKey(0x0B);
const C: ComponentKey = ComponentKey(0x0C);
const D: ComponentKey = ComponentKey(0x0D);
const BASELINE_HASH: u64 = 0x0123_4567_89AB_CDEF;

fn cooked(n: u64) -> NetId {
    NetId::cooked(n)
}

fn runtime(n: u64) -> NetId {
    NetId::runtime(NonZeroU64::new(n).unwrap()).unwrap()
}

fn field(id: u16, offset: u32, size: u32) -> FieldLayout {
    FieldLayout { id: FieldId(id), offset, size }
}

/// The layout digest these tests give `component`: any value will do, since this crate
/// never computes one, and a distinct one per component shows in the golden bytes.
fn digest(component: u64) -> u64 {
    0xD16E_0000_0000_0000 | component
}

fn schema(
    component: ComponentKey,
    version: u32,
    size: u32,
    fields: &[FieldLayout],
) -> ComponentSchema {
    let digest = digest(component.0);
    ComponentSchema::new(component, version, size, digest, fields.iter().copied()).unwrap()
}

/// The registry of these tests. A is four bytes in two fields, B two bytes in one field,
/// C a tag, D one byte. Documents keep the schemas they use.
fn schemas() -> Vec<ComponentSchema> {
    vec![
        schema(A, 1, 4, &[field(4, 2, 2), field(1, 0, 2)]),
        schema(B, 3, 2, &[field(1, 0, 2)]),
        schema(C, 1, 0, &[]),
        schema(D, 1, 1, &[field(1, 0, 1)]),
    ]
}

fn data(component: ComponentKey, bytes: &[u8]) -> ComponentData {
    ComponentData { component, bytes: bytes.to_vec() }
}

fn a(fill: u8) -> ComponentData {
    data(A, &[fill; 4])
}

fn b(fill: u8) -> ComponentData {
    data(B, &[fill; 2])
}

fn c() -> ComponentData {
    data(C, &[])
}

fn d(fill: u8) -> ComponentData {
    data(D, &[fill])
}

fn row(id: NetId, components: &[ComponentData]) -> BaselineRow {
    BaselineRow { id, components: components.to_vec() }
}

/// A `SetField` of a field of the test registry, with bytes of the field's size.
fn set_field(id: NetId, component: ComponentKey, field: u16) -> Record {
    let size = if component == D { 1 } else { 2 };
    Record::SetField { id, component, field: FieldId(field), bytes: [0xEE, 0xFF][..size].to_vec() }
}

fn add(id: NetId, data: ComponentData) -> Record {
    Record::AddComponent { id, data }
}

fn remove(id: NetId, component: ComponentKey) -> Record {
    Record::RemoveComponent { id, component }
}

fn owner(id: NetId, owner: Option<NetId>) -> Record {
    Record::OwnershipChange { id, owner }
}

fn destroy(id: NetId) -> Record {
    Record::Destroy { id }
}

fn spawn(id: NetId, components: &[ComponentData]) -> Record {
    Record::Spawn { id, components: components.to_vec() }
}

fn from_baseline(id: NetId, components: &[ComponentData]) -> Record {
    Record::SpawnFromBaseline { id, components: components.to_vec() }
}

fn assets() -> AssetSet {
    [AssetId::from_bits(0x22), AssetId::from_bits(0x11)].into_iter().collect()
}

fn baseline_rows() -> Vec<BaselineRow> {
    vec![
        row(cooked(2), &[a(2), b(0xB2)]),
        row(cooked(1), &[a(1), b(0xB1)]),
        row(cooked(3), &[c(), a(3)]),
    ]
}

fn baseline_of(rows: &[BaselineRow]) -> Baseline {
    Baseline::from_rows(assets(), schemas(), rows.to_vec()).unwrap()
}

fn small_baseline() -> Baseline {
    baseline_of(&baseline_rows())
}

fn overlay_records() -> Vec<Record> {
    vec![
        spawn(runtime(5), &[b(9), a(5)]),
        from_baseline(cooked(7), &[a(7)]),
        destroy(cooked(1)),
        add(cooked(2), c()),
        remove(cooked(2), B),
        set_field(cooked(2), A, 4),
        owner(cooked(2), Some(runtime(5))),
        owner(runtime(5), None),
    ]
}

fn overlay_of(baseline_hash: u64, records: &[Record]) -> Overlay {
    Overlay::new(baseline_hash, schemas(), records.to_vec()).unwrap()
}

fn small_overlay() -> Overlay {
    overlay_of(BASELINE_HASH, &overlay_records())
}

/// Sixteen bytes a line, so a format change shows up as a readable diff.
fn hex(bytes: &[u8]) -> String {
    let line =
        |chunk: &[u8]| chunk.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(" ");
    bytes.chunks(16).map(line).collect::<Vec<_>>().join("\n")
}

fn unhex(text: &str) -> Vec<u8> {
    text.split_whitespace().map(|byte| u8::from_str_radix(byte, 16).unwrap()).collect()
}

/// `small_baseline` at format 3: the asset set, an empty spawnable set, the schema table and
/// the archetypes.
const GOLDEN_BASELINE: &str = "\
4c 42 41 53 03 00 00 00 02 00 00 00 11 00 00 00\n\
00 00 00 00 22 00 00 00 00 00 00 00 00 00 00 00\n\
03 00 00 00 0a 00 00 00 00 00 00 00 01 00 00 00\n\
04 00 00 00 0a 00 00 00 00 00 6e d1 02 00 00 00\n\
01 00 00 00 00 00 02 00 00 00 04 00 02 00 00 00\n\
02 00 00 00 0b 00 00 00 00 00 00 00 03 00 00 00\n\
02 00 00 00 0b 00 00 00 00 00 6e d1 01 00 00 00\n\
01 00 00 00 00 00 02 00 00 00 0c 00 00 00 00 00\n\
00 00 01 00 00 00 00 00 00 00 0c 00 00 00 00 00\n\
6e d1 00 00 00 00 02 00 00 00 02 00 00 00 0a 00\n\
00 00 00 00 00 00 0b 00 00 00 00 00 00 00 02 00\n\
00 00 01 00 00 00 00 00 00 80 02 00 00 00 00 00\n\
00 80 01 01 01 01 02 02 02 02 b1 b1 b2 b2 02 00\n\
00 00 0a 00 00 00 00 00 00 00 0c 00 00 00 00 00\n\
00 00 01 00 00 00 03 00 00 00 00 00 00 80 03 03\n\
03 03 98 85 77 4b eb bd af 88";

/// `small_baseline` as format 2 wrote it, before the spawnable set: a well-sealed document of
/// a format this build refuses.
const FORMAT_2_BASELINE: &str = "\
4c 42 41 53 02 00 00 00 02 00 00 00 11 00 00 00\n\
00 00 00 00 22 00 00 00 00 00 00 00 03 00 00 00\n\
0a 00 00 00 00 00 00 00 01 00 00 00 04 00 00 00\n\
0a 00 00 00 00 00 6e d1 02 00 00 00 01 00 00 00\n\
00 00 02 00 00 00 04 00 02 00 00 00 02 00 00 00\n\
0b 00 00 00 00 00 00 00 03 00 00 00 02 00 00 00\n\
0b 00 00 00 00 00 6e d1 01 00 00 00 01 00 00 00\n\
00 00 02 00 00 00 0c 00 00 00 00 00 00 00 01 00\n\
00 00 00 00 00 00 0c 00 00 00 00 00 6e d1 00 00\n\
00 00 02 00 00 00 02 00 00 00 0a 00 00 00 00 00\n\
00 00 0b 00 00 00 00 00 00 00 02 00 00 00 01 00\n\
00 00 00 00 00 80 02 00 00 00 00 00 00 80 01 01\n\
01 01 02 02 02 02 b1 b1 b2 b2 02 00 00 00 0a 00\n\
00 00 00 00 00 00 0c 00 00 00 00 00 00 00 01 00\n\
00 00 03 00 00 00 00 00 00 80 03 03 03 03 14 f0\n\
2b e2 95 75 aa 65";

const GOLDEN_OVERLAY: &str = "\
4c 4f 56 4c 02 00 00 00 ef cd ab 89 67 45 23 01\n\
03 00 00 00 0a 00 00 00 00 00 00 00 01 00 00 00\n\
04 00 00 00 0a 00 00 00 00 00 6e d1 02 00 00 00\n\
01 00 00 00 00 00 02 00 00 00 04 00 02 00 00 00\n\
02 00 00 00 0b 00 00 00 00 00 00 00 03 00 00 00\n\
02 00 00 00 0b 00 00 00 00 00 6e d1 01 00 00 00\n\
01 00 00 00 00 00 02 00 00 00 0c 00 00 00 00 00\n\
00 00 01 00 00 00 00 00 00 00 0c 00 00 00 00 00\n\
6e d1 00 00 00 00 08 00 00 00 01 05 00 00 00 00\n\
00 00 00 02 00 00 00 0a 00 00 00 00 00 00 00 05\n\
05 05 05 0b 00 00 00 00 00 00 00 09 09 07 05 00\n\
00 00 00 00 00 00 00 00 00 00 00 00 00 00 03 01\n\
00 00 00 00 00 00 80 04 02 00 00 00 00 00 00 80\n\
0c 00 00 00 00 00 00 00 05 02 00 00 00 00 00 00\n\
80 0b 00 00 00 00 00 00 00 06 02 00 00 00 00 00\n\
00 80 0a 00 00 00 00 00 00 00 04 00 ee ff 07 02\n\
00 00 00 00 00 00 80 05 00 00 00 00 00 00 00 02\n\
07 00 00 00 00 00 00 80 01 00 00 00 0a 00 00 00\n\
00 00 00 00 07 07 07 07 f3 5b 1e c7 fd 2f bd ef";

/// `small_baseline` and `small_overlay` as format 1 wrote them, before the layout digest:
/// well-sealed documents of a format this build refuses.
const FORMAT_1_BASELINE: &str = "\
4c 42 41 53 01 00 00 00 02 00 00 00 11 00 00 00\n\
00 00 00 00 22 00 00 00 00 00 00 00 03 00 00 00\n\
0a 00 00 00 00 00 00 00 01 00 00 00 04 00 00 00\n\
02 00 00 00 01 00 00 00 00 00 02 00 00 00 04 00\n\
02 00 00 00 02 00 00 00 0b 00 00 00 00 00 00 00\n\
03 00 00 00 02 00 00 00 01 00 00 00 01 00 00 00\n\
00 00 02 00 00 00 0c 00 00 00 00 00 00 00 01 00\n\
00 00 00 00 00 00 00 00 00 00 02 00 00 00 02 00\n\
00 00 0a 00 00 00 00 00 00 00 0b 00 00 00 00 00\n\
00 00 02 00 00 00 01 00 00 00 00 00 00 80 02 00\n\
00 00 00 00 00 80 01 01 01 01 02 02 02 02 b1 b1\n\
b2 b2 02 00 00 00 0a 00 00 00 00 00 00 00 0c 00\n\
00 00 00 00 00 00 01 00 00 00 03 00 00 00 00 00\n\
00 80 03 03 03 03 a7 a8 e8 aa 13 f5 0a aa";

const FORMAT_1_OVERLAY: &str = "\
4c 4f 56 4c 01 00 00 00 ef cd ab 89 67 45 23 01\n\
03 00 00 00 0a 00 00 00 00 00 00 00 01 00 00 00\n\
04 00 00 00 02 00 00 00 01 00 00 00 00 00 02 00\n\
00 00 04 00 02 00 00 00 02 00 00 00 0b 00 00 00\n\
00 00 00 00 03 00 00 00 02 00 00 00 01 00 00 00\n\
01 00 00 00 00 00 02 00 00 00 0c 00 00 00 00 00\n\
00 00 01 00 00 00 00 00 00 00 00 00 00 00 08 00\n\
00 00 01 05 00 00 00 00 00 00 00 02 00 00 00 0a\n\
00 00 00 00 00 00 00 05 05 05 05 0b 00 00 00 00\n\
00 00 00 09 09 07 05 00 00 00 00 00 00 00 00 00\n\
00 00 00 00 00 00 03 01 00 00 00 00 00 00 80 04\n\
02 00 00 00 00 00 00 80 0c 00 00 00 00 00 00 00\n\
05 02 00 00 00 00 00 00 80 0b 00 00 00 00 00 00\n\
00 06 02 00 00 00 00 00 00 80 0a 00 00 00 00 00\n\
00 00 04 00 ee ff 07 02 00 00 00 00 00 00 80 05\n\
00 00 00 00 00 00 00 02 07 00 00 00 00 00 00 80\n\
01 00 00 00 0a 00 00 00 00 00 00 00 07 07 07 07\n\
f3 b5 f0 d0 eb 85 87 b7";

#[test]
fn baseline_matches_its_golden_bytes() {
    let bytes = small_baseline().encode();
    assert_eq!(hex(&bytes), GOLDEN_BASELINE);
    assert_eq!(Baseline::decode(&unhex(GOLDEN_BASELINE)).unwrap(), small_baseline());
    assert_eq!(small_baseline().content_hash(), 0x88af_bdeb_4b77_8598);
}

#[test]
fn overlay_matches_its_golden_bytes() {
    let bytes = small_overlay().encode();
    assert_eq!(hex(&bytes), GOLDEN_OVERLAY);
    assert_eq!(Overlay::decode(&unhex(GOLDEN_OVERLAY)).unwrap(), small_overlay());
    assert_eq!(small_overlay().digest(), 0xefbd_2ffd_c71e_5bf3);
}

#[test]
fn baseline_round_trips_and_exposes_its_rows() {
    let baseline = small_baseline();
    assert_eq!(Baseline::decode(&baseline.encode()).unwrap(), baseline);
    assert_eq!(baseline.assets(), &assets());

    let used: Vec<_> = baseline.schemas().iter().map(ComponentSchema::component).collect();
    assert_eq!(used, [A, B, C], "the registry's D is not carried");
    let a_schema = baseline.schema(A).unwrap();
    assert_eq!((a_schema.schema_version(), a_schema.element_size()), (1, 4));
    assert_eq!(a_schema.fields(), [field(1, 0, 2), field(4, 2, 2)], "fields are in ID order");
    assert_eq!(a_schema.field(FieldId(4)), Some(field(4, 2, 2)));
    assert_eq!(a_schema.field(FieldId(2)), None);
    assert!(baseline.schema(D).is_none());

    let [with_b, with_c] = baseline.archetypes() else { panic!("two archetypes") };
    let keys = |archetype: &Archetype| archetype.columns().map(|c| c.component).collect::<Vec<_>>();
    assert_eq!(with_b.ids(), [cooked(1), cooked(2)]);
    assert_eq!(keys(with_b), [A, B]);
    let column = with_b.column(B).unwrap();
    assert_eq!(column.element_size, 2);
    assert_eq!(column.bytes, [0xB1, 0xB1, 0xB2, 0xB2], "rows are in ID order");
    assert_eq!(with_b.column(A).unwrap().bytes, [1, 1, 1, 1, 2, 2, 2, 2]);
    assert!(with_b.column(C).is_none());
    assert!(with_b.has(B) && !with_b.has(C));

    assert_eq!(with_c.ids(), [cooked(3)]);
    assert_eq!(keys(with_c), [A, C]);
    assert_eq!(with_c.column(A).unwrap().bytes, [3, 3, 3, 3]);
    assert_eq!(with_c.column(C).unwrap().element_size, 0);
    assert!(with_c.column(C).unwrap().bytes.is_empty());

    assert!(baseline.contains(cooked(2)));
    assert!(!baseline.contains(cooked(4)));
    assert_eq!(baseline.archetype_of(cooked(3)), Some(with_c));
    assert_eq!(baseline.archetype_of(cooked(1)), Some(with_b));
}

#[test]
fn overlay_round_trips_and_orders_its_records() {
    let overlay = small_overlay();
    assert_eq!(Overlay::decode(&overlay.encode()).unwrap(), overlay);
    assert_eq!(overlay.baseline_hash(), BASELINE_HASH);
    let expected = [
        spawn(runtime(5), &[a(5), b(9)]),
        owner(runtime(5), None),
        destroy(cooked(1)),
        add(cooked(2), c()),
        remove(cooked(2), B),
        set_field(cooked(2), A, 4),
        owner(cooked(2), Some(runtime(5))),
        from_baseline(cooked(7), &[a(7)]),
    ];
    assert_eq!(overlay.records(), expected);
    let used: Vec<_> = overlay.schemas().iter().map(ComponentSchema::component).collect();
    assert_eq!(used, [A, B, C]);
    assert_eq!(overlay.schema(B).unwrap().schema_version(), 3);
}

#[test]
fn empty_documents_round_trip() {
    let baseline = Baseline::from_rows(AssetSet::new(), schemas(), []).unwrap();
    assert_eq!(baseline.encode(), sealed(b"LBAS", &[0; 16]));
    assert_eq!(Baseline::decode(&baseline.encode()).unwrap(), baseline);
    let overlay = Overlay::new(0, schemas(), []).unwrap();
    assert_eq!(overlay.encode(), sealed(b"LOVL", &[0; 16]));
    assert_eq!(Overlay::decode(&overlay.encode()).unwrap(), overlay);
    // An entity with no components is still a row.
    let bare = Baseline::from_rows(AssetSet::new(), [], [row(cooked(1), &[])]).unwrap();
    assert_eq!(Baseline::decode(&bare.encode()).unwrap(), bare);
}

/// A small deterministic generator (splitmix64), so failures reproduce.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}

#[test]
fn construction_order_does_not_change_the_encoding() {
    let baseline = small_baseline().encode();
    let overlay = small_overlay().encode();
    let reversed_assets: AssetSet =
        [AssetId::from_bits(0x11), AssetId::from_bits(0x22)].into_iter().collect();
    let mut rng = Rng(7);
    for _ in 0..200 {
        let mut registry = vec![
            schema(D, 1, 1, &[field(1, 0, 1)]),
            schema(C, 1, 0, &[]),
            schema(B, 3, 2, &[field(1, 0, 2)]),
            schema(A, 1, 4, &[field(1, 0, 2), field(4, 2, 2)]),
        ];
        rng.shuffle(&mut registry);

        let mut rows = baseline_rows();
        rng.shuffle(&mut rows);
        for row in &mut rows {
            rng.shuffle(&mut row.components);
        }
        let reordered = Baseline::from_rows(reversed_assets.clone(), registry.clone(), rows);
        let reordered = reordered.unwrap();
        assert_eq!(reordered, small_baseline());
        assert_eq!(reordered.encode(), baseline);

        let mut records = overlay_records();
        rng.shuffle(&mut records);
        for record in &mut records {
            if let Record::Spawn { components, .. } = record {
                rng.shuffle(components);
            }
        }
        let reordered = Overlay::new(BASELINE_HASH, registry, records).unwrap();
        assert_eq!(reordered, small_overlay());
        assert_eq!(reordered.encode(), overlay);
    }
}

#[test]
fn hashes_follow_content_and_are_kept() {
    let baseline = small_baseline();
    let encoded = baseline.encode();
    let (body, trailer) = encoded.split_at(encoded.len() - 8);
    assert_eq!(baseline.content_hash(), xxh64(body, 0));
    assert_eq!(baseline.content_hash().to_le_bytes(), trailer);
    assert_eq!(Baseline::decode(&encoded).unwrap().content_hash(), baseline.content_hash());

    let mut rows = baseline_rows();
    rows[0].components[0].bytes[0] ^= 1;
    assert_ne!(baseline_of(&rows).content_hash(), baseline.content_hash());
    let fewer_assets = Baseline::from_rows(AssetSet::new(), schemas(), baseline_rows()).unwrap();
    assert_ne!(fewer_assets.content_hash(), baseline.content_hash());
    let mut other_layout = schemas();
    other_layout[0] = schema(A, 1, 4, &[field(1, 0, 2), field(4, 2, 1)]);
    let relaid = Baseline::from_rows(assets(), other_layout, baseline_rows()).unwrap();
    assert_ne!(relaid.content_hash(), baseline.content_hash(), "the schema is content");
    // So is the layout digest alone: the same fields under another digest.
    let mut other_digest = schemas();
    let a = &other_digest[0];
    let fields = a.fields().iter().copied();
    other_digest[0] = ComponentSchema::new(A, 1, 4, a.layout_digest() ^ 1, fields).unwrap();
    let redigested = Baseline::from_rows(assets(), other_digest.clone(), baseline_rows()).unwrap();
    assert_ne!(redigested.content_hash(), baseline.content_hash(), "the digest is content");
    let redigested = overlay_of(BASELINE_HASH, &overlay_records());
    let records = overlay_records();
    let other = Overlay::new(BASELINE_HASH, other_digest, records).unwrap();
    assert_ne!(other.digest(), redigested.digest(), "the digest is content");

    let overlay = small_overlay();
    let encoded = overlay.encode();
    assert_eq!(overlay.digest(), xxh64(&encoded[..encoded.len() - 8], 0));
    assert_eq!(Overlay::decode(&encoded).unwrap().digest(), overlay.digest());
    assert_ne!(overlay_of(1, &overlay_records()).digest(), overlay.digest());
    let mut records = overlay_records();
    records.pop();
    assert_ne!(overlay_of(BASELINE_HASH, &records).digest(), overlay.digest());
}

#[test]
fn schemas_are_checked() {
    let rejects = |size: u32, fields: &[FieldLayout]| {
        let error = ComponentSchema::new(A, 1, size, 0, fields.iter().copied()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    };
    rejects(4, &[field(1, 0, 2), field(1, 2, 2)]);
    rejects(4, &[field(1, 0, 3), field(2, 2, 2)]);
    rejects(4, &[field(1, 0, 2), field(2, 0, 2)]);
    rejects(4, &[field(1, 3, 2)]);
    rejects(4, &[field(1, 4, 1)]);
    rejects(4, &[field(1, u32::MAX, 2)]);
    rejects(4, &[field(1, 0, u32::MAX)]);
    rejects(4, &[field(1, 0, 0)]);
    rejects(0, &[field(1, 0, 1)]);
    rejects(MAX_COMPONENT_BYTES + 1, &[]);

    // Fields may leave padding between them and need not be given in order.
    let padded = schema(A, 1, 8, &[field(9, 6, 2), field(2, 0, 1), field(5, 2, 2)]);
    let ids: Vec<_> = padded.fields().iter().map(|field| field.id.0).collect();
    assert_eq!(ids, [2, 5, 9]);
    assert_eq!(schema(A, 1, MAX_COMPONENT_BYTES, &[]).element_size(), MAX_COMPONENT_BYTES);
}

#[test]
fn baseline_construction_rejects_inconsistent_rows() {
    let rejects = |rows: &[BaselineRow]| {
        let error = Baseline::from_rows(AssetSet::new(), schemas(), rows.to_vec()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    };
    rejects(&[row(runtime(1), &[a(1)])]);
    rejects(&[row(cooked(1), &[a(1)]), row(cooked(1), &[a(2)])]);
    rejects(&[row(cooked(1), &[a(1)]), row(cooked(1), &[b(2)])]);
    rejects(&[row(cooked(1), &[a(1), a(2)])]);
    rejects(&[row(cooked(1), &[a(1)]), row(cooked(2), &[data(A, &[0; 5])])]);
    rejects(&[row(cooked(1), &[data(A, &[0; 3])])]);
    rejects(&[row(cooked(1), &[data(C, &[0])])]);
    rejects(&[row(cooked(1), &[data(ComponentKey(0xEE), &[0])])]);

    let twice = [schema(A, 1, 4, &[]), schema(A, 2, 4, &[])];
    let error = Baseline::from_rows(AssetSet::new(), twice, [row(cooked(1), &[a(1)])]);
    assert_eq!(error.unwrap_err().kind(), ErrorKind::InvalidData);

    let largest = vec![0; MAX_COMPONENT_BYTES as usize];
    let large = [schema(A, 1, MAX_COMPONENT_BYTES, &[])];
    let baseline =
        Baseline::from_rows(AssetSet::new(), large, [row(cooked(1), &[data(A, &largest)])])
            .unwrap();
    assert_eq!(Baseline::decode(&baseline.encode()).unwrap(), baseline);
}

#[test]
fn overlay_construction_rejects_everything_that_is_not_canonical() {
    let rejects = |records: &[Record]| {
        let error = Overlay::new(0, schemas(), records.to_vec()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    };
    let (c1, c2, c3) = (cooked(1), cooked(2), cooked(3));
    let (r1, r2, r3) = (runtime(1), runtime(2), runtime(3));

    // The kind of ID each record takes.
    rejects(&[spawn(c1, &[a(1)])]);
    rejects(&[from_baseline(r1, &[a(1)])]);
    rejects(&[destroy(r1)]);
    // One record per (entity, kind, component, field).
    rejects(&[spawn(r1, &[a(1)]), spawn(r1, &[a(1)])]);
    rejects(&[destroy(c1), destroy(c1)]);
    rejects(&[add(c1, a(1)), add(c1, a(2))]);
    rejects(&[remove(c1, A), remove(c1, A)]);
    rejects(&[set_field(c1, A, 1), set_field(c1, A, 1)]);
    rejects(&[owner(c1, None), owner(c1, Some(c2))]);
    rejects(&[spawn(r1, &[a(1), a(2)])]);
    // A destroyed entity has nothing else.
    rejects(&[destroy(c1), from_baseline(c1, &[a(1)])]);
    rejects(&[destroy(c1), set_field(c1, A, 1)]);
    rejects(&[destroy(c1), owner(c1, None)]);
    // A spawned entity is described by its spawn alone.
    rejects(&[spawn(r1, &[a(1)]), add(r1, b(1))]);
    rejects(&[spawn(r1, &[a(1)]), add(r1, a(2))]);
    rejects(&[spawn(r1, &[a(1)]), remove(r1, B)]);
    rejects(&[spawn(r1, &[a(1)]), set_field(r1, A, 1)]);
    rejects(&[from_baseline(c1, &[a(1)]), add(c1, b(1))]);
    rejects(&[from_baseline(c1, &[a(1)]), remove(c1, A)]);
    rejects(&[from_baseline(c1, &[a(1)]), set_field(c1, A, 1)]);
    // A runtime entity exists here only through its spawn.
    rejects(&[set_field(r1, A, 1)]);
    rejects(&[add(r1, a(1))]);
    rejects(&[owner(r1, None)]);
    // A component is removed, written whole or written by field, one of the three.
    rejects(&[add(c1, a(1)), remove(c1, A)]);
    rejects(&[set_field(c1, A, 1), remove(c1, A)]);
    rejects(&[add(c1, a(1)), set_field(c1, A, 1)]);
    // Ownership.
    rejects(&[owner(c1, Some(c1))]);
    rejects(&[owner(c1, Some(c2)), owner(c2, Some(c1))]);
    rejects(&[owner(c1, Some(c2)), owner(c2, Some(c3)), owner(c3, Some(c1))]);
    rejects(&[
        spawn(r1, &[]),
        spawn(r2, &[]),
        spawn(r3, &[]),
        owner(r1, Some(r2)),
        owner(r2, Some(r3)),
        owner(r3, Some(r2)),
    ]);
    // Sizes and fields come from the schema.
    rejects(&[add(c1, data(A, &[0; 3]))]);
    rejects(&[spawn(r1, &[data(B, &[0; 3])])]);
    rejects(&[add(c1, data(ComponentKey(0xEE), &[0]))]);
    rejects(&[set_field(c1, A, 2)]);
    rejects(&[set_field(c1, C, 1)]);
    rejects(&[Record::SetField { id: c1, component: A, field: FieldId(1), bytes: vec![0; 3] }]);
    rejects(&[Record::SetField { id: c1, component: A, field: FieldId(1), bytes: vec![] }]);
    rejects(&[Record::SetField {
        id: c1,
        component: ComponentKey(0xEE),
        field: FieldId(1),
        bytes: vec![0],
    }]);

    // The same component and field on different entities, different fields of one
    // component, long acyclic ownership chains, and an owner this overlay destroys (a
    // `Destroy` is a departure as much as a death) are all fine.
    let fine = [
        set_field(c1, A, 1),
        set_field(c1, A, 4),
        set_field(c2, A, 1),
        add(c1, b(1)),
        remove(c1, C),
        spawn(r1, &[a(1)]),
        owner(r1, Some(c1)),
        owner(c1, Some(c2)),
        owner(c2, Some(c3)),
        owner(c3, Some(cooked(99))),
        from_baseline(cooked(8), &[]),
        owner(cooked(8), Some(c3)),
        destroy(cooked(4)),
        owner(cooked(5), Some(cooked(4))),
    ];
    assert_eq!(Overlay::new(0, schemas(), fine).unwrap().records().len(), 14);
}

#[test]
fn rebase_keeps_what_still_has_a_target() {
    let records = vec![
        // Entity 1 leaves the baseline: everything about it is dropped.
        set_field(cooked(1), A, 1),
        set_field(cooked(1), B, 1),
        owner(cooked(1), Some(runtime(5))),
        // Entity 2 stays but loses component B.
        set_field(cooked(2), A, 1),
        set_field(cooked(2), B, 1),
        // Entity 3 stays.
        add(cooked(3), d(1)),
        remove(cooked(3), C),
        owner(cooked(3), None),
        // Entity 4 was destroyed here and has now left the baseline as well.
        destroy(cooked(4)),
        // Runtime entity 5 and migrated entity 7 are spawned by the overlay.
        spawn(runtime(5), &[a(5)]),
        owner(runtime(5), Some(cooked(3))),
        from_baseline(cooked(7), &[a(7)]),
    ];
    let original = baseline_of(&[
        row(cooked(1), &[a(1), b(1)]),
        row(cooked(2), &[a(2), b(2)]),
        row(cooked(3), &[a(3), c()]),
        row(cooked(4), &[a(4)]),
    ]);
    let overlay = overlay_of(original.content_hash(), &records);
    overlay.check_against(&original).unwrap();

    let patched = baseline_of(&[row(cooked(2), &[a(2)]), row(cooked(3), &[c(), a(3)])]);
    assert_eq!(overlay.check_against(&patched).unwrap_err().kind(), ErrorKind::VersionMismatch);
    let (rebased, dropped) = overlay.rebase(&patched).unwrap();

    assert_eq!(
        dropped,
        [
            set_field(cooked(1), A, 1),
            set_field(cooked(1), B, 1),
            owner(cooked(1), Some(runtime(5))),
            set_field(cooked(2), B, 1),
            destroy(cooked(4)),
        ]
    );
    let kept = [
        spawn(runtime(5), &[a(5)]),
        owner(runtime(5), Some(cooked(3))),
        set_field(cooked(2), A, 1),
        add(cooked(3), d(1)),
        remove(cooked(3), C),
        owner(cooked(3), None),
        from_baseline(cooked(7), &[a(7)]),
    ];
    assert_eq!(rebased.records(), kept);
    assert_eq!(rebased.baseline_hash(), patched.content_hash());
    rebased.check_against(&patched).unwrap();
    let used: Vec<_> = rebased.schemas().iter().map(ComponentSchema::component).collect();
    assert_eq!(used, [A, D], "the schema of B went with its last record");
    assert_eq!(Overlay::decode(&rebased.encode()).unwrap(), rebased, "still canonical");

    let (again, dropped_again) = rebased.rebase(&patched).unwrap();
    assert_eq!(again, rebased, "rebasing is idempotent");
    assert!(dropped_again.is_empty());
}

/// The reviewer's case: the patched row gained the component the overlay adds, never had
/// the one it removes, and the destroyed entity is gone from the baseline.
#[test]
fn rebase_onto_a_row_that_gained_the_added_component() {
    let original = baseline_of(&[row(cooked(1), &[a(1)])]);
    let patched = baseline_of(&[row(cooked(1), &[a(1), b(2)])]);
    let records = [add(cooked(1), b(7)), remove(cooked(1), C), destroy(cooked(9))];
    let overlay = overlay_of(original.content_hash(), &records);

    let (rebased, dropped) = overlay.rebase(&patched).unwrap();
    assert_eq!(rebased.records(), [add(cooked(1), b(7))], "kept: it overwrites the row's B");
    assert_eq!(dropped, [remove(cooked(1), C), destroy(cooked(9))]);
    rebased.check_against(&patched).unwrap();
    assert_eq!(rebased.rebase(&patched).unwrap(), (rebased.clone(), vec![]));
}

#[test]
fn rebase_rewrites_a_migrated_entity_that_became_a_local_row() {
    let original = baseline_of(&[row(cooked(1), &[a(1)])]);
    // The patch moves cooked entity 7 into this region, with components A, B and C.
    let patched = baseline_of(&[row(cooked(1), &[a(1)]), row(cooked(7), &[a(0), b(0), c()])]);
    let records = [from_baseline(cooked(7), &[a(7), d(7)]), owner(cooked(7), Some(cooked(1)))];
    let overlay = overlay_of(original.content_hash(), &records);
    overlay.check_against(&original).unwrap();

    let (rebased, dropped) = overlay.rebase(&patched).unwrap();
    assert!(dropped.is_empty());
    let local = [
        add(cooked(7), a(7)),
        add(cooked(7), d(7)),
        remove(cooked(7), B),
        remove(cooked(7), C),
        owner(cooked(7), Some(cooked(1))),
    ];
    assert_eq!(rebased.records(), local, "the same state, said as a local row says it");
    rebased.check_against(&patched).unwrap();
    assert_eq!(rebased.rebase(&patched).unwrap(), (rebased.clone(), vec![]));
}

#[test]
fn rebase_onto_the_same_baseline_changes_nothing() {
    let baseline = small_baseline();
    let records = [
        set_field(cooked(1), A, 1),
        set_field(cooked(1), B, 1),
        set_field(cooked(3), A, 1),
        remove(cooked(2), B),
        spawn(runtime(4), &[d(1)]),
        from_baseline(cooked(9), &[]),
    ];
    let overlay = overlay_of(baseline.content_hash(), &records);
    overlay.check_against(&baseline).unwrap();
    assert_eq!(overlay.rebase(&baseline).unwrap(), (overlay.clone(), vec![]));
}

#[test]
fn check_against_judges_what_needs_the_baseline() {
    let baseline = small_baseline();
    let fits =
        |records: &[Record]| overlay_of(baseline.content_hash(), records).check_against(&baseline);
    let rejects = |records: &[Record]| {
        assert_eq!(fits(records).unwrap_err().kind(), ErrorKind::InvalidData, "{records:?}");
    };
    // A row of this baseline is never spawned from a baseline.
    rejects(&[from_baseline(cooked(1), &[a(1)])]);
    // Records against rows that do not exist.
    rejects(&[destroy(cooked(9))]);
    rejects(&[add(cooked(9), a(1))]);
    rejects(&[remove(cooked(9), A)]);
    rejects(&[set_field(cooked(9), A, 1)]);
    rejects(&[owner(cooked(9), None)]);
    // Components the row does not have.
    rejects(&[remove(cooked(1), C)]);
    rejects(&[set_field(cooked(1), D, 1)]);

    fits(&[
        destroy(cooked(1)),
        add(cooked(2), a(9)),
        add(cooked(2), d(9)),
        remove(cooked(3), C),
        set_field(cooked(3), A, 4),
        from_baseline(cooked(9), &[a(1)]),
        owner(cooked(9), Some(cooked(2))),
        spawn(runtime(1), &[]),
    ])
    .unwrap();
}

/// Frames `body` as a document: header at its kind's version, body and a correct hash.
fn sealed(magic: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let version = match magic {
        b"LBAS" => BASELINE_FORMAT_VERSION,
        b"LOVL" => OVERLAY_FORMAT_VERSION,
        _ => LAYOUT_FORMAT_VERSION,
    };
    let mut bytes = magic.to_vec();
    bytes.extend_from_slice(&version.to_le_bytes());
    bytes.extend_from_slice(&[0, 0]);
    bytes.extend_from_slice(body);
    reseal(&mut bytes);
    bytes
}

/// Appends the hash of `bytes`.
fn reseal(bytes: &mut Vec<u8>) {
    let hash = xxh64(bytes, 0);
    bytes.extend_from_slice(&hash.to_le_bytes());
}

fn words(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn quads(quads: &[u64]) -> Vec<u8> {
    quads.iter().flat_map(|quad| quad.to_le_bytes()).collect()
}

/// One encoded schema: key, version, element size, the digest [`digest`] gives the key,
/// and (ID, offset, size) per field.
fn schema_bytes(key: u64, version: u32, size: u32, fields: &[(u16, u32, u32)]) -> Vec<u8> {
    let mut bytes = quads(&[key]);
    bytes.extend(words(&[version, size]));
    bytes.extend(quads(&[digest(key)]));
    bytes.extend(words(&[fields.len() as u32]));
    for &(id, offset, size) in fields {
        bytes.extend(id.to_le_bytes());
        bytes.extend(words(&[offset, size]));
    }
    bytes
}

/// An encoded schema table.
fn table(schemas: &[Vec<u8>]) -> Vec<u8> {
    [words(&[schemas.len() as u32]), schemas.concat()].concat()
}

#[test]
fn decode_checks_the_frame() {
    let baseline = small_baseline().encode();
    let overlay = small_overlay().encode();
    assert_eq!(Overlay::decode(&baseline).unwrap_err().kind(), ErrorKind::InvalidData);
    assert_eq!(Baseline::decode(&overlay).unwrap_err().kind(), ErrorKind::InvalidData);

    let mut future = baseline[..baseline.len() - 8].to_vec();
    future[4] = 4;
    reseal(&mut future);
    assert_eq!(Baseline::decode(&future).unwrap_err().kind(), ErrorKind::VersionMismatch);

    let mut reserved = overlay[..overlay.len() - 8].to_vec();
    reserved[6] = 1;
    reseal(&mut reserved);
    assert_eq!(Overlay::decode(&reserved).unwrap_err().kind(), ErrorKind::InvalidData);

    let mut trailing = baseline[..baseline.len() - 8].to_vec();
    trailing.push(0);
    reseal(&mut trailing);
    assert_eq!(Baseline::decode(&trailing).unwrap_err().kind(), ErrorKind::InvalidData);
}

/// Format 1, the format before the layout digest, is refused as any other format is: a
/// well-sealed document of it is `VersionMismatch`, never read as format 2.
#[test]
fn a_format_1_document_is_refused() {
    let (baseline, overlay) = (unhex(FORMAT_1_BASELINE), unhex(FORMAT_1_OVERLAY));
    assert_eq!(&baseline[4..8], &[1, 0, 0, 0]);
    assert_eq!(
        xxh64(&baseline[..baseline.len() - 8], 0).to_le_bytes(),
        baseline[baseline.len() - 8..]
    );
    let error = Baseline::decode(&baseline).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::VersionMismatch, "{error}");
    let error = Overlay::decode(&overlay).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::VersionMismatch, "{error}");
    // The format-3 bytes of the same content, relabelled as format 1, are refused too.
    let mut relabelled = small_baseline().encode();
    relabelled.truncate(relabelled.len() - 8);
    relabelled[4] = 1;
    reseal(&mut relabelled);
    assert_eq!(Baseline::decode(&relabelled).unwrap_err().kind(), ErrorKind::VersionMismatch);
}

/// `write_table` is the schema table a document embeds, byte for byte, and `read_table`
/// reads it back from the front of a slice, advancing past it; both are the one encoding
/// `lactose-persist` writes a save's resource schemas in.
#[test]
fn the_schema_table_is_exported() {
    let all = schemas();
    let mut written = Vec::new();
    write_table(&all, &mut written);
    let expected = [
        words(&[4]),
        schema_bytes(0x0A, 1, 4, &[(1, 0, 2), (4, 2, 2)]),
        schema_bytes(0x0B, 3, 2, &[(1, 0, 2)]),
        schema_bytes(0x0C, 1, 0, &[]),
        schema_bytes(0x0D, 1, 1, &[(1, 0, 1)]),
    ]
    .concat();
    assert_eq!(written, expected);
    // An overlay carrying every schema embeds the same bytes after its frame header and
    // baseline hash.
    let records = [spawn(runtime(1), &[a(1), b(2), c(), d(3)])];
    let encoded = Overlay::new(BASELINE_HASH, all.clone(), records).unwrap().encode();
    assert_eq!(&encoded[16..16 + written.len()], written.as_slice());

    // Read from the front, the rest left behind.
    let mut bytes = [written.as_slice(), &[0xEE, 0xFF]].concat();
    let mut rest = bytes.as_slice();
    assert_eq!(read_table(&mut rest).unwrap(), all);
    assert_eq!(rest, &[0xEE, 0xFF]);
    let mut empty = Vec::new();
    write_table(&[], &mut empty);
    assert_eq!(read_table(&mut empty.as_slice()).unwrap(), []);

    // Refusals leave the slice where it was: every truncation, a table out of order, a
    // schema that is not well-formed, and fields out of order.
    let refuses = |bytes: &[u8]| {
        let mut rest = bytes;
        let error = read_table(&mut rest).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
        assert_eq!(rest.len(), bytes.len());
    };
    for len in 0..written.len() {
        refuses(&written[..len]);
    }
    refuses(&table(&[schema_bytes(0x0B, 1, 2, &[]), schema_bytes(0x0A, 1, 2, &[])]));
    refuses(&table(&[schema_bytes(0x0A, 1, 2, &[]), schema_bytes(0x0A, 1, 2, &[])]));
    refuses(&table(&[schema_bytes(0x0A, 1, 2, &[(1, 1, 2)])]));
    refuses(&table(&[schema_bytes(0x0A, 1, 4, &[(2, 0, 2), (1, 2, 2)])]));
    bytes[0] = 0xFF;
    refuses(&bytes);
}

#[test]
fn decode_refuses_an_oversized_document_before_reading_it() {
    // Zeroed pages that are never touched: the length is all the decoder looks at.
    let oversized = vec![0u8; MAX_DOCUMENT_BYTES + 1];
    assert_eq!(Baseline::decode(&oversized).unwrap_err().kind(), ErrorKind::ResourceExhausted);
    assert_eq!(Overlay::decode(&oversized).unwrap_err().kind(), ErrorKind::ResourceExhausted);
}

/// Decoding allocates a bounded multiple of the input. These are the two densest cases,
/// and the README's "at most eight times" rests on these sizes on a 64-bit host.
#[test]
fn decoded_sizes_bound_the_memory_a_document_can_claim() {
    // An overlay of `Destroy` records: nine bytes each on the wire.
    assert!(size_of::<Record>() <= 8 * 9, "Record is {} bytes", size_of::<Record>());
    // A baseline of one-row archetypes without components: sixteen bytes each on the
    // wire, held as an archetype, one row ID and one index entry.
    let per_archetype = size_of::<Archetype>() + size_of::<NetId>() + size_of::<(NetId, u32)>();
    assert!(per_archetype <= 8 * 16, "an empty archetype costs {per_archetype} bytes");
}

#[test]
fn decode_rejects_well_sealed_documents_that_are_not_canonical() {
    let baseline = |body: Vec<u8>| Baseline::decode(&sealed(b"LBAS", &body));
    let overlay = |body: Vec<u8>| Overlay::decode(&sealed(b"LOVL", &body));
    let join = |parts: &[Vec<u8>]| parts.concat();
    let c1 = cooked(1).to_bits();
    let c2 = cooked(2).to_bits();
    let c3 = cooked(3).to_bits();

    // The smallest baseline with a row: no assets, component A of one byte in one field.
    let a_schema = schema_bytes(0x0A, 7, 1, &[(1, 0, 1)]);
    let a_table = table(core::slice::from_ref(&a_schema));
    let archetype = |ids: &[u64], column: &[u8]| {
        join(&[
            words(&[1]),
            quads(&[0x0A]),
            words(&[ids.len() as u32]),
            quads(ids),
            column.to_vec(),
        ])
    };
    let good = join(&[words(&[0, 0]), a_table.clone(), words(&[1]), archetype(&[c1, c2], &[1, 2])]);
    let one_byte = [schema(A, 7, 1, &[field(1, 0, 1)])];
    let expected = Baseline::from_rows(
        AssetSet::new(),
        one_byte.clone(),
        [row(cooked(1), &[data(A, &[1])]), row(cooked(2), &[data(A, &[2])])],
    );
    assert_eq!(baseline(good).unwrap(), expected.unwrap());

    let with_archetypes = |assets: Vec<u8>, table: &[u8], archetypes: &[Vec<u8>]| {
        join(&[assets, table.to_vec(), words(&[archetypes.len() as u32]), archetypes.concat()])
    };
    // Both sets empty: the asset set, then the spawnable set.
    let no_assets = || words(&[0, 0]);
    let no_table = table(&[]);
    let one_row = || [archetype(&[c1], &[1])];
    let spawnable = |ids: &[u64]| join(&[words(&[0, ids.len() as u32]), quads(ids)]);
    let bad_baselines = [
        // Asset sets: descending, duplicated, zero.
        with_archetypes(join(&[words(&[2]), quads(&[2, 1]), words(&[0])]), &no_table, &[]),
        with_archetypes(join(&[words(&[2]), quads(&[1, 1]), words(&[0])]), &no_table, &[]),
        with_archetypes(join(&[words(&[1]), quads(&[0]), words(&[0])]), &no_table, &[]),
        // Spawnable sets: descending, duplicated, zero, and one that shares an asset.
        with_archetypes(spawnable(&[2, 1]), &no_table, &[]),
        with_archetypes(spawnable(&[1, 1]), &no_table, &[]),
        with_archetypes(spawnable(&[0]), &no_table, &[]),
        with_archetypes(
            join(&[words(&[1]), quads(&[7]), words(&[2]), quads(&[5, 7])]),
            &no_table,
            &[],
        ),
        // A schema nothing uses, and a table that is descending or repeats a component.
        with_archetypes(no_assets(), &a_table, &[]),
        with_archetypes(
            no_assets(),
            &table(&[schema_bytes(0x0B, 1, 0, &[]), a_schema.clone()]),
            &[join(&[words(&[2]), quads(&[0x0A, 0x0B]), words(&[1]), quads(&[c1]), vec![1]])],
        ),
        with_archetypes(no_assets(), &table(&[a_schema.clone(), a_schema.clone()]), &one_row()),
        // Schemas: fields descending, repeated, overlapping, out of bounds, empty; too large.
        with_archetypes(
            no_assets(),
            &table(&[schema_bytes(0x0A, 7, 1, &[(2, 0, 1), (1, 0, 1)])]),
            &one_row(),
        ),
        with_archetypes(
            no_assets(),
            &table(&[schema_bytes(0x0A, 7, 1, &[(1, 0, 1), (1, 0, 1)])]),
            &one_row(),
        ),
        with_archetypes(
            no_assets(),
            &table(&[schema_bytes(0x0A, 7, 1, &[(1, 0, 1), (2, 0, 1)])]),
            &one_row(),
        ),
        with_archetypes(no_assets(), &table(&[schema_bytes(0x0A, 7, 1, &[(1, 1, 1)])]), &one_row()),
        with_archetypes(no_assets(), &table(&[schema_bytes(0x0A, 7, 1, &[(1, 0, 2)])]), &one_row()),
        with_archetypes(no_assets(), &table(&[schema_bytes(0x0A, 7, 1, &[(1, 0, 0)])]), &one_row()),
        with_archetypes(
            no_assets(),
            &table(&[schema_bytes(0x0A, 7, MAX_COMPONENT_BYTES + 1, &[])]),
            &[archetype(&[c1], &vec![0; MAX_COMPONENT_BYTES as usize + 1])],
        ),
        // Rows: descending, duplicated, zero, runtime, none.
        with_archetypes(no_assets(), &a_table, &[archetype(&[c2, c1], &[1, 2])]),
        with_archetypes(no_assets(), &a_table, &[archetype(&[c1, c1], &[1, 2])]),
        with_archetypes(no_assets(), &a_table, &[archetype(&[0], &[1])]),
        with_archetypes(no_assets(), &a_table, &[archetype(&[5], &[1])]),
        with_archetypes(no_assets(), &a_table, &[archetype(&[], &[])]),
        // The same archetype twice, and one entity in two archetypes.
        with_archetypes(no_assets(), &a_table, &[archetype(&[c1], &[1]), archetype(&[c2], &[2])]),
        with_archetypes(
            no_assets(),
            &a_table,
            &[join(&[words(&[0, 1]), quads(&[c1])]), archetype(&[c1], &[1])],
        ),
        // A component outside the table, and one listed twice in an archetype.
        with_archetypes(no_assets(), &no_table, &one_row()),
        with_archetypes(
            no_assets(),
            &a_table,
            &[join(&[words(&[2]), quads(&[0x0A, 0x0A]), words(&[1]), quads(&[c1]), vec![1, 1]])],
        ),
        // A column shorter than its rows.
        with_archetypes(no_assets(), &a_table, &[archetype(&[c1, c2], &[1])]),
        // Counts that the remaining bytes cannot hold: the two sets', the table's, a
        // schema's fields', the archetypes'.
        join(&[words(&[u32::MAX])]),
        join(&[words(&[0, u32::MAX])]),
        join(&[words(&[0, 0, u32::MAX])]),
        join(&[words(&[0, 0, 1]), quads(&[0x0A]), words(&[7, 1, u32::MAX])]),
        join(&[words(&[0, 0, 0, u32::MAX])]),
        with_archetypes(no_assets(), &a_table, &[join(&[words(&[u32::MAX])])]),
        with_archetypes(
            no_assets(),
            &a_table,
            &[join(&[words(&[1]), quads(&[0x0A]), words(&[u32::MAX])])],
        ),
    ];
    for (index, body) in bad_baselines.into_iter().enumerate() {
        let error = baseline(body).expect_err(&format!("baseline case {index}"));
        assert_eq!(error.kind(), ErrorKind::InvalidData, "baseline case {index}: {error}");
    }

    // Overlays: a hash, a schema table and records.
    let with_records = |table: &[u8], records: &[Vec<u8>]| {
        join(&[quads(&[0]), table.to_vec(), words(&[records.len() as u32]), records.concat()])
    };
    let record = |tag: u8, id: u64, payload: Vec<u8>| join(&[vec![tag], quads(&[id]), payload]);
    let spawn_empty = |id| record(1, id, words(&[0]));
    let destroy = |id| record(3, id, vec![]);
    let add_a = |id| record(4, id, join(&[quads(&[0x0A]), vec![9]]));
    let remove_a = |id| record(5, id, quads(&[0x0A]));
    let set_a = |id, field: u16| {
        record(6, id, join(&[quads(&[0x0A]), field.to_le_bytes().to_vec(), vec![9]]))
    };
    let owned_by = |id, owner| record(7, id, quads(&[owner]));
    // An owner the overlay destroys decodes and re-encodes to the same bytes.
    let departed_owner =
        sealed(b"LOVL", &with_records(&no_table, &[destroy(c1), owned_by(c2, c1)]));
    let decoded = Overlay::decode(&departed_owner).unwrap();
    assert_eq!(
        decoded.records(),
        [Record::Destroy { id: cooked(1) }, owner(cooked(2), Some(cooked(1)))]
    );
    assert_eq!(decoded.encode(), departed_owner);
    let good = with_records(&a_table, &[add_a(c1), destroy(c2), set_a(c3, 1)]);
    let expected = Overlay::new(
        0,
        one_byte,
        [
            add(cooked(1), data(A, &[9])),
            Record::Destroy { id: cooked(2) },
            Record::SetField { id: cooked(3), component: A, field: FieldId(1), bytes: vec![9] },
        ],
    );
    assert_eq!(overlay(good).unwrap(), expected.unwrap());

    let bad_overlays = [
        // Record order and duplicates.
        with_records(&no_table, &[destroy(c2), destroy(c1)]),
        with_records(&no_table, &[destroy(c1), destroy(c1)]),
        // IDs: zero, and the wrong kind for the record.
        with_records(&no_table, &[destroy(0)]),
        with_records(&no_table, &[destroy(5)]),
        with_records(&no_table, &[spawn_empty(c1)]),
        with_records(&no_table, &[record(2, 5, words(&[0]))]),
        // Tags outside the set.
        with_records(&no_table, &[record(0, c1, vec![])]),
        with_records(&no_table, &[record(8, c1, vec![])]),
        // Schema table: unused entry, missing entry, descending.
        with_records(&a_table, &[destroy(c1)]),
        with_records(&no_table, &[add_a(c1)]),
        with_records(&table(&[schema_bytes(0x0B, 1, 0, &[]), a_schema.clone()]), &[add_a(c1)]),
        // A field the schema lacks.
        with_records(&a_table, &[set_a(c1, 2)]),
        // Contradictions within one entity.
        with_records(&a_table, &[add_a(c1), remove_a(c1)]),
        with_records(&a_table, &[add_a(c1), set_a(c1, 1)]),
        with_records(&a_table, &[remove_a(c1), set_a(c1, 1)]),
        with_records(&no_table, &[destroy(c1), remove_a(c1)]),
        with_records(&a_table, &[spawn_empty(5), add_a(5)]),
        with_records(&no_table, &[spawn_empty(5), remove_a(5)]),
        with_records(&a_table, &[record(2, c1, words(&[0])), set_a(c1, 1)]),
        with_records(&a_table, &[add_a(5)]),
        with_records(&no_table, &[owned_by(5, 0)]),
        // Ownership: self, a cycle.
        with_records(&no_table, &[owned_by(c1, c1)]),
        with_records(&no_table, &[owned_by(c1, c2), owned_by(c2, c1)]),
        // Data cut short by the end of the document.
        with_records(&a_table, &[record(4, c1, quads(&[0x0A]))]),
        // Counts that the remaining bytes cannot hold.
        join(&[quads(&[0]), words(&[u32::MAX])]),
        join(&[quads(&[0]), words(&[0, u32::MAX])]),
        with_records(&no_table, &[record(1, 5, words(&[u32::MAX]))]),
        // A record cut short.
        with_records(&no_table, &[vec![3], vec![0; 4]]),
    ];
    for (index, body) in bad_overlays.into_iter().enumerate() {
        let error = overlay(body).expect_err(&format!("overlay case {index}"));
        assert_eq!(error.kind(), ErrorKind::InvalidData, "overlay case {index}: {error}");
    }
}

/// One of the two decoders, as a function that reports the re-encoding of what it accepted.
type Decoder = fn(&[u8]) -> lactose_core::Result<Vec<u8>>;

fn decoders() -> [(Decoder, Vec<u8>); 4] {
    [
        (
            |bytes| Baseline::decode(bytes).map(|document| document.encode()),
            small_baseline().encode(),
        ),
        (
            |bytes| Baseline::decode(bytes).map(|document| document.encode()),
            spawning_baseline().encode(),
        ),
        (
            |bytes| RegionLayout::decode(bytes).map(|document| document.encode()),
            small_layout().encode(),
        ),
        (
            |bytes| Overlay::decode(bytes).map(|document| document.encode()),
            small_overlay().encode(),
        ),
    ]
}

#[test]
fn decode_rejects_every_truncation_and_every_bit_flip() {
    for (decode, good) in decoders() {
        assert_eq!(decode(&good).unwrap(), good);
        for len in 0..good.len() {
            assert!(decode(&good[..len]).is_err(), "truncated to {len} bytes");
        }
        for bit in 0..good.len() * 8 {
            let mut flipped = good.clone();
            flipped[bit / 8] ^= 1 << (bit % 8);
            assert!(decode(&flipped).is_err(), "bit {bit} flipped");
        }
    }
}

/// Corrupts `bytes` in one of the ways a damaged or hostile document differs from a good
/// one. Counts, offsets and sizes are `u32`s, so overwriting four bytes is what hits them.
fn corrupt(rng: &mut Rng, bytes: &mut Vec<u8>) {
    let at = rng.below(bytes.len());
    match rng.below(6) {
        0 => bytes[at] = rng.next() as u8,
        1 | 2 => {
            let interesting = [0, 1, 2, 0x7FFF_FFFF, 0x8000_0000, u32::MAX, bytes.len() as u32];
            let value = match rng.below(3) {
                0 => rng.next() as u32,
                1 => rng.below(64) as u32,
                _ => interesting[rng.below(interesting.len())],
            };
            let end = (at + 4).min(bytes.len());
            bytes[at..end].copy_from_slice(&value.to_le_bytes()[..end - at]);
        }
        3 => bytes.truncate(at),
        4 => bytes.insert(at, rng.next() as u8),
        _ => {
            bytes.remove(at);
        }
    }
}

#[test]
fn decode_survives_seeded_corruption() {
    for (seed, (decode, good)) in decoders().into_iter().enumerate() {
        let mut rng = Rng(0x5EED + seed as u64);
        let mut accepted = 0;
        for case in 0..40_000 {
            let mut bytes = good[..good.len() - 8].to_vec();
            for _ in 0..=rng.below(3) {
                if !bytes.is_empty() {
                    corrupt(&mut rng, &mut bytes);
                }
            }
            // Half the cases carry the right hash for their corrupted contents, so the
            // decoder's own checks are what stands between them and a document.
            let resealed = rng.below(2) == 0;
            if resealed {
                reseal(&mut bytes);
            } else {
                bytes.extend_from_slice(&good[good.len() - 8..]);
            }
            match decode(&bytes) {
                // Whatever decodes is the canonical encoding of what it decoded to.
                Ok(encoded) => {
                    assert_eq!(encoded, bytes, "case {case} is accepted but not canonical");
                    assert!(resealed || bytes == good, "case {case} passed with a stale hash");
                    accepted += 1;
                }
                Err(error) => {
                    let kind = error.kind();
                    assert!(
                        matches!(kind, ErrorKind::InvalidData | ErrorKind::VersionMismatch),
                        "case {case}: {error}"
                    );
                }
            }
        }
        // Corrupting opaque component bytes yields another valid document, so some cases
        // must get through; if none do, the generator is not reaching past the frame.
        assert!(accepted > 100, "only {accepted} corrupted documents were well-formed");
    }
}

// Streaming's part of the format (`README.md`, "Formats" and "A region's asset set"; D175):
// the documents' versions are their own, the baseline's format 3 declares a spawnable set,
// and the layout is a document of its own, each with golden bytes.

/// Each kind of document carries its own version in bytes four and five, and the overlay's
/// is not the baseline's by construction: the baseline's moved to 3 and this test's overlay
/// half did not change.
#[test]
fn each_document_carries_the_version_of_its_kind() {
    let baseline = small_baseline().encode();
    assert_eq!(baseline[4..6], BASELINE_FORMAT_VERSION.to_le_bytes());
    let overlay = small_overlay().encode();
    assert_eq!(overlay[4..6], OVERLAY_FORMAT_VERSION.to_le_bytes());
    assert_eq!(OVERLAY_FORMAT_VERSION, 2, "an overlay's bytes are a save's and the wire's");
    assert_eq!(<RegionLayout as Asset>::FORMAT_VERSION, u32::from(LAYOUT_FORMAT_VERSION));
}

/// A baseline built from rows declares no spawnable set until `with_spawnable` gives it
/// one, and its format-3 bytes hold an empty one.
#[test]
fn a_baseline_from_rows_declares_no_spawnable_set() {
    assert!(small_baseline().spawnable().is_empty());
    assert!(Baseline::decode(&unhex(GOLDEN_BASELINE)).unwrap().spawnable().is_empty());
}

/// The layout is one asset under one name, of a kind of its own.
#[test]
fn the_layout_is_published_under_one_name() {
    assert_eq!(RegionLayout::ID, AssetId::from_name("region_layout"));
    assert_eq!(<RegionLayout as Asset>::KIND, AssetKind::from_name("region_layout"));
}

fn entry(region: u64, x: i32, y: i32) -> LayoutEntry {
    LayoutEntry { region, x, y, seed: 0x5EED_0000 + region, baseline: 0xBA5E_0000 + region }
}

/// Three regions given out of order, one at a negative cell.
fn small_layout() -> RegionLayout {
    RegionLayout::from_entries([entry(9, 1, 0), entry(3, -1, 2), entry(5, 0, 0)]).expect("a layout")
}

/// `small_layout`'s bytes: the frame, a count of three, and the entries of regions 3, 5 and
/// 9, each its region, its cell's x and y, its seed and its baseline.
const GOLDEN_LAYOUT: &str = "\
4c 4c 41 59 01 00 00 00 03 00 00 00 03 00 00 00\n\
00 00 00 00 ff ff ff ff 02 00 00 00 03 00 ed 5e\n\
00 00 00 00 03 00 5e ba 00 00 00 00 05 00 00 00\n\
00 00 00 00 00 00 00 00 00 00 00 00 05 00 ed 5e\n\
00 00 00 00 05 00 5e ba 00 00 00 00 09 00 00 00\n\
00 00 00 00 01 00 00 00 00 00 00 00 09 00 ed 5e\n\
00 00 00 00 09 00 5e ba 00 00 00 00 01 82 61 5b\n\
c4 d7 28 46";

/// The layout's golden bytes: three regions given out of order, one at a negative cell.
#[test]
fn layout_matches_its_golden_bytes() {
    let layout = small_layout();
    let regions: Vec<u64> = layout.entries().iter().map(|entry| entry.region).collect();
    assert_eq!(regions, [3, 5, 9], "entries ascend by region whatever the order given");
    assert_eq!(layout.entry(3), Some(&entry(3, -1, 2)));
    assert_eq!(layout.entry(4), None);
    let bytes = layout.encode();
    assert_eq!(hex(&bytes), GOLDEN_LAYOUT);
    assert_eq!(&bytes[..4], b"LLAY");
    assert_eq!(bytes[4..8], [1, 0, 0, 0]);
    // The frame, a count and three entries of 32 bytes.
    assert_eq!(bytes.len(), 8 + 4 + 3 * 32 + 8);
    assert_eq!(xxh64(&bytes[..bytes.len() - 8], 0), layout.content_hash());
    assert_eq!(layout.content_hash(), 0x4628_d7c4_5b61_8201);
    assert_eq!(RegionLayout::decode(&unhex(GOLDEN_LAYOUT)).expect("the golden bytes"), layout);
    let (id, cooked) = layout.cook();
    assert_eq!(id, RegionLayout::ID);
    assert_eq!(cooked.bytes, bytes);
    assert_eq!(cooked.header.kind(), <RegionLayout as Asset>::KIND);
    assert_eq!(cooked.header.format_version(), 1);
    assert!(cooked.header.dependencies().is_empty());
}

/// A layout places a region once and a cell once, built or decoded.
#[test]
fn a_layout_refuses_a_region_or_a_cell_placed_twice() {
    let twice = RegionLayout::from_entries([entry(3, 0, 0), entry(3, 1, 0)]).unwrap_err();
    assert_eq!(twice.kind(), ErrorKind::InvalidData, "{twice}");
    let shared = RegionLayout::from_entries([entry(3, 0, 0), entry(4, 0, 0)]).unwrap_err();
    assert_eq!(shared.kind(), ErrorKind::InvalidData, "{shared}");
    // Two regions may share a baseline: equal cooked content is one asset.
    let mut same = entry(4, 1, 0);
    same.baseline = entry(3, 0, 0).baseline;
    RegionLayout::from_entries([entry(3, 0, 0), same]).expect("a shared baseline");
    let empty = RegionLayout::from_entries([]).expect("no region");
    assert!(empty.entries().is_empty());
    assert_eq!(empty.encode(), sealed(b"LLAY", &[0; 4]));
    assert_eq!(RegionLayout::decode(&empty.encode()).expect("no region"), empty);

    // The same refusals of well-sealed bytes, and entries out of order.
    let layout = |entries: &[LayoutEntry]| {
        let mut body = words(&[entries.len() as u32]);
        for entry in entries {
            body.extend(quads(&[entry.region]));
            body.extend(words(&[entry.x.cast_unsigned(), entry.y.cast_unsigned()]));
            body.extend(quads(&[entry.seed, entry.baseline]));
        }
        RegionLayout::decode(&sealed(b"LLAY", &body))
    };
    let good = layout(&[entry(3, -1, 2), entry(5, 0, 0)]).expect("ascending");
    assert_eq!(good, RegionLayout::from_entries([entry(5, 0, 0), entry(3, -1, 2)]).unwrap());
    let bad = [
        vec![entry(5, 0, 0), entry(3, -1, 2)],
        vec![entry(3, 0, 0), entry(3, 1, 0)],
        vec![entry(3, 0, 0), entry(4, 0, 0)],
    ];
    for (index, entries) in bad.iter().enumerate() {
        let error = layout(entries).expect_err(&format!("layout case {index}"));
        assert_eq!(error.kind(), ErrorKind::InvalidData, "layout case {index}: {error}");
    }
    let error = RegionLayout::decode(&sealed(b"LLAY", &words(&[u32::MAX]))).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    let mut future = small_layout().encode();
    future.truncate(future.len() - 8);
    future[4] = 2;
    reseal(&mut future);
    let error = RegionLayout::decode(&future).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::VersionMismatch, "{error}");
}

/// The loader is the decoder, and a layout declares no dependencies.
#[test]
fn the_layout_loader_is_the_decoder() {
    let layout = RegionLayout::from_entries([entry(5, 0, 0)]).expect("a layout");
    let loaded = RegionLayoutLoader.load(&layout.encode(), &[]).expect("the load");
    assert_eq!(loaded, layout);
    let error = RegionLayoutLoader.load(&layout.encode(), &[asset(7)]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    let error = RegionLayoutLoader.load(&[0; 16], &[]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
}

fn asset(bits: u64) -> AssetId {
    AssetId::from_bits(bits)
}

/// `small_baseline` declaring the spawnable set 0x50 and 0x51.
fn spawning_baseline() -> Baseline {
    small_baseline()
        .with_spawnable(AssetSet::from_iter([asset(0x51), asset(0x50)]))
        .expect("the declaration")
}

/// `spawning_baseline`'s bytes at format 3: the asset set, then the spawnable set, then the
/// schema table and the archetypes as `GOLDEN_BASELINE` has them.
const GOLDEN_SPAWNING_BASELINE: &str = "\
4c 42 41 53 03 00 00 00 02 00 00 00 11 00 00 00\n\
00 00 00 00 22 00 00 00 00 00 00 00 02 00 00 00\n\
50 00 00 00 00 00 00 00 51 00 00 00 00 00 00 00\n\
03 00 00 00 0a 00 00 00 00 00 00 00 01 00 00 00\n\
04 00 00 00 0a 00 00 00 00 00 6e d1 02 00 00 00\n\
01 00 00 00 00 00 02 00 00 00 04 00 02 00 00 00\n\
02 00 00 00 0b 00 00 00 00 00 00 00 03 00 00 00\n\
02 00 00 00 0b 00 00 00 00 00 6e d1 01 00 00 00\n\
01 00 00 00 00 00 02 00 00 00 0c 00 00 00 00 00\n\
00 00 01 00 00 00 00 00 00 00 0c 00 00 00 00 00\n\
6e d1 00 00 00 00 02 00 00 00 02 00 00 00 0a 00\n\
00 00 00 00 00 00 0b 00 00 00 00 00 00 00 02 00\n\
00 00 01 00 00 00 00 00 00 80 02 00 00 00 00 00\n\
00 80 01 01 01 01 02 02 02 02 b1 b1 b2 b2 02 00\n\
00 00 0a 00 00 00 00 00 00 00 0c 00 00 00 00 00\n\
00 00 01 00 00 00 03 00 00 00 00 00 00 80 03 03\n\
03 03 ab 7b 28 10 21 f0 33 27";

/// The spawnable set is disjoint from the asset set whatever the cooker passes, it is part
/// of the content hash, and it round-trips; format 3's golden bytes hold it after the asset
/// set.
#[test]
fn a_baseline_declares_its_spawnable_set() {
    let plain = small_baseline();
    let held = plain.assets().iter().next().expect("the small baseline names an asset");
    let spawnable = AssetSet::from_iter([asset(0x51), held, AssetId::NONE, asset(0x50)]);
    let declared = plain.clone().with_spawnable(spawnable).expect("the declaration");
    let ids: Vec<AssetId> = declared.spawnable().iter().collect();
    assert_eq!(ids, [asset(0x50), asset(0x51)], "what `assets` holds is listed there alone");
    assert_eq!(declared.assets(), plain.assets());
    assert_ne!(declared.content_hash(), plain.content_hash());
    assert_eq!(declared, spawning_baseline());
    assert_eq!(Baseline::decode(&declared.encode()).expect("the round trip"), declared);

    let bytes = declared.encode();
    assert_eq!(hex(&bytes), GOLDEN_SPAWNING_BASELINE);
    assert_eq!(xxh64(&bytes[..bytes.len() - 8], 0), declared.content_hash());
    assert_eq!(declared.content_hash(), 0x2733_f021_1028_7bab);
    let decoded = Baseline::decode(&unhex(GOLDEN_SPAWNING_BASELINE)).expect("the golden bytes");
    assert_eq!(decoded, declared);
    // The two sets are the only difference from the plain golden: its bytes with the
    // spawnable part inserted after the asset set, and resealed.
    let mut plain_bytes = unhex(GOLDEN_BASELINE);
    plain_bytes.truncate(plain_bytes.len() - 8);
    let sets_end = 8 + 4 + 2 * 8;
    let mut expected = plain_bytes[..sets_end].to_vec();
    expected.extend(words(&[2]));
    expected.extend(quads(&[0x50, 0x51]));
    expected.extend_from_slice(&plain_bytes[sets_end + 4..]);
    reseal(&mut expected);
    assert_eq!(bytes, expected);

    let cleared = declared.with_spawnable(AssetSet::new()).expect("no spawnable set");
    assert_eq!(cleared.content_hash(), plain.content_hash());
    assert_eq!(cleared, plain);
}

/// Format 2, the format before the spawnable set, is refused now that the baseline's format
/// is 3, as format 1 is; an overlay of format 2 still decodes. The format-2 bytes are the
/// format-3 ones but for the version and the empty spawnable set's count.
#[test]
fn a_format_2_baseline_is_refused_and_a_format_2_overlay_is_read() {
    assert_eq!(BASELINE_FORMAT_VERSION, 3);
    let error = Baseline::decode(&unhex(FORMAT_2_BASELINE)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::VersionMismatch, "{error}");
    assert_eq!(Overlay::decode(&unhex(GOLDEN_OVERLAY)).expect("format 2"), small_overlay());

    let format_2 = unhex(FORMAT_2_BASELINE);
    let format_3 = unhex(GOLDEN_BASELINE);
    let sets_end = 8 + 4 + 2 * 8;
    assert_eq!(format_2[..4], format_3[..4]);
    assert_eq!((format_2[4], format_3[4]), (2, 3));
    assert_eq!(format_2[5..sets_end], format_3[5..sets_end]);
    assert_eq!(format_3[sets_end..sets_end + 4], [0; 4], "an empty spawnable set");
    assert_eq!(format_2[sets_end..format_2.len() - 8], format_3[sets_end + 4..format_3.len() - 8]);
}
