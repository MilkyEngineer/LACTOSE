//! The encoders and the parsers of the wire above the transport: every datagram and every
//! message of `lactose_net_host::wire`, as a value and as the bytes that module's text
//! fixes. That text is normative; where a function here and that text disagree, the
//! function is wrong.
//!
//! Every parser keeps that module's rules: it never panics, never reads outside the bytes
//! it was given, checks every count against the bytes that remain before it allocates for
//! it, and answers anything the text does not allow with `InvalidData`. A parser changes
//! nothing but its result: what a parse error does to a connection is its caller's
//! (`ServerNetwork`, `ClientNetwork`). The values are pure: a quantised transform is parsed
//! to its integers, and the origin it is relative to is the receiver's to add.

mod bytes;
mod datagrams;
mod frames;
mod messages;
mod state;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use lactose_core::{ComponentKey, NetId, PredictionKey, Result, StableKey, Tick, xxh64};
use lactose_ecs::RegionId;
use lactose_input::PlayerInput;
use lactose_math::{Quat, Vec3};
use lactose_net_api::{RegionChange, RegionRelevance, Tombstone};
use lactose_net_host::handshake::ProtocolHash;
use lactose_net_host::message::{
    ClientReady, EndReason, JoinAccepted, MessageSequence, ResyncRequest,
};
use lactose_net_host::packet::{EntityHandle, TickHeader};
use lactose_net_host::{QuantisedPosition, QuantisedRotation};
use lactose_reflect::{FieldInfo, FieldKind, Persistence, Registry, TypeInfo, TypeRole};
use lactose_sim::{AssetFailureEvent, TimeScale};

use bytes::{append, invalid};

pub(crate) use datagrams::check_fragment;
pub use frames::{Compressor, expand};

/// Where the transform lies in the one component that holds it: what the packer quantises
/// for an entity the receiving player has not claimed, and what the receiver hands the
/// interpolation buffer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TransformForm {
    /// The component.
    pub component: ComponentKey,
    /// The byte offset of the translation in it: a `Vec3`, three scalars.
    pub translation: u16,
    /// The byte offset of the rotation in it: a `Quat`, four scalars.
    pub rotation: u16,
}

/// Where a phase lies in the one component that holds it: what the receiver hands the
/// interpolation buffer as a `ReceivedPhase`. The component travels exact.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PhaseForm {
    /// The component.
    pub component: ComponentKey,
    /// The byte offset of what the phase is of, a `u32` (a clip, a state).
    pub of: u16,
    /// The byte offset of the phase, a `u32` that wraps.
    pub phase: u16,
}

/// What both ends must agree on beyond the registry: the form of the presented values and
/// each region's origin. `app` builds it once from the game's registration and the cooked
/// world and gives the same value to a server and to its clients.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct WireForm {
    /// The transform, or `None` for a world that replicates none: every component then
    /// travels exact and the interpolation buffer is given nothing.
    pub transform: Option<TransformForm>,
    /// The phase, or `None`: every state then carries `ReceivedPhase::NONE`.
    pub phase: Option<PhaseForm>,
    /// Each region's origin in simulation space, which a quantised position is relative
    /// to. A region the map lacks has the origin zero.
    pub origins: BTreeMap<RegionId, Vec3>,
}

/// The registry's components as the wire needs them, with the form: each replicated one's
/// length, which the wire does not carry, and what its bytes may hold; which one holds the
/// transform; and which ones a statement may name. Immutable once built, and shared by
/// `Arc` between the halves of an end.
#[derive(Clone, Debug)]
pub struct WireSchema {
    form: WireForm,
    protocol: ProtocolHash,
    replicated: BTreeMap<ComponentKey, &'static TypeInfo>,
    /// Transient and not replicated.
    transient: BTreeSet<ComponentKey>,
}

