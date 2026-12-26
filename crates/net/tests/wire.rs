//! The wire's values against its bytes: every type round-trips, drawn and at each field's
//! bounds, one value has one encoding, and both sides refuse what
//! `lactose_net_host::wire` does not allow. A mutation the text's prose names is a test
//! here; the mutations nobody thought of are `hostile.rs`'s.

use std::sync::Arc;

use lactose_asset_api::{AssetFailure, AssetId, AssetVersion, VersionTable};
use lactose_bundle::ComponentData;
use lactose_core::{
    ComponentKey, ErrorKind, NetId, PlayerId, PredictionKey, Result, StableKey, Tick,
};
use lactose_ecs::{RegionId, RegionMode};
use lactose_input::{Actions, Axis2, Pitch, PlayerInput, REDUNDANT_SAMPLES, Yaw};
use lactose_net::transport::{UdpPacket, UdpRefusal};
use lactose_net::wire::{
    ClientMessage, Fragment, FromClient, FromServer, FullFrame, InputDatagram, PhaseForm, Receipt,
    ReceiptEntry, ServerMessage, StateDatagram, TransformForm, WireComponent, WireForm, WireRow,
    WireSchema, WireSpawn, WireValue, encode_end, encode_fragment, encode_input, encode_receipt,
    encode_relevance, parse_from_client,
};
use lactose_net_api::{OverlayPayload, RegionChange, RegionRelevance, Tombstone, TombstoneCause};
use lactose_net_host::handshake::{BoundaryBuildId, CookedDataHash, ProtocolHash};
use lactose_net_host::message::{
    ClientReady, EndReason, JoinAccepted, MessageSequence, ResyncReason, ResyncRequest,
};
use lactose_net_host::packet::{AckField, EntityHandle, PacketSequence, TickHeader};
use lactose_net_host::transport::MAX_DATAGRAM_BYTES;
use lactose_net_host::wire::{
    DATAGRAM_END, DATAGRAM_FRAGMENT, FRAGMENT_PAYLOAD_BYTES, MAX_ENTITIES_PER_CLIENT,
    MAX_FRAGMENTS_PER_MESSAGE, STATE_FIXED_BYTES_MAX, SUBSTITUTED_WINDOW_TICKS,
};
use lactose_net_host::{Handshake, QuantisedPosition, QuantisedRotation};
use lactose_reflect::Reflect;
use lactose_sim::{AssetFailureEvent, TimeScale};

use crate::common::{
    Awake, BODY_REST, Body, Clip, Draws, Grounded, Marked, Purse, Stunned, form, phase_form,
    reader, registry, schema, transform_form,
};

const ROUNDS: u64 = if cfg!(miri) { 3 } else { 2_000 };

/// `encode` onto bytes that are there already, which it leaves as they were.
fn encoded(encode: impl Fn(&mut Vec<u8>) -> Result<()>) -> Vec<u8> {
    let mut out = vec![0xee; 3];
    encode(&mut out).expect("a valid value");
    assert_eq!(out[..3], [0xee; 3]);
    out.split_off(3)
}

/// `encode` refuses its value, and leaves the bytes that were there as they were.
fn refused(encode: impl Fn(&mut Vec<u8>) -> Result<()>) {
    let mut out = vec![0xee; 3];
    let error = encode(&mut out).expect_err("no value of the wire");
    assert_eq!((error.kind(), out), (ErrorKind::InvalidData, vec![0xee; 3]));
}

/// `parse` takes `bytes` and refuses every shorter prefix of them and one byte more.
fn whole_alone(bytes: &[u8], parse: impl Fn(&[u8]) -> Result<()>) {
    let refuses = |bytes: &[u8]| {
        parse(bytes).err().is_some_and(|error| error.kind() == ErrorKind::InvalidData)
    };
    assert!(!refuses(bytes));
    for len in 0..bytes.len() {
        assert!(refuses(&bytes[..len]), "{len} of {} bytes", bytes.len());
    }
    assert!(refuses(&[bytes, &[0]].concat()), "a byte after the last field");
}

fn state_round_trips(schema: &WireSchema, state: &StateDatagram) -> Vec<u8> {
    let bytes = encoded(|out| schema.encode_state(state, out));
    assert_eq!(schema.state_len(state).expect("the same rules"), bytes.len());
    match schema.parse_from_server(&bytes).expect("what an encoder writes") {
        FromServer::State(parsed) => assert_eq!(&parsed, state),
        other => panic!("{other:?}"),
    }
    assert_eq!(reader::from_server(&bytes), Some(FromServer::State(state.clone())));
    bytes
}

fn message_round_trips(schema: &WireSchema, message: &ServerMessage) -> Vec<u8> {
    let bytes = encoded(|out| schema.encode_message(message, out));
    assert_eq!(&schema.parse_message(&bytes).expect("what an encoder writes"), message);
    assert_eq!(reader::server_message(&bytes).as_ref(), Some(message));
    bytes
}

// ---- Round trips ----

#[test]
fn a_drawn_state_datagram_round_trips() {
    let (schema, mut draws) = (schema(), Draws::new(1));
    for _ in 0..ROUNDS {
        state_round_trips(&schema, &draws.state(2));
    }
}

#[test]
fn a_drawn_message_round_trips_both_ways() {
    let (schema, mut draws) = (schema(), Draws::new(2));
    for round in 0..ROUNDS as usize {
        message_round_trips(&schema, &draws.server_message(round % Draws::SERVER_MESSAGES));
        let message = draws.client_message(round % Draws::CLIENT_MESSAGES);
        let mut bytes = Vec::new();
        message.encode(&mut bytes);
        assert!(bytes.len() <= FRAGMENT_PAYLOAD_BYTES, "a client's message is one fragment");
        assert_eq!(ClientMessage::parse(&bytes).expect("what an encoder writes"), message);
        whole_alone(&bytes, |bytes| ClientMessage::parse(bytes).map(|_| ()));
    }
}

#[test]
fn a_drawn_input_receipt_and_fragment_round_trip() {
    let (schema, mut draws) = (schema(), Draws::new(3));
    for _ in 0..ROUNDS {
        let input = draws.input();
        let bytes = encoded(|out| encode_input(&input, out));
        assert_eq!(parse_from_client(&bytes).expect("input"), FromClient::Input(input));

        let receipt = draws.receipt(300);
        let bytes = encoded(|out| encode_receipt(&receipt, out));
        assert_eq!(parse_from_client(&bytes).expect("a receipt"), FromClient::Receipt(receipt));
        let receipt = draws.receipt(1);
        let bytes = encoded(|out| encode_receipt(&receipt, out));
        assert_eq!(
            schema.parse_from_server(&bytes).expect("a receipt"),
            FromServer::Receipt(receipt)
        );

        let count = 1 + draws.below(MAX_FRAGMENTS_PER_MESSAGE);
        let index = draws.below(count);
        let last = index + 1 == count;
        let len =
            if last { 1 + draws.below(FRAGMENT_PAYLOAD_BYTES) } else { FRAGMENT_PAYLOAD_BYTES };
        let piece = draws.bytes(len);
        let message = MessageSequence(draws.word() as u16);
        let fragment =
            Fragment { message, index: index as u16, count: count as u16, piece: &piece };
        let bytes = encoded(|out| encode_fragment(&fragment, out));
        assert_eq!(
            schema.parse_from_server(&bytes).expect("a fragment"),
            FromServer::Fragment(fragment)
        );
        let whole = Fragment { index: 0, count: 1, ..fragment };
        let bytes = encoded(|out| encode_fragment(&whole, out));
        assert_eq!(parse_from_client(&bytes).expect("a message"), FromClient::Fragment(whole));
    }
}

/// Every field at its least and at its greatest, in one datagram each.
#[test]
fn a_state_datagram_round_trips_at_its_fields_bounds() {
    let schema = schema();
    let least = empty_state();
    assert_eq!(state_round_trips(&schema, &least).len(), 1 + 7 + 1 + 4 + 1 + 1 + 4);

    let handle = EntityHandle { index: u16::MAX, generation: u16::MAX };
    let net = NetId::from_bits(u64::MAX).expect("not zero");
    let origin =
        PredictionKey { player: PlayerId(u32::MAX), input_tick: Tick(u32::MAX), ordinal: u32::MAX };
    let region = RegionId(u64::MAX);
    let tombstone = Tombstone { region, tick: Tick(u32::MAX), cause: TombstoneCause::Left };
    let quantised = |rest: Vec<u8>| WireComponent {
        component: Body::KEY,
        value: WireValue::Quantised {
            position: QuantisedPosition { x: i32::MIN, y: i32::MAX, z: -1 },
            rotation: QuantisedRotation { x: i16::MIN, y: i16::MAX, z: -1, w: 0 },
            rest,
        },
    };
    let mut greatest = StateDatagram {
        header: TickHeader {
            sequence: PacketSequence(u16::MAX),
            tick: Tick(u32::MAX),
            ack: Some(AckField { latest: PacketSequence(u16::MAX), bits: u32::MAX }),
        },
        epoch: u8::MAX,
        applied_input: Tick(u32::MAX),
        margin: i8::MIN,
        held: u8::MAX,
        substituted: (u32::MAX - 31..=u32::MAX).map(Tick).collect(),
        spawns: Vec::new(),
        moves: vec![(handle, region)],
        removals: vec![(handle, Marked::KEY)],
        rows: vec![WireRow { handle, component: quantised(vec![0; 24]), tick: Tick(u32::MAX) }],
        tombstones: vec![(handle, tombstone)],
        key_tombstones: vec![(StableKey::Net(net), tombstone), (origin.into(), tombstone)],
        statements: vec![(handle, sorted([Grounded::KEY, Stunned::KEY]))],
    };
    assert_eq!(greatest.substituted.len(), SUBSTITUTED_WINDOW_TICKS);
    state_round_trips(&schema, &greatest);
    let spawn = WireSpawn {
        handle,
        net,
        origin: Some(origin),
        region,
        claimed: false,
        components: vec![quantised(vec![0; 24])],
    };
    greatest.spawns = vec![spawn];
    greatest.margin = i8::MAX;
    state_round_trips(&schema, &greatest);

    // The fixed fields are as long as the text says, and a datagram holds what it says.
    let sections = StateDatagram {
        spawns: Vec::new(),
        moves: Vec::new(),
        removals: Vec::new(),
        rows: Vec::new(),
        tombstones: Vec::new(),
        key_tombstones: Vec::new(),
        statements: Vec::new(),
        ..greatest
    };
    assert_eq!(state_round_trips(&schema, &sections).len(), STATE_FIXED_BYTES_MAX);
    let fits = (MAX_DATAGRAM_BYTES - STATE_FIXED_BYTES_MAX - 3) / 12;
    let moves = |count: usize| StateDatagram {
        moves: (0..count as u16)
            .map(|index| (EntityHandle { index, generation: 1 }, region))
            .collect(),
        ..sections.clone()
    };
    state_round_trips(&schema, &moves(fits));
    assert!(schema.state_len(&moves(fits + 1)).is_err());
    refused(|out| schema.encode_state(&moves(fits + 1), out));
}

/// The least size of each entry is the size of a least entry: a bound a byte too high
/// would refuse a valid datagram, and one too low allocates for what cannot be there.
#[test]
fn an_entry_of_each_section_is_as_long_as_the_text_says_at_least() {
    let schema = schema();
    let least = state_round_trips(&schema, &empty_state()).len() + 3;
    let handle = EntityHandle { index: 0, generation: 1 };
    let (region, tick) = (RegionId(0), Tick(0));
    let tombstone = Tombstone { region, tick, cause: TombstoneCause::Destroyed };
    let marked = WireComponent { component: Marked::KEY, value: WireValue::Exact(Vec::new()) };
    let net = NetId::from_bits(1).expect("not zero");
    let spawn =
        WireSpawn { handle, net, origin: None, region, claimed: false, components: Vec::new() };
    let row = WireRow { handle, component: marked, tick };
    let cases: [(usize, StateDatagram); 7] = [
        (22, StateDatagram { spawns: vec![spawn], ..empty_state() }),
        (12, StateDatagram { moves: vec![(handle, region)], ..empty_state() }),
        (12, StateDatagram { removals: vec![(handle, Marked::KEY)], ..empty_state() }),
        (17, StateDatagram { rows: vec![row], ..empty_state() }),
        (17, StateDatagram { tombstones: vec![(handle, tombstone)], ..empty_state() }),
        (22, StateDatagram { key_tombstones: vec![(net.into(), tombstone)], ..empty_state() }),
        (5, StateDatagram { statements: vec![(handle, Vec::new())], ..empty_state() }),
    ];
    for (tag, (len, state)) in (1..).zip(cases) {
        let bytes = state_round_trips(&schema, &state);
        assert_eq!((bytes.len() - least, bytes[least - 3]), (len, tag));
        whole_but_for_sections(&schema, &bytes, least - 3);
    }
}

/// A state datagram has no length of its own, so a prefix that ends where a section would
/// begin is one with fewer sections; every other is refused.
fn whole_but_for_sections(schema: &WireSchema, bytes: &[u8], fixed: usize) {
    for len in 0..bytes.len() {
        assert_eq!(schema.parse_from_server(&bytes[..len]).is_ok(), len == fixed, "{len}");
    }
}

#[test]
fn every_message_round_trips_at_its_fields_bounds() {
    let schema = schema();
    let mut draws = Draws::new(4);
    for which in 0..Draws::SERVER_MESSAGES {
        let bytes = message_round_trips(&schema, &draws.server_message(which));
        whole_alone(&bytes, |bytes| schema.parse_message(bytes).map(|_| ()));
    }
    let frame = |spawns: usize| FullFrame {
        tick: Tick(u32::MAX),
        epoch: u8::MAX,
        time_scale: TimeScale { thousandths: u32::MAX },
        applied_input: Tick(0),
        regions: Vec::new(),
        spawns: (0..spawns)
            .map(|at| WireSpawn {
                handle: EntityHandle { index: at as u16, generation: 1 },
                net: NetId::from_bits(1 + at as u64).expect("not zero"),
                origin: None,
                region: RegionId(1),
                claimed: false,
                components: Vec::new(),
            })
            .collect(),
        statements: Vec::new(),
    };
    message_round_trips(&schema, &ServerMessage::Full(frame(0)));
    // Miri takes minutes over four thousand entities.
    if cfg!(miri) {
        return;
    }
    let mut bytes =
        message_round_trips(&schema, &ServerMessage::Full(frame(MAX_ENTITIES_PER_CLIENT)));
    let over = ServerMessage::Full(frame(MAX_ENTITIES_PER_CLIENT + 1));
    refused(|out| schema.encode_message(&over, out));
    // One entity more than the cap, in bytes: the count, one more entry, no statement.
    let count = 1 + 4 + 1 + 4 + 4 + 2;
    bytes[count..count + 2].copy_from_slice(&(MAX_ENTITIES_PER_CLIENT as u16 + 1).to_le_bytes());
    let mut entry = bytes[count + 2..count + 2 + 22].to_vec();
    entry[..4].copy_from_slice(&[0xff, 0xff, 1, 0]);
    entry[4..12].fill(0xff);
    let end = bytes.len() - 2;
    bytes.splice(end..end, entry);
    assert!(schema.parse_message(&bytes).is_err());
}