impl WireSchema {
    /// The schema of `registry` under `form`. Fails with `InvalidData` if a component the
    /// form names is not registered as replicated, or if a field it places does not lie
    /// inside that component, overlaps another the form places, is not aligned as the
    /// field's type is, or, for the transform, covers a byte that is not a number's: a
    /// quantised value is written over those bytes, and any bits are a value of a number.
    pub fn new(registry: &Registry, form: WireForm) -> Result<Self> {
        let components = || registry.iter().filter(|info| info.role() == TypeRole::Component);
        let replicated: BTreeMap<_, _> = components()
            .filter(|info| info.tracking().replicated)
            .map(|info| (info.key(), info))
            .collect();
        let transient = components()
            .filter(|info| !info.tracking().replicated)
            .filter(|info| info.persistence() == Persistence::Transient)
            .map(TypeInfo::key)
            .collect();
        check_form(&form, &replicated)?;
        let protocol = protocol(registry, &form);
        Ok(Self { form, protocol, replicated, transient })
    }

    /// The form it was built with.
    #[must_use]
    pub fn form(&self) -> &WireForm {
        &self.form
    }

    /// What both ends put in `Handshake::protocol`: `ProtocolHash::of` the registry, with
    /// the form's component keys and offsets folded in, so that two builds that disagree
    /// on the form refuse each other at the handshake. The origins are not in it: they are
    /// cooked data, which the handshake's `CookedDataHash` covers.
    #[must_use]
    pub fn protocol(&self) -> ProtocolHash {
        self.protocol
    }

    /// The length of `component`'s bytes as the registry lays them out, or `None` for a
    /// key the registry lacks or holds as unreplicated.
    #[must_use]
    pub fn size_of(&self, component: ComponentKey) -> Option<usize> {
        self.replicated.get(&component).map(|info| info.layout().size())
    }

    fn replicated(&self, component: ComponentKey) -> Result<&'static TypeInfo> {
        self.replicated
            .get(&component)
            .copied()
            .ok_or_else(|| invalid("a component that is not registered as replicated"))
    }

    /// How many bytes `encode_state` writes for `datagram`. Fails as `encode_state` does.
    /// It walks and checks the datagram whole, as the encoder does, so a packer that asks
    /// after each entry it adds pays for every entry before it again.
    pub fn state_len(&self, datagram: &StateDatagram) -> Result<usize> {
        self.measure_state(datagram)
    }

    /// Appends the state datagram's bytes to `out`, beginning with its kind. Fails with
    /// `InvalidData`, leaving `out` as it was, for a value the text does not allow: a
    /// component that is not replicated or whose bytes are no value of its type, a
    /// quantised value for a component that is not the transform's, a statement of a
    /// component that is replicated or not transient, a substituted tick after the header's
    /// tick or `SUBSTITUTED_WINDOW_TICKS` or more before it, substituted ticks that do not
    /// ascend, a list longer than its count's type, a list out of the one order the text
    /// gives it or with an entry twice, two spawns of one `NetId` or one origin, an empty handle, a
    /// placeholder key, or more than `MAX_DATAGRAM_BYTES` in all.
    pub fn encode_state(&self, datagram: &StateDatagram, out: &mut Vec<u8>) -> Result<()> {
        self.append_state(datagram, out)
    }

    /// Parses one datagram a client received.
    pub fn parse_from_server<'a>(&self, bytes: &'a [u8]) -> Result<FromServer<'a>> {
        datagrams::read_from_server(self, bytes)
    }

    /// Appends the message's bytes to `out`, beginning with its kind, not compressed.
    /// Fails with `InvalidData`, leaving `out` as it was, for a value the text does not
    /// allow: what [`encode_state`](Self::encode_state) refuses of a spawn or a statement
    /// and [`encode_relevance`] of a relevance, a full frame of more spawns than
    /// `MAX_ENTITIES_PER_CLIENT`, and a relevance whose region or stamp is not the one its
    /// message states, which travels once.
    pub fn encode_message(&self, message: &ServerMessage, out: &mut Vec<u8>) -> Result<()> {
        self.append_message(message, out)
    }

    /// Parses one message a client was handed by its channel, already expanded.
    pub fn parse_message(&self, bytes: &[u8]) -> Result<ServerMessage> {
        self.read_message(bytes)
    }
}

/// What [`WireSchema::new`] asks of a form.
fn check_form(
    form: &WireForm,
    replicated: &BTreeMap<ComponentKey, &'static TypeInfo>,
) -> Result<()> {
    /// A field of type `T` at `offset`: its component, its bytes and its alignment.
    fn place<T>(component: ComponentKey, offset: u16) -> (ComponentKey, Range<usize>, usize) {
        let start = usize::from(offset);
        (component, start..start + size_of::<T>(), align_of::<T>())
    }
    let mut placed = Vec::new();
    if let Some(transform) = form.transform {
        placed.push(place::<Vec3>(transform.component, transform.translation));
        placed.push(place::<Quat>(transform.component, transform.rotation));
    }
    let numbers = placed.len();
    if let Some(phase) = form.phase {
        placed.push(place::<u32>(phase.component, phase.of));
        placed.push(place::<u32>(phase.component, phase.phase));
    }
    for (i, (component, bytes, align)) in placed.iter().enumerate() {
        let info = replicated
            .get(component)
            .ok_or_else(|| invalid("the form names a component that is not replicated"))?;
        if bytes.end > info.layout().size() || !bytes.start.is_multiple_of(*align) {
            return Err(invalid("the form places a field where its component has no room"));
        }
        let overlaps = |(other, theirs, _): &(ComponentKey, Range<usize>, usize)| {
            other == component && bytes.start < theirs.end && theirs.start < bytes.end
        };
        if placed[..i].iter().any(overlaps) {
            return Err(invalid("the form places two fields over each other"));
        }
        if i < numbers && !holds_numbers(info.layout().fields(), 0, bytes) {
            return Err(invalid("the form places the transform over what is not a number"));
        }
    }
    Ok(())
}

/// Whether each of `fields`, which begin at `base`, is made of scalars where it touches
/// `bytes`.
fn holds_numbers(fields: &[FieldInfo], base: usize, bytes: &Range<usize>) -> bool {
    fields.iter().all(|field| {
        let from = base + field.offset();
        let outside = from + field.size() <= bytes.start || bytes.end <= from;
        outside
            || match field.kind() {
                FieldKind::Scalar { .. } | FieldKind::Float => true,
                FieldKind::Struct(info) => holds_numbers(info.fields(), from, bytes),
                FieldKind::Array { element, .. } => {
                    matches!(element, FieldKind::Scalar { .. } | FieldKind::Float)
                }
                _ => false,
            }
    })
}

/// `ProtocolHash::of` and the form, each part after a byte for whether it is there.
fn protocol(registry: &Registry, form: &WireForm) -> ProtocolHash {
    let mut bytes = ProtocolHash::of(registry).0.to_le_bytes().to_vec();
    let transform = form.transform.map(|at| (at.component, at.translation, at.rotation));
    let phase = form.phase.map(|at| (at.component, at.of, at.phase));
    for part in [transform, phase] {
        bytes.push(u8::from(part.is_some()));
        if let Some((component, first, second)) = part {
            bytes.extend_from_slice(&component.0.to_le_bytes());
            bytes.extend_from_slice(&first.to_le_bytes());
            bytes.extend_from_slice(&second.to_le_bytes());
        }
    }
    ProtocolHash(xxh64(&bytes, 0))
}

/// Appends a relevance's bytes to `out`, exactly as [`WireSchema::encode_message`] writes
/// them inside a region's change and a full frame, so that a packer encodes a document
/// once for every client it was cut for. Fails with `InvalidData`, leaving `out` as it
/// was, for an `OverlayPayload::Digest`, which no lane of milestone 4 sends, for a region
/// in mode `Replicated`, which is a client's word for it, for resources not in ascending
/// key order, and for a list longer than its count's type.
pub fn encode_relevance(relevance: &RegionRelevance, out: &mut Vec<u8>) -> Result<()> {
    append(out, |out| messages::write_relevance(relevance, out))
}