/// A state datagram written by hand from the text, with every section and every field
/// another value, so that no two of one width can change places. What a second build of the
/// wire is held to.
#[test]
fn a_state_datagram_is_the_texts_bytes() {
    let schema = schema();
    let handle = |index, generation| EntityHandle { index, generation };
    let net = |bits| NetId::from_bits(bits).expect("not zero");
    let origin = |player, tick, ordinal| PredictionKey {
        player: PlayerId(player),
        input_tick: Tick(tick),
        ordinal,
    };
    let tombstone =
        |region, tick, cause| Tombstone { region: RegionId(region), tick: Tick(tick), cause };
    // An exact `Body`, and what a quantised one carries beside its transform. Each is a value
    // of it: a bool behind the first four bytes, then padding of zero, as at the end.
    let mut body: Vec<u8> = (1..=size_of::<Body>() as u8).collect();
    let mut rest: Vec<u8> = (0xc1..).take(BODY_REST).collect();
    for bytes in [&mut body, &mut rest] {
        let tail = bytes.len() - 4;
        bytes[4..8].copy_from_slice(&[1, 0, 0, 0]);
        bytes[tail..].fill(0);
    }
    let position = QuantisedPosition { x: 0x7473_7271, y: -2, z: 0x7c7b_7a79 };
    let rotation = QuantisedRotation { x: 0x0281, y: -3, z: 0x0685, w: 0x0887 };
    let moving = WireValue::Quantised { position, rotation, rest: rest.clone() };
    let clip = [0xb1, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8];
    let state = StateDatagram {
        header: TickHeader {
            sequence: PacketSequence(0x0201),
            tick: Tick(0x0605_0403),
            ack: Some(AckField { latest: PacketSequence(0x0807), bits: 0x0c0b_0a09 }),
        },
        epoch: 0x0d,
        applied_input: Tick(0x1110_0f0e),
        margin: -2,
        held: 0x13,
        substituted: vec![Tick(0x0605_03e4), Tick(0x0605_03f9), Tick(0x0605_0403)],
        spawns: vec![
            WireSpawn {
                handle: handle(0x0021, 0x0322),
                net: net(0x2827_2625_2423_2221),
                origin: None,
                region: RegionId(0x3837_3635_3433_3231),
                claimed: true,
                components: vec![exact(Marked::KEY, &[]), exact(Body::KEY, &body)],
            },
            WireSpawn {
                handle: handle(0x0122, 0x0423),
                net: net(0x4847_4645_4443_4241),
                origin: Some(origin(0x5453_5251, 0x5857_5655, 0x5c5b_5a59)),
                region: RegionId(0x6867_6665_6463_6261),
                claimed: false,
                components: vec![WireComponent { component: Body::KEY, value: moving }],
            },
        ],
        moves: vec![(handle(0x0223, 0x0524), RegionId(0x9897_9695_9493_9291))],
        removals: vec![(handle(0x0324, 0x0625), Clip::KEY)],
        rows: vec![
            WireRow {
                handle: handle(0x0425, 0x0726),
                component: exact(Awake::KEY, &[1]),
                tick: Tick(0xa4a3_a2a1),
            },
            WireRow {
                handle: handle(0x0526, 0x0827),
                component: exact(Clip::KEY, &clip),
                tick: Tick(0xa8a7_a6a5),
            },
        ],
        tombstones: vec![
            (handle(0x0627, 0x0928), tombstone(0x18, 0x19, TombstoneCause::Destroyed)),
            (handle(0x0728, 0x0a29), tombstone(0x1a, 0x1b, TombstoneCause::Left)),
        ],
        key_tombstones: vec![
            (net(0x1c).into(), tombstone(0x1d, 0x1e, TombstoneCause::Left)),
            (origin(0x1f, 0x2a, 0x2b).into(), tombstone(0x2c, 0x2d, TombstoneCause::Destroyed)),
        ],
        statements: vec![(handle(0x0829, 0x0b2a), vec![Grounded::KEY, Stunned::KEY])],
    };
    let key = |key: ComponentKey| key.0.to_le_bytes();
    let word = |byte: u8| [byte, 0, 0, 0, 0, 0, 0, 0];
    #[rustfmt::skip]
    let stated = joined(&[
        &[0x10], &[1, 2], &[3, 4, 5, 6], // The kind; the sequence; the tick.
        &[1], &[7, 8], &[9, 0x0a, 0x0b, 0x0c], // A field follows; its latest; its bits.
        &[0x0d], &[0x0e, 0x0f, 0x10, 0x11], &[0xfe], &[0x13], // Epoch; applied; margin; held.
        &[0x01, 0x04, 0x00, 0x80], // The ticks 0, 10 and 31 back.
        // Spawns: handle, network ID, region, flags, the origin if they say so, components.
        &[1], &[2, 0],
        &[0x21, 0, 0x22, 3], &[0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28],
        &[0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38], &[0b01], &[2],
        &key(Marked::KEY), &[0],
        &key(Body::KEY), &[0], &body,
        &[0x22, 1, 0x23, 4], &[0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48],
        &[0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68], &[0b10],
        &[0x51, 0x52, 0x53, 0x54], &[0x55, 0x56, 0x57, 0x58], &[0x59, 0x5a, 0x5b, 0x5c],
        &[1], &key(Body::KEY), &[1],
        &[0x71, 0x72, 0x73, 0x74], &[0xfe, 0xff, 0xff, 0xff], &[0x79, 0x7a, 0x7b, 0x7c],
        &[0x81, 2], &[0xfd, 0xff], &[0x85, 6], &[0x87, 8], &rest,
        // Moves: handle, region.
        &[2], &[1, 0],
        &[0x23, 2, 0x24, 5], &[0x91, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98],
        // Removals: handle, component.
        &[3], &[1, 0],
        &[0x24, 3, 0x25, 6], &key(Clip::KEY),
        // Rows: handle, component, form, value, tick.
        &[4], &[2, 0],
        &[0x25, 4, 0x26, 7], &key(Awake::KEY), &[0], &[1], &[0xa1, 0xa2, 0xa3, 0xa4],
        &[0x26, 5, 0x27, 8], &key(Clip::KEY), &[0], &clip, &[0xa5, 0xa6, 0xa7, 0xa8],
        // Tombstones: handle, region, tick, cause.
        &[5], &[2, 0],
        &[0x27, 6, 0x28, 9], &word(0x18), &[0x19, 0, 0, 0], &[1],
        &[0x28, 7, 0x29, 0x0a], &word(0x1a), &[0x1b, 0, 0, 0], &[2],
        // By key: its tag, its form, then the same.
        &[6], &[2, 0],
        &[0], &word(0x1c), &word(0x1d), &[0x1e, 0, 0, 0], &[2],
        &[1], &[0x1f, 0, 0, 0], &[0x2a, 0, 0, 0], &[0x2b, 0, 0, 0],
        &word(0x2c), &[0x2d, 0, 0, 0], &[1],
        // Statements: handle, count, components.
        &[7], &[1, 0],
        &[0x29, 8, 0x2a, 0x0b], &[2], &key(Grounded::KEY), &key(Stunned::KEY),
    ]);
    assert_eq!(state_round_trips(&schema, &state), stated);
}

/// Bytes written a field at a time.
fn joined(fields: &[&[u8]]) -> Vec<u8> {
    fields.concat()
}

/// Input and a fragment by hand from the text, as the state datagram above.
#[test]
fn an_input_datagram_and_a_fragment_are_the_texts_bytes() {
    let sample = |x, y, yaw, pitch, [held, pressed, released]: [u32; 3]| PlayerInput {
        movement: Axis2 { x, y },
        yaw: Yaw(yaw),
        pitch: Pitch(pitch),
        held: Actions(held),
        pressed: Actions(pressed),
        released: Actions(released),
    };
    let input = InputDatagram {
        header: TickHeader { sequence: PacketSequence(0x0201), tick: Tick(0x0605_0403), ack: None },
        samples: vec![
            sample(0x1211, -2, 0x1615, 0x1817, [0x00ff_1e1b, 0x0001_0203, 0x0800_0000]),
            sample(0x2221, 0x2423, 0x2625, -3, [0x2c2b_2a29, 0x2002_0221, 0x1010_1010]),
        ],
    };
    #[rustfmt::skip]
    let stated = joined(&[
        &[0x11], &[1, 2], &[3, 4, 5, 6], &[0], &[2],
        // The newest first: movement x and y, yaw, pitch; held, pressed, released.
        &[0x11, 0x12], &[0xfe, 0xff], &[0x15, 0x16], &[0x17, 0x18],
        &[0x1b, 0x1e, 0xff, 0], &[3, 2, 1, 0], &[0, 0, 0, 8],
        &[0x21, 0x22], &[0x23, 0x24], &[0x25, 0x26], &[0xfd, 0xff],
        &[0x29, 0x2a, 0x2b, 0x2c], &[0x21, 2, 2, 0x20], &[0x10, 0x10, 0x10, 0x10],
    ]);
    assert_eq!(encoded(|out| encode_input(&input, out)), stated);
    assert_eq!(parse_from_client(&stated).expect("the text's"), FromClient::Input(input));

    // The kind; the message, the index and the count; the piece.
    let stated = [0x12, 1, 2, 3, 2, 4, 2, 0xaa, 0xbb, 0xcc];
    let (message, piece) = (MessageSequence(0x0201), &stated[7..]);
    let fragment = Fragment { message, index: 0x0203, count: 0x0204, piece };
    assert_eq!(encoded(|out| encode_fragment(&fragment, out)), stated);
    let schema = schema();
    let parsed = schema.parse_from_server(&stated).expect("the text's");
    assert_eq!(parsed, FromServer::Fragment(fragment));
}