/// A component's value on the wire.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum WireValue {
    /// Form `0`: the component's bytes as the registry lays them out.
    Exact(Vec<u8>),
    /// Form `1`, of the transform's component alone.
    Quantised {
        /// The translation, relative to the origin of the region the receiver's mirror
        /// has the entity in once the datagram's own spawns and moves are counted: a
        /// row carries no region of its own.
        position: QuantisedPosition,
        /// The rotation.
        rotation: QuantisedRotation,
        /// The component's remaining bytes, in layout order.
        rest: Vec<u8>,
    },
}

/// One component of a spawn or a row.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WireComponent {
    /// The component.
    pub component: ComponentKey,
    /// Its value.
    pub value: WireValue,
}

/// A spawn entry: an entity whole, under the handle the server assigned it. It names
/// the entity twice over, and neither name is the other's.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WireSpawn {
    /// The handle.
    pub handle: EntityHandle,
    /// The `NetId` the server bound to the entity, which every entity has and
    /// `StagedFrame::spawns` is keyed by. Never zero.
    pub net: NetId,
    /// The predicted spawn the entity came from, for every entity that came from one,
    /// whoever the player was and whoever receives the spawn: the key orders commands
    /// and keys randomness on every machine.
    pub origin: Option<PredictionKey>,
    /// The region it resides in at the datagram's tick.
    pub region: RegionId,
    /// Whether the receiving player has claimed it, as the gathered frames stated the
    /// claim. Who may claim what is not decided here.
    pub claimed: bool,
    /// Every replicated component it holds, in ascending key order.
    pub components: Vec<WireComponent>,
}

impl WireSpawn {
    /// The entity's origin key, which its rows, moves and tombstones are staged under
    /// and the handle mirror holds: the origin if the spawn carries one, the `NetId` if
    /// not.
    #[must_use]
    pub fn key(&self) -> StableKey {
        self.origin.map_or(StableKey::Net(self.net), StableKey::Predicted)
    }
}

/// A row entry: one component of an entity the receiver holds.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WireRow {
    /// The entity's handle.
    pub handle: EntityHandle,
    /// The component.
    pub component: WireComponent,
    /// The tick of the gathered frame that last changed the row.
    pub tick: Tick,
}

/// The state datagram, one per send interval, staged whole as one `StagedFrame` or dropped
/// whole.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StateDatagram {
    /// The datagram's sequence and tick, and the input datagrams acknowledged.
    pub header: TickHeader,
    /// How many full frames the server had cut for the connection when it packed this,
    /// modulo 256 (`ClientInterest::epoch`): whose handles the entries name. A receiver
    /// stages the datagram only under the epoch of the last full frame it staged.
    pub epoch: u8,
    /// The newest input tick the server has applied from a sample received on this
    /// connection, and before it has applied one, the tick of the connection's last full
    /// frame.
    pub applied_input: Tick,
    /// By how many ticks the newest sample received was ahead of the tick that will
    /// consume it, clamped.
    pub margin: i8,
    /// Milliseconds from the arrival of the input datagram the header acknowledges to the
    /// instant the packer built this one, saturating.
    pub held: u8,
    /// The input ticks substituted and not yet acknowledged, ascending by the wrapping
    /// comparison, none twice: each at or before the header's tick and less than
    /// `SUBSTITUTED_WINDOW_TICKS` before it. The wire holds them as bits counted back from
    /// that tick.
    pub substituted: Vec<Tick>,
    /// Section 1.
    pub spawns: Vec<WireSpawn>,
    /// Section 2: an entity and the region it resides in now.
    pub moves: Vec<(EntityHandle, RegionId)>,
    /// Section 3: a component an entity no longer holds.
    pub removals: Vec<(EntityHandle, ComponentKey)>,
    /// Section 4.
    pub rows: Vec<WireRow>,
    /// Section 5: tombstones by handle.
    pub tombstones: Vec<(EntityHandle, Tombstone)>,
    /// Section 6: tombstones by key.
    pub key_tombstones: Vec<(StableKey, Tombstone)>,
    /// Section 7: the transient components an entity holds.
    pub statements: Vec<(EntityHandle, Vec<ComponentKey>)>,
}