/// Each message to a client by hand from the text, with each way a tag of one can go.
#[test]
fn every_message_of_a_server_is_the_texts_bytes() {
    let schema = schema();
    let is = |message: ServerMessage, stated: &[&[u8]]| {
        assert_eq!(message_round_trips(&schema, &message), joined(stated), "{message:?}");
    };
    let word = |byte: u8| [byte, 0, 0, 0, 0, 0, 0, 0];
    let (player, tick) = (PlayerId(0x0403_0201), Tick(0x0807_0605));
    let net = NetId::from_bits(0x1817_1615_1413_1211).expect("not zero");
    let net_bytes = [0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18];
    let origin = PredictionKey { player: PlayerId(9), input_tick: Tick(10), ordinal: 11 };
    let origin_bytes = [9, 0, 0, 0, 10, 0, 0, 0, 11, 0, 0, 0];
    is(
        ServerMessage::Accepted(JoinAccepted { player, tick, entity: net.into() }),
        &[&[1], &[1, 2, 3, 4], &[5, 6, 7, 8], &[0], &net_bytes],
    );
    is(
        ServerMessage::Accepted(JoinAccepted { player, tick, entity: origin.into() }),
        &[&[1], &[1, 2, 3, 4], &[5, 6, 7, 8], &[1], &origin_bytes],
    );

    let (stamp, stamp_bytes) = (Tick(0x2423_2221), [0x21, 0x22, 0x23, 0x24]);
    let region = RegionId(0x3837_3635_3433_3231);
    let region_bytes = [0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38];
    let overlay = Draws::new(22).overlay();
    let document = overlay.encode();
    let resource =
        |key, bytes: &[u8]| ComponentData { component: ComponentKey(key), bytes: bytes.to_vec() };
    let version =
        |id, version| (AssetId::from_bits(id), AssetVersion::from_bits(version).expect("not zero"));
    let table: VersionTable = [version(0x41, 0x42), version(0x43, 0x44)].into_iter().collect();
    let table_bytes = joined(&[&[2, 0, 0, 0], &word(0x41), &word(0x42), &word(0x43), &word(0x44)]);
    let relevant = RegionRelevance {
        region,
        stamp,
        mode: RegionMode::Frozen,
        seed: 0x45,
        baseline_hash: 0x46,
        overlay: OverlayPayload::Full(Arc::new(overlay)),
        resources: vec![resource(0x47, &[0x48, 0x49, 0x4a]), resource(0x4b, &[])],
        transient_resources: vec![ComponentKey(0x4c), ComponentKey(0x4d)],
        assets: Some(table.clone()),
    };
    #[rustfmt::skip]
    let relevant_bytes = joined(&[
        &word(0x45), &word(0x46), &[1], // Seed; hash; mode.
        &[1], &(document.len() as u32).to_le_bytes(), &document,
        // The resources, the transient ones, the table.
        &[2, 0], &word(0x47), &[3, 0], &[0x48, 0x49, 0x4a], &word(0x4b), &[0, 0],
        &[2, 0], &word(0x4c), &word(0x4d),
        &[1], &table_bytes,
    ]);
    let cooked = RegionRelevance {
        region: RegionId(0x51),
        stamp,
        mode: RegionMode::Simulated,
        seed: 0x52,
        baseline_hash: 0x53,
        overlay: OverlayPayload::Cooked,
        resources: Vec::new(),
        transient_resources: Vec::new(),
        assets: None,
    };
    let cooked_bytes = joined(&[&word(0x52), &word(0x53), &[0], &[0], &[0, 0], &[0, 0], &[0]]);

    let frame = FullFrame {
        tick: stamp,
        epoch: 0x61,
        time_scale: TimeScale { thousandths: 0x6564_6362 },
        applied_input: Tick(0x6968_6766),
        regions: vec![Arc::new(cooked), Arc::new(relevant.clone())],
        spawns: vec![WireSpawn {
            handle: EntityHandle { index: 0x71, generation: 0x72 },
            net,
            origin: Some(origin),
            region: RegionId(0x73),
            claimed: true,
            components: vec![exact(Awake::KEY, &[1])],
        }],
        statements: vec![(EntityHandle { index: 0x74, generation: 0x75 }, vec![Stunned::KEY])],
    };
    #[rustfmt::skip]
    let stated: [&[u8]; 26] = [
        // Tick, epoch, time scale, applied input.
        &[2], &stamp_bytes, &[0x61], &[0x62, 0x63, 0x64, 0x65], &[0x66, 0x67, 0x68, 0x69],
        &[2, 0], &word(0x51), &cooked_bytes, &region_bytes, &relevant_bytes,
        &[1, 0], &[0x71, 0], &[0x72, 0], &net_bytes, &word(0x73), &[0b11], &origin_bytes,
        &[1], &Awake::KEY.0.to_le_bytes(), &[0], &[1],
        &[1, 0], &[0x74, 0], &[0x75, 0], &[1], &Stunned::KEY.0.to_le_bytes(),
    ];
    is(ServerMessage::Full(frame), &stated);

    let changes = [
        (RegionChange::Relevant(relevant), joined(&[&[1], &relevant_bytes])),
        (RegionChange::Irrelevant, vec![2]),
        (RegionChange::Assets(table), joined(&[&[3], &table_bytes])),
        (RegionChange::Mode(RegionMode::Simulated), vec![4, 0]),
        (RegionChange::Mode(RegionMode::Frozen), vec![4, 1]),
    ];
    for (change, stated) in changes {
        let message = ServerMessage::Region { stamp, region, change };
        is(message, &[&[3], &stamp_bytes, &region_bytes, &stated]);
    }

    // The asset's ID, its version or zero, and the code of the error's kind.
    let failure = |version, kind| AssetFailureEvent {
        tick,
        failure: AssetFailure { id: AssetId::from_bits(0x81), version, kind },
    };
    is(
        ServerMessage::Failure(failure(AssetVersion::from_bits(0x82), ErrorKind::InvalidData)),
        &[&[4], &[5, 6, 7, 8], &word(0x81), &word(0x82), &[2]],
    );
    is(
        ServerMessage::Failure(failure(None, ErrorKind::NotFound)),
        &[&[4], &[5, 6, 7, 8], &word(0x81), &word(0), &[1]],
    );
    let scale = TimeScale { thousandths: 0x0403_0201 };
    is(ServerMessage::TimeScale { from: tick, scale }, &[&[5], &[5, 6, 7, 8], &[1, 2, 3, 4]]);
}

/// And each message to a server.
#[test]
fn every_message_of_a_client_is_the_texts_bytes() {
    let region = RegionId(0x3837_3635_3433_3231);
    let tick = Tick(0x2423_2221);
    let failure = AssetFailure {
        id: AssetId::from_bits(0x81),
        version: AssetVersion::from_bits(0x82),
        kind: ErrorKind::InvalidData,
    };
    let failed = AssetFailureEvent { tick: Tick(0x0807_0605), failure };
    let ask = |reason| ClientMessage::Resync(ResyncRequest { tick, reason });
    #[rustfmt::skip]
    let cases: [(ClientMessage, &[u8]); 4] = [
        (ClientMessage::Ready(ClientReady { region, tick }), &[
            0x21, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x21, 0x22, 0x23, 0x24,
        ]),
        (ask(ResyncReason::AssetFailure(failed)), &[
            0x22, 0x21, 0x22, 0x23, 0x24, 1, 5, 6, 7, 8,
            0x81, 0, 0, 0, 0, 0, 0, 0, 0x82, 0, 0, 0, 0, 0, 0, 0, 2,
        ]),
        (ask(ResyncReason::BehindCatchUp), &[0x22, 0x21, 0x22, 0x23, 0x24, 2]),
        (ask(ResyncReason::Divergence { region }), &[
            0x22, 0x21, 0x22, 0x23, 0x24, 3, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38,
        ]),
    ];
    for (message, stated) in cases {
        let mut bytes = Vec::new();
        message.encode(&mut bytes);
        assert_eq!(bytes, stated, "{message:?}");
        assert_eq!(ClientMessage::parse(stated).expect("the text's"), message);
        assert_eq!(reader::client_message(stated), Some(message));
    }
}

#[test]
fn a_receipts_example_and_an_end_are_the_texts_bytes() {
    let entry =
        |message, count, held| ReceiptEntry { message: MessageSequence(message), count, held };
    let partial = vec![entry(7, 5, vec![0x0b]), entry(9, 1, vec![0x01])];
    let receipt = Receipt { next: MessageSequence(7), partial };
    let stated = [0x13, 7, 0, 2, 7, 0, 5, 0, 0x0b, 9, 0, 1, 0, 1];
    assert_eq!(encoded(|out| encode_receipt(&receipt, out)), stated);
    whole_alone(&stated, |bytes| parse_from_client(bytes).map(|_| ()));

    let schema = schema();
    let reasons =
        [EndReason::Left, EndReason::SeatTaken, EndReason::JoinEnded, EndReason::Protocol];
    for (byte, reason) in (1..).zip(reasons) {
        let mut bytes = Vec::new();
        encode_end(reason, &mut bytes);
        assert_eq!(bytes, [DATAGRAM_END, byte]);
        assert_eq!(parse_from_client(&bytes).expect("an end"), FromClient::End(reason));
        assert_eq!(schema.parse_from_server(&bytes).expect("an end"), FromServer::End(reason));
        whole_alone(&bytes, |bytes| parse_from_client(bytes).map(|_| ()));
    }
    for reason in [0, 5, 0xff] {
        assert!(parse_from_client(&[DATAGRAM_END, reason]).is_err());
    }
}