/// The input datagram, at most one per send interval.
#[derive(Clone, PartialEq, Debug)]
pub struct InputDatagram {
    /// The datagram's sequence, the newest input tick it carries, and the state datagrams
    /// acknowledged.
    pub header: TickHeader,
    /// The samples, newest first, for consecutive ticks down from the header's: one to
    /// `lactose_input::REDUNDANT_SAMPLES`, each valid as `lactose-input` validates a
    /// received image.
    pub samples: Vec<PlayerInput>,
}

/// One piece of one message of the reliable ordered channel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fragment<'a> {
    /// The message.
    pub message: MessageSequence,
    /// Which piece, below `count`.
    pub index: u16,
    /// How many pieces the message has.
    pub count: u16,
    /// The piece.
    pub piece: &'a [u8],
}

/// One message a receiver of fragments holds part of, as a receipt states it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ReceiptEntry {
    /// The message.
    pub message: MessageSequence,
    /// How many fragments the message has, as its fragments state it: 1 to
    /// `MAX_FRAGMENTS_PER_MESSAGE` in a receipt from a client, which reports a server's
    /// messages, and exactly `MAX_CLIENT_FRAGMENTS_PER_MESSAGE` in one from a server.
    pub count: u16,
    /// One bit for each fragment, in as few bytes as hold `count` bits: bit `i % 8` of
    /// byte `i / 8` is set if the receiver holds fragment `i`. At least one bit is set
    /// and none at or past `count`.
    pub held: Vec<u8>,
}

/// What a receiver of fragments holds.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Receipt {
    /// The first message it has not handed on.
    pub next: MessageSequence,
    /// Each message from `next` to `MAX_MESSAGES_IN_FLIGHT - 1` after it that the
    /// receiver holds any fragment of, the message `next` names included, ascending by
    /// distance from `next`. A message held whole behind one that is not has every bit
    /// set.
    pub partial: Vec<ReceiptEntry>,
}

/// The full frame of a join, of a resync, or of a server whose gather started over: one
/// message, which a client stages whenever it arrives.
#[derive(Clone, PartialEq, Debug)]
pub struct FullFrame {
    /// The frame's tick, which stamps every region in it.
    pub tick: Tick,
    /// The epoch the frame begins (`ClientInterest::epoch` after the frame's cut), which
    /// every state datagram packed from then until the next cut carries.
    pub epoch: u8,
    /// The time scale at that tick.
    pub time_scale: TimeScale,
    /// As [`StateDatagram::applied_input`].
    pub applied_input: Tick,
    /// The regions the frame holds, ascending, each document cut at `tick`: the client's
    /// relevant regions that the server could cut and that fit the message. After the
    /// frame the client holds these regions and no other.
    pub regions: Vec<Arc<RegionRelevance>>,
    /// Every entity of those regions the server names to the client, whole, under fresh
    /// handles, ascending by handle index: at most `MAX_ENTITIES_PER_CLIENT`.
    pub spawns: Vec<WireSpawn>,
    /// The transient components those entities hold.
    pub statements: Vec<(EntityHandle, Vec<ComponentKey>)>,
}

/// A message of the reliable ordered channel to a client.
#[derive(Clone, PartialEq, Debug)]
pub enum ServerMessage {
    /// The join is accepted.
    Accepted(JoinAccepted),
    /// The full frame.
    Full(FullFrame),
    /// One region's change, stamped with the server tick it was decided at: for a
    /// `Relevant`, the tick its document was cut at.
    Region {
        /// The stamp.
        stamp: Tick,
        /// The region.
        region: RegionId,
        /// The change.
        change: RegionChange,
    },
    /// A failure the server's sync point stamped.
    Failure(AssetFailureEvent),
    /// The time scale from a tick on.
    TimeScale {
        /// The tick it holds from.
        from: Tick,
        /// The scale.
        scale: TimeScale,
    },
}