/// And each datagram of the engine's own transport, whose parser no second reader is beside.
#[test]
fn every_datagram_of_the_transport_is_the_texts_bytes() {
    let (nonce, nonce_bytes) =
        (0x1817_1615_1413_1211, [0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18]);
    let (token, token_bytes) =
        (0x2827_2625_2423_2221, [0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28]);
    let cookie: [u8; 32] = std::array::from_fn(|at| 0x40 + at as u8);
    let handshake = Handshake {
        protocol: ProtocolHash(0x31),
        build: BoundaryBuildId(0x32),
        cooked: CookedDataHash(0x33),
    };
    let word = |byte: u8| [byte, 0, 0, 0, 0, 0, 0, 0];
    let handshake_bytes = joined(&[&word(0x31), &word(0x32), &word(0x33)]);
    let credential = [0x71, 0x72, 0x73];
    let refuse = |refusal| UdpPacket::Refuse { nonce, refusal };
    let cases: [(UdpPacket<'_>, &[&[u8]]); 9] = [
        (UdpPacket::Hello { nonce }, &[&[1], &nonce_bytes, &[0; 39]]),
        (UdpPacket::Cookie { nonce, cookie: &cookie }, &[&[2], &nonce_bytes, &cookie]),
        (
            UdpPacket::Connect { nonce, cookie: &cookie, handshake, credential: &credential },
            &[&[3], &nonce_bytes, &cookie, &handshake_bytes, &[3], &credential],
        ),
        (UdpPacket::Accept { nonce, token }, &[&[4], &nonce_bytes, &token_bytes]),
        (refuse(UdpRefusal::Mismatch(handshake)), &[&[5], &nonce_bytes, &[1], &handshake_bytes]),
        (refuse(UdpRefusal::Full), &[&[5], &nonce_bytes, &[2]]),
        (refuse(UdpRefusal::AddressFull), &[&[5], &nonce_bytes, &[3]]),
        (UdpPacket::Data { token, payload: &credential }, &[&[6], &token_bytes, &credential]),
        (UdpPacket::Close { token }, &[&[7], &token_bytes]),
    ];
    for (packet, stated) in cases {
        let stated = joined(stated);
        assert_eq!(encoded(|out| packet.encode(out)), stated, "{packet:?}");
        assert!(UdpPacket::parse(&stated).expect("the text's") == packet, "{packet:?}");
    }
}

/// A packer encodes a document once: what it wrote is what the message holds.
#[test]
fn a_relevance_encodes_alone_as_it_does_in_its_message() {
    let (schema, mut draws) = (schema(), Draws::new(5));
    for _ in 0..20 {
        let relevance = draws.relevance(RegionId(9), Tick(3));
        let alone = encoded(|out| encode_relevance(&relevance, out));
        let change = RegionChange::Relevant(relevance);
        let message = ServerMessage::Region { stamp: Tick(3), region: RegionId(9), change };
        let bytes = message_round_trips(&schema, &message);
        assert_eq!(bytes[1 + 4 + 8 + 1..], alone);
    }
}

/// The substituted ticks are bits counted back from the datagram's own tick, which the wrap
/// of the tick does not touch, and a datagram that ends inside them is no datagram.
#[test]
fn substituted_ticks_are_the_32_bits_back_from_the_datagrams_tick() {
    let schema = schema();
    for tick in [Tick(0), Tick(1), Tick(31), Tick(500), Tick(1 << 31), Tick(u32::MAX)] {
        for bits in [0, 1, 1 << 31, 1 | 1 << 31, 0b1010, 0xffff_0000, u32::MAX] {
            let back = (0..32_u32).rev().filter(|back| bits & 1 << back != 0);
            let state = StateDatagram {
                header: TickHeader { sequence: PacketSequence(0), tick, ack: None },
                substituted: back.map(|back| Tick(tick.0.wrapping_sub(back))).collect(),
                ..empty_state()
            };
            state_round_trips(&schema, &state);
            let mut bytes = Vec::new();
            schema.encode_state(&state, &mut bytes).expect("inside its window");
            let field = bytes.len() - 4;
            assert_eq!(bytes[field..], u32::to_le_bytes(bits), "{tick:?}");
            for len in 0..bytes.len() {
                assert!(schema.parse_from_server(&bytes[..len]).is_err(), "{len}");
            }
        }
    }
}

// ---- What neither side allows ----

fn empty_state() -> StateDatagram {
    StateDatagram {
        header: TickHeader { sequence: PacketSequence(0), tick: Tick(0), ack: None },
        epoch: 0,
        applied_input: Tick(0),
        margin: 0,
        held: 0,
        substituted: Vec::new(),
        spawns: Vec::new(),
        moves: Vec::new(),
        removals: Vec::new(),
        rows: Vec::new(),
        tombstones: Vec::new(),
        key_tombstones: Vec::new(),
        statements: Vec::new(),
    }
}

fn sorted<const N: usize>(mut keys: [ComponentKey; N]) -> Vec<ComponentKey> {
    keys.sort();
    keys.to_vec()
}

/// What makes a valid value one the text does not allow.
type Change<'a, T> = &'a dyn Fn(&mut T);

fn exact(component: ComponentKey, bytes: &[u8]) -> WireComponent {
    WireComponent { component, value: WireValue::Exact(bytes.to_vec()) }
}

/// A change to one valid datagram of two entries a section, which the encoder refuses.
#[test]
fn an_encoder_refuses_every_state_the_text_does_not_allow() {
    let schema = schema();
    let handle = |index| EntityHandle { index, generation: 1 };
    let net = |bits| NetId::from_bits(bits).expect("not zero");
    let origin = PredictionKey { player: PlayerId(1), input_tick: Tick(1), ordinal: 1 };
    let tombstone =
        Tombstone { region: RegionId(1), tick: Tick(1), cause: TombstoneCause::Destroyed };
    let spawn = |index, bits| WireSpawn {
        handle: handle(index),
        net: net(bits),
        origin: None,
        region: RegionId(1),
        claimed: false,
        components: sorted([Awake::KEY, Marked::KEY])
            .into_iter()
            .map(|key| exact(key, if key == Awake::KEY { &[1] } else { &[] }))
            .collect(),
    };
    let row = |index| WireRow {
        handle: handle(index),
        component: exact(Awake::KEY, &[1]),
        tick: Tick(1),
    };
    let valid = StateDatagram {
        header: TickHeader { sequence: PacketSequence(0), tick: Tick(6), ack: None },
        substituted: vec![Tick(5), Tick(6)],
        spawns: vec![spawn(1, 1), spawn(2, 2)],
        moves: vec![(handle(1), RegionId(1)), (handle(2), RegionId(1))],
        removals: sorted([Awake::KEY, Marked::KEY])
            .into_iter()
            .map(|key| (handle(1), key))
            .collect(),
        rows: vec![row(1), row(2)],
        tombstones: vec![(handle(1), tombstone), (handle(2), tombstone)],
        key_tombstones: vec![(net(1).into(), tombstone), (origin.into(), tombstone)],
        statements: vec![(handle(1), sorted([Grounded::KEY, Stunned::KEY])), (handle(2), vec![])],
        ..empty_state()
    };
    state_round_trips(&schema, &valid);
    let changes: &[(&str, Change<StateDatagram>)] = &[
        ("a substituted tick after the datagram's", &|state| state.substituted[1] = Tick(7)),
        ("one half the range after it", &|state| state.substituted[1] = Tick(6 + (1 << 31))),
        ("one 32 before it", &|state| state.substituted[0] = Tick(6_u32.wrapping_sub(32))),
        ("one long before it", &|state| state.substituted[0] = Tick(6_u32.wrapping_sub(300))),
        ("a substituted tick twice", &|state| state.substituted[1] = Tick(5)),
        ("substituted out of order", &|state| state.substituted.reverse()),
        ("spawns out of order", &|state| state.spawns.reverse()),
        ("two spawns of one index", &|state| {
            state.spawns[1].handle = EntityHandle { index: 1, generation: 2 };
        }),
        ("two spawns of one entity", &|state| state.spawns[1].net = net(1)),
        ("two spawns of one origin", &|state| {
            state.spawns.iter_mut().for_each(|spawn| spawn.origin = Some(origin));
        }),
        ("a spawn's components out of order", &|state| state.spawns[0].components.reverse()),
        ("a spawn's component twice", &|state| {
            state.spawns[0].components[1] = state.spawns[0].components[0].clone();
        }),
        ("a spawn's second component that is no value", &|state| {
            let components = &mut state.spawns[1].components;
            let awake = components.iter().position(|component| component.component == Awake::KEY);
            assert_eq!(awake, Some(1));
            components[1] = exact(Awake::KEY, &[2]);
        }),
        ("a claimed spawn with a quantised transform", &|state| {
            state.spawns[1].claimed = true;
            state.spawns[1].components = vec![quantised(Body::KEY, vec![0; BODY_REST])];
        }),
        ("an unclaimed spawn with an exact transform", &|state| {
            state.spawns[1].components = vec![exact(Body::KEY, &[0; size_of::<Body>()])];
        }),
        ("an empty handle", &|state| state.spawns[0].handle = EntityHandle::NONE),
        ("moves out of order", &|state| state.moves.reverse()),
        ("a move of no entity", &|state| state.moves[0].0 = EntityHandle::NONE),
        ("removals out of order", &|state| state.removals.reverse()),
        ("a removal twice", &|state| state.removals[1] = state.removals[0]),
        ("a removal of an unreplicated component", &|state| state.removals[0].1 = Purse::KEY),
        ("rows out of order", &|state| state.rows.reverse()),
        ("a row twice", &|state| state.rows[1].handle = handle(1)),
        ("a row of no entity", &|state| state.rows[0].handle = EntityHandle::NONE),
        ("an unknown component", &|state| {
            state.rows[0].component = exact(ComponentKey(1), &[1]);
        }),
        ("an unreplicated component", &|state| {
            state.rows[0].component = exact(Purse::KEY, &[0; 8]);
        }),
        ("bytes of another length", &|state| {
            state.rows[0].component = exact(Awake::KEY, &[1, 0]);
        }),
        ("bytes that are no value", &|state| {
            state.rows[0].component = exact(Awake::KEY, &[2]);
        }),
        ("bytes that are no value in the second row", &|state| {
            state.rows[1].component = exact(Awake::KEY, &[2]);
        }),
        ("a quantised value of what holds no transform", &|state| {
            state.rows[0].component = quantised(Awake::KEY, vec![1]);
        }),
        ("a quantised value with the rest too short", &|state| {
            state.rows[0].component = quantised(Body::KEY, vec![0; 23]);
        }),
        ("a quantised value with the rest too long", &|state| {
            state.rows[0].component = quantised(Body::KEY, vec![0; 25]);
        }),
        ("a quantised value whose rest is no value", &|state| {
            let mut rest = vec![0; 24];
            rest[4] = 2;
            state.rows[0].component = quantised(Body::KEY, rest);
        }),
        ("one whose rest is no value behind the transform", &|state| {
            // The padding at the end of a `Body`, which is zero in every value of one.
            let mut rest = vec![0; BODY_REST];
            rest[BODY_REST - 1] = 1;
            state.rows[0].component = quantised(Body::KEY, rest);
        }),
        ("tombstones out of order", &|state| state.tombstones.reverse()),
        ("tombstones by key out of order", &|state| state.key_tombstones.reverse()),
        ("a tombstone by key twice", &|state| {
            state.key_tombstones[1] = state.key_tombstones[0];
        }),
        ("a placeholder", &|state| {
            state.key_tombstones[1].0 = StableKey::Placeholder(1);
        }),
        ("statements out of order", &|state| state.statements.reverse()),
        ("a statement's components out of order", &|state| state.statements[0].1.reverse()),
        ("a statement of a replicated component", &|state| {
            state.statements[0].1 = vec![Clip::KEY];
        }),
        ("a statement of a persistent component", &|state| {
            state.statements[0].1 = vec![Purse::KEY];
        }),
    ];
    for (what, change) in changes {
        let mut state = valid.clone();
        change(&mut state);
        assert!(schema.state_len(&state).is_err(), "{what}");
        refused(|out| schema.encode_state(&state, out));
    }
    // The forms the claim asks for are the ones it takes, and a row may have either.
    let mut either = valid.clone();
    either.spawns[0].claimed = true;
    either.spawns[0].components = vec![exact(Body::KEY, &[0; size_of::<Body>()])];
    either.spawns[1].components = vec![quantised(Body::KEY, vec![0; BODY_REST])];
    either.rows[0].component = exact(Body::KEY, &[0; size_of::<Body>()]);
    either.rows[1].component = quantised(Body::KEY, vec![0; BODY_REST]);
    state_round_trips(&schema, &either);
}

fn quantised(component: ComponentKey, rest: Vec<u8>) -> WireComponent {
    let position = QuantisedPosition::ZERO;
    let rotation = QuantisedRotation { x: 0, y: 0, z: 0, w: 1 };
    WireComponent { component, value: WireValue::Quantised { position, rotation, rest } }
}

/// One value, one encoding: whatever single byte of a drawn datagram is changed to
/// whatever value, what parses encodes to the bytes it was parsed from. So a parser
/// accepts nothing the encoder would not write.
#[test]
fn whatever_parses_is_what_the_encoder_writes() {
    let (schema, mut draws) = (schema(), Draws::new(6));
    let (mut accepted, mut refused) = (0, 0);
    let (rounds, step) = if cfg!(miri) { (1, 13) } else { (30, 1) };
    for round in 0..rounds {
        let state = state_round_trips(&schema, &draws.state(2));
        let message = draws.server_message(round % Draws::SERVER_MESSAGES);
        let message = message_round_trips(&schema, &message);
        for at in (0..state.len()).step_by(step) {
            for value in [0, 1, 2, 3, 0x7f, 0x80, 0xff] {
                let mut bytes = state.clone();
                bytes[at] = value;
                match schema.parse_from_server(&bytes) {
                    Ok(FromServer::State(parsed)) => {
                        accepted += 1;
                        assert_eq!(encoded(|out| schema.encode_state(&parsed, out)), bytes);
                    }
                    Ok(_) => {}
                    Err(_) => refused += 1,
                }
            }
        }
        for at in (0..message.len()).step_by(step) {
            for value in [0, 1, 2, 3, 0x7f, 0x80, 0xff] {
                let mut bytes = message.clone();
                bytes[at] = value;
                if let Ok(parsed) = schema.parse_message(&bytes) {
                    accepted += 1;
                    assert_eq!(encoded(|out| schema.encode_message(&parsed, out)), bytes);
                }
            }
        }
    }
    assert!(accepted > 0 && refused > 0, "{accepted} and {refused}");
}

/// A valid datagram's bytes with one part of them changed, each the text names.
#[test]
fn a_parser_refuses_what_only_bytes_can_say() {
    let schema = schema();
    let parses = |bytes: &[u8]| schema.parse_from_server(bytes).is_ok();
    let state = state_round_trips(&schema, &empty_state());
    let with = |tail: &[u8]| [state.as_slice(), tail].concat();
    let a_move = |index: u8| [index, 0, 1, 0, 9, 0, 0, 0, 0, 0, 0, 0];
    let moves =
        |count: u8, entries: &[[u8; 12]]| [&[2, count, 0], entries.concat().as_slice()].concat();

    assert!(parses(&with(&moves(1, &[a_move(1)]))));
    assert!(!parses(&with(&moves(0, &[]))), "a section of no entry");
    assert!(!parses(&with(&moves(2, &[a_move(1)]))), "a count past the bytes");
    assert!(!parses(&with(&[2, 0xff, 0xff])), "the greatest count");
    let twice = [moves(1, &[a_move(1)]), moves(1, &[a_move(2)])].concat();
    assert!(!parses(&with(&twice)), "a section twice");
    let removal = [&[3, 1, 0, 1, 0, 1, 0], Marked::KEY.0.to_le_bytes().as_slice()].concat();
    assert!(parses(&with(&[moves(1, &[a_move(1)]), removal.clone()].concat())));
    assert!(!parses(&with(&[removal, moves(1, &[a_move(1)])].concat())), "sections out of order");
    for tag in [0, 8, 0xff] {
        let mut bytes = moves(1, &[a_move(1)]);
        bytes[0] = tag;
        assert!(!parses(&with(&bytes)), "section {tag}");
    }
    // The header's flag, and a spawn's reserved bits.
    let mut flag = state.clone();
    flag[7] = 2;
    assert!(!parses(&flag));
    let mut spawn = vec![1, 1, 0, 1, 0, 1, 0];
    spawn.extend([5, 0, 0, 0, 0, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert!(parses(&with(&spawn)));
    for bit in 2..8 {
        let mut spawn = spawn.clone();
        spawn[23] = 1 << bit;
        assert!(!parses(&with(&spawn)), "flag {bit}");
    }
    // A component's value is judged by its type, not by its length alone.
    let mut awake = spawn.clone();
    awake[24] = 1;
    awake.extend(Awake::KEY.0.to_le_bytes());
    awake.extend([0, 1]);
    assert!(parses(&with(&awake)));
    *awake.last_mut().expect("the value") = 2;
    assert!(!parses(&with(&awake)), "a value of no bool");
    // The flag that says claimed, against the transform's form.
    for (form, len) in [(0, size_of::<Body>()), (1, 3 * 4 + 4 * 2 + BODY_REST)] {
        for claimed in [0, 1] {
            let mut body = spawn.clone();
            (body[23], body[24]) = (claimed, 1);
            body.extend(Body::KEY.0.to_le_bytes());
            body.push(form);
            body.resize(body.len() + len, 0);
            assert_eq!(parses(&with(&body)), form != claimed, "form {form}, claimed {claimed}");
        }
    }
    spawn[7] = 0;
    assert!(!parses(&with(&spawn)), "a network ID of zero");
    // Longer than a datagram: refused whole, whatever it holds.
    let entries: Vec<_> = (0..99).map(a_move).collect();
    let long = with(&moves(99, &entries));
    assert!(long.len() > MAX_DATAGRAM_BYTES && !parses(&long));
}

#[test]
fn each_end_refuses_what_the_other_is_sent() {
    let (schema, mut draws) = (schema(), Draws::new(7));
    let state = state_round_trips(&schema, &draws.state(2));
    let input = encoded(|out| encode_input(&draws_input(), out));
    assert!(parse_from_client(&state).is_err() && schema.parse_from_server(&input).is_err());
    // A message of two fragments, and a receipt that reports one, go one way each.
    let piece = [7; FRAGMENT_PAYLOAD_BYTES];
    let fragment = Fragment { message: MessageSequence(1), index: 0, count: 2, piece: &piece };
    let bytes = encoded(|out| encode_fragment(&fragment, out));
    assert!(schema.parse_from_server(&bytes).is_ok() && parse_from_client(&bytes).is_err());
    let entry = ReceiptEntry { message: MessageSequence(1), count: 2, held: vec![1] };
    let receipt = Receipt { next: MessageSequence(1), partial: vec![entry] };
    let bytes = encoded(|out| encode_receipt(&receipt, out));
    assert!(parse_from_client(&bytes).is_ok() && schema.parse_from_server(&bytes).is_err());
    for kind in (0..=u8::MAX).filter(|kind| !(0x10..=0x14).contains(kind)) {
        assert!(schema.parse_from_server(&[kind, 1]).is_err());
        assert!(parse_from_client(&[kind, 1]).is_err());
    }
}

fn draws_input() -> InputDatagram {
    Draws::new(8).input()
}

#[test]
fn an_input_datagram_carries_one_to_eight_valid_samples() {
    let mut input = draws_input();
    let sample = input.samples[0];
    for (count, valid) in [(0, false), (1, true), (REDUNDANT_SAMPLES, true)] {
        input.samples = vec![sample; count];
        assert_eq!(encode_input(&input, &mut Vec::new()).is_ok(), valid, "{count}");
    }
    let bytes = encoded(|out| encode_input(&input, out));
    whole_alone(&bytes, |bytes| parse_from_client(bytes).map(|_| ()));
    input.samples.push(sample);
    refused(|out| encode_input(&input, out));
    let count = bytes.len() - 1 - REDUNDANT_SAMPLES * 20;
    let mut none = bytes[..=count].to_vec();
    none[count] = 0;
    assert!(parse_from_client(&none).is_err());
    let mut nine = [bytes.as_slice(), &sample.to_sample_bytes()].concat();
    nine[count] = 9;
    assert!(parse_from_client(&nine).is_err());
    // An edge of an action that is not held.
    let mut forged = sample;
    forged.held = Actions(0);
    forged.pressed = Actions(1);
    input.samples = vec![sample, forged];
    refused(|out| encode_input(&input, out));
    let mut bytes = bytes;
    let last = bytes.len() - 20;
    bytes[last..].copy_from_slice(&forged.to_sample_bytes());
    assert!(parse_from_client(&bytes).is_err());
}

#[test]
fn a_fragment_is_as_long_as_its_place_requires() {
    let piece = [7; FRAGMENT_PAYLOAD_BYTES + 1];
    let schema = schema();
    let full = FRAGMENT_PAYLOAD_BYTES;
    let cap = MAX_FRAGMENTS_PER_MESSAGE as u16;
    let cases = [
        (0, 1, 1, true),
        (0, 1, full, true),
        (0, 2, full, true),
        (1, 2, 1, true),
        (cap - 1, cap, 1, true),
        (0, 1, 0, false),
        (0, 1, full + 1, false),
        (0, 2, full - 1, false),
        (0, 2, 0, false),
        (1, 1, 1, false),
        (0, 0, 1, false),
        (0, cap + 1, full, false),
        (u16::MAX, u16::MAX, 1, false),
        (u16::MAX, 0, 1, false),
    ];
    for (index, count, len, valid) in cases {
        let message = MessageSequence(3);
        let fragment = Fragment { message, index, count, piece: &piece[..len] };
        if valid {
            encoded(|out| encode_fragment(&fragment, out));
        } else {
            refused(|out| encode_fragment(&fragment, out));
        }
        let mut bytes = vec![DATAGRAM_FRAGMENT];
        [3, index, count].iter().for_each(|field: &u16| bytes.extend(field.to_le_bytes()));
        bytes.extend_from_slice(&piece[..len]);
        assert_eq!(schema.parse_from_server(&bytes).is_ok(), valid, "{index} of {count}, {len}");
    }
}

#[test]
fn a_receipt_states_what_a_receiver_may_hold_and_no_more() {
    let entry = |ahead: u16, count: u16, held: Vec<u8>| ReceiptEntry {
        message: MessageSequence(65_530_u16.wrapping_add(ahead)),
        count,
        held,
    };
    let cases = [
        ("nothing", vec![], true),
        (
            "the whole window, over the wrap",
            (0..32).map(|at| entry(at, 9, vec![1, 1])).collect(),
            true,
        ),
        ("one entry past the window", vec![entry(32, 1, vec![1])], false),
        ("one before it", vec![entry(u16::MAX, 1, vec![1])], false),
        ("out of order", vec![entry(2, 1, vec![1]), entry(1, 1, vec![1])], false),
        ("one twice", vec![entry(1, 1, vec![1]), entry(1, 1, vec![1])], false),
        ("no fragment", vec![entry(1, 0, vec![])], false),
        ("too many", vec![entry(1, 1025, vec![1; 129])], false),
        ("a bitmap too short", vec![entry(1, 9, vec![1])], false),
        ("a bitmap too long", vec![entry(1, 8, vec![1, 0])], false),
        ("no bit", vec![entry(1, 9, vec![0, 0])], false),
        ("a bit past the count", vec![entry(1, 9, vec![1, 2])], false),
        ("the last bit of the count", vec![entry(1, 9, vec![0, 1])], true),
        ("eight of eight", vec![entry(1, 8, vec![0xff])], true),
        // 2 MiB at 1,193 bytes a fragment is 1,757 of them.
        (
            "all a receiver holds",
            vec![entry(1, 1024, vec![1; 128]), entry(2, 733, vec![1; 92])],
            true,
        ),
        ("one more", vec![entry(1, 1024, vec![1; 128]), entry(2, 734, vec![1; 92])], false),
    ];
    for (what, partial, valid) in cases {
        let receipt = Receipt { next: MessageSequence(65_530), partial };
        if valid {
            let bytes = encoded(|out| encode_receipt(&receipt, out));
            whole_alone(&bytes, |bytes| parse_from_client(bytes).map(|_| ()));
        } else {
            refused(|out| encode_receipt(&receipt, out));
        }
        let mut bytes = vec![0x13];
        bytes.extend(receipt.next.0.to_le_bytes());
        bytes.push(receipt.partial.len() as u8);
        for entry in &receipt.partial {
            bytes.extend(entry.message.0.to_le_bytes());
            bytes.extend(entry.count.to_le_bytes());
            bytes.extend(&entry.held);
        }
        assert_eq!(parse_from_client(&bytes).is_ok(), valid, "{what}");
    }
}

#[test]
fn an_encoder_refuses_every_message_the_text_does_not_allow() {
    let (schema, mut draws) = (schema(), Draws::new(9));
    let (stamp, region) = (Tick(4), RegionId(5));
    let refuses = |relevance: &lactose_net_api::RegionRelevance| {
        refused(|out| encode_relevance(relevance, out));
        let change = RegionChange::Relevant(relevance.clone());
        refused(|out| {
            schema.encode_message(
                &ServerMessage::Region { stamp, region, change: change.clone() },
                out,
            )
        });
    };
    let mut valid = draws.relevance(region, stamp);
    let resource = |key| ComponentData { component: ComponentKey(key), bytes: vec![] };
    valid.resources = vec![resource(1), resource(2)];
    valid.transient_resources = vec![ComponentKey(1), ComponentKey(2)];
    encoded(|out| encode_relevance(&valid, out));
    let changes: &[&dyn Fn(&mut RegionRelevance)] = &[
        &|relevance| relevance.overlay = OverlayPayload::Digest(1),
        &|relevance| relevance.mode = RegionMode::Replicated,
        &|relevance| relevance.resources.reverse(),
        &|relevance| relevance.resources[1] = resource(1),
        &|relevance| relevance.resources[1].bytes = vec![0; 1 << 16],
        &|relevance| relevance.transient_resources.reverse(),
        &|relevance| relevance.transient_resources[1] = ComponentKey(1),
    ];
    for change in changes {
        let mut relevance = valid.clone();
        change(&mut relevance);
        refuses(&relevance);
    }
    // What a message states once cannot differ.
    for (stamp, region) in [(Tick(9), region), (stamp, RegionId(9))] {
        let change = RegionChange::Relevant(valid.clone());
        let message = ServerMessage::Region { stamp, region, change };
        refused(|out| schema.encode_message(&message, out));
    }
    let change = RegionChange::Mode(RegionMode::Replicated);
    refused(|out| {
        schema.encode_message(&ServerMessage::Region { stamp, region, change: change.clone() }, out)
    });
    let entity = StableKey::Placeholder(3);
    let accepted = JoinAccepted { player: PlayerId(1), tick: stamp, entity };
    refused(|out| schema.encode_message(&ServerMessage::Accepted(accepted), out));
    let frame = |regions: &[u64], cut: Tick, draws: &mut Draws| {
        let regions = regions.iter().map(|&id| draws.relevance(RegionId(id), cut).into()).collect();
        ServerMessage::Full(FullFrame { tick: stamp, regions, ..draws.full(1) })
    };
    encoded(|out| schema.encode_message(&frame(&[1, 2], stamp, &mut Draws::new(1)), out));
    for (regions, cut) in [([2, 1], stamp), ([1, 1], stamp), ([1, 2], Tick(5))] {
        let message = frame(&regions, cut, &mut draws);
        refused(|out| schema.encode_message(&message, out));
    }
}

/// The parser's side of the same, for what the encoder cannot be made to write.
#[test]
fn a_parser_refuses_a_relevance_that_is_not_one() {
    let schema = schema();
    let head = [&[3_u8, 4, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 1][..], &[0; 16]].concat();
    let parses = |tail: &[u8]| schema.parse_message(&[head.as_slice(), tail].concat()).is_ok();
    // Mode, overlay, resources, transient resources, table.
    assert!(parses(&[0, 0, 0, 0, 0, 0, 0]));
    assert!(parses(&[1, 0, 0, 0, 0, 0, 0]));
    assert!(!parses(&[2, 0, 0, 0, 0, 0, 0]), "mode replicated");
    assert!(!parses(&[0, 2, 0, 0, 0, 0, 0]), "a digest");
    assert!(!parses(&[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]), "an overlay of no bytes");
    assert!(!parses(&[0, 0, 0, 0, 0, 0, 2]), "a table's flag");
    assert!(!parses(&[0, 0, 0xff, 0xff, 0, 0, 0]), "a count past the bytes");
    let table = |entries: &[[u64; 2]]| {
        let mut bytes = vec![0, 0, 0, 0, 0, 0, 1];
        bytes.extend((entries.len() as u32).to_le_bytes());
        entries.iter().flatten().for_each(|word| bytes.extend(word.to_le_bytes()));
        bytes
    };
    assert!(parses(&table(&[])) && parses(&table(&[[1, 1], [2, 1]])));
    assert!(!parses(&table(&[[2, 1], [1, 1]])), "assets out of order");
    assert!(!parses(&table(&[[1, 1], [1, 2]])), "an asset twice");
    assert!(!parses(&table(&[[1, 0]])), "a version of zero");
    assert!(!parses(&table(&[[0, 1]])), "no asset");
    let mut long = table(&[]);
    long[7..].fill(0xff);
    assert!(!parses(&long), "the greatest count of a table");
    for kind in [0, 6, 0x21, 0x23, 0xff] {
        assert!(schema.parse_message(&[kind, 0, 0]).is_err());
        assert!(kind == 0x21 || ClientMessage::parse(&[kind, 0, 0, 0, 0, 1]).is_err());
    }
}

// ---- The schema ----

#[test]
fn a_form_must_fit_its_component() {
    let registry = registry();
    let builds = |form: WireForm| WireSchema::new(&registry, form).is_ok();
    assert!(builds(WireForm::default()) && builds(form()));
    let transform = |change: &dyn Fn(&mut TransformForm)| {
        let mut transform = transform_form();
        change(&mut transform);
        builds(WireForm { transform: Some(transform), ..form() })
    };
    assert!(!transform(&|form| form.component = ComponentKey(1)), "unknown");
    assert!(!transform(&|form| form.component = Purse::KEY), "unreplicated");
    assert!(!transform(&|form| form.component = Clip::KEY), "past its end");
    assert!(!transform(&|form| form.rotation = 56), "the last scalars past the end");
    assert!(!transform(&|form| form.rotation = u16::MAX - 7), "far past the end");
    assert!(!transform(&|form| form.rotation = 24), "over the translation");
    assert!(!transform(&|form| form.translation = 12), "off its alignment");
    assert!(!transform(&|form| form.translation = 0), "over what is not a number");
    let phase = |change: &dyn Fn(&mut PhaseForm)| {
        let mut phase = phase_form();
        change(&mut phase);
        builds(WireForm { phase: Some(phase), ..form() })
    };
    assert!(!phase(&|form| form.phase = form.of), "both halves in one place");
    assert!(!phase(&|form| form.phase = 6) && !phase(&|form| form.phase = 8));
    assert!(phase(&|form| (form.component, form.of, form.phase) = (Body::KEY, 0, 72)));
    assert!(!phase(&|form| (form.component, form.of, form.phase) = (Body::KEY, 0, 8)));
}

#[test]
fn the_protocol_hash_covers_the_registry_and_the_form() {
    let registry = registry();
    let hash = |form| WireSchema::new(&registry, form).expect("a form").protocol();
    let whole = hash(form());
    assert_eq!(whole, hash(form()));
    let without_phase = WireForm { phase: None, ..form() };
    let moved = PhaseForm { of: 4, phase: 0, ..phase_form() };
    let moved = WireForm { phase: Some(moved), ..form() };
    let hashes = [
        whole,
        hash(without_phase),
        hash(moved),
        hash(WireForm::default()),
        ProtocolHash::of(&registry),
    ];
    for (at, one) in hashes.iter().enumerate() {
        assert!(!hashes[..at].contains(one), "{hashes:?}");
    }
    // Cooked data, which another hash covers.
    let mut origins = form();
    origins.origins.insert(RegionId(1), lactose_math::Vec3::ZERO);
    assert_eq!(hash(origins), whole);
    let schema = schema();
    assert_eq!(schema.size_of(Marked::KEY), Some(0));
    assert_eq!(schema.size_of(Body::KEY), Some(size_of::<Body>()));
    assert_eq!((schema.size_of(Purse::KEY), schema.size_of(ComponentKey(1))), (None, None));
    assert_eq!(schema.form(), &form());
}

#[test]
fn a_spawns_key_is_its_origin_or_its_network_id() {
    let mut spawn = Draws::new(10).spawns(9).remove(0);
    spawn.origin = None;
    assert_eq!(spawn.key(), StableKey::Net(spawn.net));
    let origin = PredictionKey { player: PlayerId(1), input_tick: Tick(2), ordinal: 3 };
    spawn.origin = Some(origin);
    assert_eq!(spawn.key(), StableKey::Predicted(origin));
}