/// A message of the reliable ordered channel to a server. Each is one fragment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClientMessage {
    /// A region is loaded.
    Ready(ClientReady),
    /// A full frame is asked for.
    Resync(ResyncRequest),
}

impl ClientMessage {
    /// Appends the message's bytes to `out`, beginning with its kind.
    pub fn encode(&self, out: &mut Vec<u8>) {
        messages::write_client_message(self, out);
    }

    /// Parses one message a server was handed by its channel.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        messages::read_client_message(bytes)
    }
}

/// One datagram a client received, parsed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FromServer<'a> {
    /// State.
    State(StateDatagram),
    /// A piece of a message.
    Fragment(Fragment<'a>),
    /// What the server's receiver of fragments holds.
    Receipt(Receipt),
    /// The server ends the connection.
    End(EndReason),
}

/// One datagram a server received, parsed.
#[derive(Clone, PartialEq, Debug)]
pub enum FromClient<'a> {
    /// Input.
    Input(InputDatagram),
    /// A message, whole: a client's fragment count is one.
    Fragment(Fragment<'a>),
    /// What the client's receiver of fragments holds.
    Receipt(Receipt),
    /// The client ends the connection.
    End(EndReason),
}

/// Parses one datagram a server received. A state datagram, a fragment count other than
/// one, a receipt entry whose count is over `MAX_FRAGMENTS_PER_MESSAGE` and an invalid
/// sample are among what it refuses.
pub fn parse_from_client(bytes: &[u8]) -> Result<FromClient<'_>> {
    datagrams::read_from_client(bytes)
}

/// Appends the input datagram's bytes to `out`, beginning with its kind. Fails with
/// `InvalidData`, leaving `out` as it was, for no sample or more than
/// `REDUNDANT_SAMPLES`, and for a sample `PlayerInput::validate` refuses.
pub fn encode_input(datagram: &InputDatagram, out: &mut Vec<u8>) -> Result<()> {
    datagrams::write_input(datagram, out)
}

/// Appends the fragment's bytes to `out`, beginning with its kind. Fails with
/// `InvalidData`, leaving `out` as it was, for an index not below the count, a count of
/// zero or over `MAX_FRAGMENTS_PER_MESSAGE`, a piece that is empty or longer than
/// `FRAGMENT_PAYLOAD_BYTES`, and a piece that is not the last and is not exactly
/// `FRAGMENT_PAYLOAD_BYTES`.
pub fn encode_fragment(fragment: &Fragment<'_>, out: &mut Vec<u8>) -> Result<()> {
    datagrams::write_fragment(fragment, out)
}

/// Appends the receipt's bytes to `out`, beginning with its kind: at most
/// `RECEIPT_BYTES_MAX` for what a receiver within its caps holds. Fails with
/// `InvalidData`, leaving `out` as it was, for anything a parser refuses: more entries
/// than `MAX_MESSAGES_IN_FLIGHT`, an entry outside the window, out of order or given
/// twice, a fragment count of zero or over the cap, a bitmap of another length than its
/// count needs, an entry with no bit set, a bit set at or past the count, and entries
/// whose messages have more fragments between them than a receiver holds under
/// `MAX_REASSEMBLY_BYTES`.
pub fn encode_receipt(receipt: &Receipt, out: &mut Vec<u8>) -> Result<()> {
    datagrams::write_receipt(receipt, out)
}

/// Appends the end datagram's bytes to `out`: its kind and the reason.
pub fn encode_end(reason: EndReason, out: &mut Vec<u8>) {
    datagrams::write_end(reason, out);
}
