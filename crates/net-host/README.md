# lactose-net-host

The host side of networking: the quantised wire values, the handshake, the transport trait
a loopback or UDP implementation is a page of and the suite every implementation passes,
the packet framing and the per-connection handles both ends keep, the per-client interest
state the packer keeps against the gather's frame, with each region's opening and what left
it before, the interpolation buffer the presentation schedule samples through a sequence
lock per slot, the wire of milestone 4 as text and named caps, and the named places for
clock sync and the control messages. The simulation side, what enters and leaves a world,
is `lactose-net-api`, inside the boundary.

| | |
|---|---|
| Tier | foundation |
| Determinism boundary | outside, and no boundary crate may depend on it: it is absent from `[boundary_internal]` in `crate-tiers.toml` on purpose |
| Unsafe | none, `#![forbid(unsafe_code)]`; the sequence lock is built from atomics alone |

**Status: implemented for milestone 1, with what milestone 4's wire rests on (D200).** Every
body runs, and every row of the two proof tables is proved by the tests it names. The
packer and the receiver that use these types are `lactose-net`'s: "Handles and packets",
"Interest and the packer", "What opens a region" and "What leaves a region before it opens"
state the rules they keep, and `tests/replication.rs`, `tests/readiness.rs`,
`tests/departures.rs` and `tests/clumps.rs` run a model of each, held to those rules,
between a real server and a real client world. `wire` is text and constants, the byte form
`lactose-net` encodes and
parses; nothing in this crate encodes a datagram. Every sentence under "Behaviour the
signatures cannot express" is one a dependent crate may rely on. Architecture sections 4,
5.1, 5.3, 9.1, 9.2, 9.3, 9.4, 11, 14 and 22 are the design; where this file and the
architecture disagree, the architecture wins and this file is wrong. Decision D121 records
the choices those sections left open, for this crate and for `lactose-net-api` together,
and D200 those of milestone 4's wire. `crates/net-api/README.md` is the contract the frames
this crate's receiver builds and its packer reads meet, and is not restated here.

Amending a signature is allowed in the change that needs it. Say so in the change
description and list what changed, because `app`, `lactose-net`, `lactose-presentation` and
the milestone 1 spike are written against this surface. `tests/consumers.rs` is a
compile-only sketch of what each of them writes: a change that breaks it is a signature
change to list.

## Surface

| Item | Purpose |
|---|---|
| `quant::{QuantisedPosition, QuantisedRotation, POSITION_UNITS_PER_METRE, ROTATION_SCALE}` | The wire values and their conversions through `lactose_math` |
| `handshake::{Handshake, ProtocolHash, BoundaryBuildId, CookedDataHash, HandshakeMismatch, PROTOCOL_VERSION}` | What each side sends first and the rule that refuses a connection |
| `transport::{Transport, ConnectionId, Datagram, TransportEvent, DisconnectReason, Refusal, PlayerKey, LinkStats, MAX_DATAGRAM_BYTES, CONNECTION_TIMEOUT}` | Unreliable, unordered datagrams with a connection identity, the key a peer presented in the transport's handshake, and why a dial was refused |
| `packet::{EntityHandle, ConnectionHandles, AssignedHandles, PacketSequence, AckField, TickHeader, PacketRecord, PacketRing}` | The framing shapes, the per-connection handle table and the packet-to-entity ring; a header's field is `None` before anything was received and `AckField::received` builds it; a record holds the entity states and the tombstones a packet carried |
| `interest::{ClientInterest, EntityInterest, Priority, SendBudget, RelevancePolicy}` | The per-client state the gather's frame and the packer share: `enter`, `leave`, `set_claimed`, `resend_whole`, `sent`, `acknowledge`, the one call of a full frame's cut `resync(tick, regions, entities)`, and for an entity a region's document placed `owe` and `settle`; `epoch`, the count of full frames cut; `unnamed`, the keys the client holds that the cap left without a handle; per entity `claimed`, `reentering`, `sends_whole` and `tombstone_by_key` |
| `interest::{RegionInterest, RegionState, DepartureSet, ReadyOutcome, RegionLeft, RelevantRegions}` | A client's relevant regions, each with its stamp, whether it is open to the packer and whether the client acknowledged it, and the sets of what left a region before it opened: `send`, `leave`, `acknowledge`, `delivered`, `departed`, `withholds`; a full frame replaces the set through `ClientInterest::resync` alone |
| `interpolation::{InterpolationBuffer, InterpolationWriter, InterpolationReader, ReceivedState, ReceivedPhase, PresentationTime, RemoteSample, SampleStatus, STATES_PER_SLOT}` | The buffer of sequence-locked slots, its one writer and its readers, the batch sampling call, and the readers' count of retried reads and the slots' footprint |
| `clock::{ClockEstimate, MAX_RATE_ADJUST_THOUSANDTHS}` | Named: what the timer root reads from clock sync |
| `message::{JoinAccepted, ClientReady, OverlayRequest, ResyncRequest, ResyncReason, EndReason, MessageSequence}` | The control messages, named; why an end closes a connection; a message's place on the reliable channel |
| `wire` | Milestone 4's wire as text: every datagram and message kind and the byte form of each field with its bound, the engine's own transport's handshake, the reliable channel's rules; and every cap as a constant |
| `conformance::{Link, Delivery, run, establishes, carries_datagrams_whole, refuses_what_it_cannot_send, ends_a_connection, delivers_what_was_sent_before_a_close, keeps_connections_apart, refuses_a_dial, WAIT_ROUNDS}` | `Transport`'s contract as checks over a server's end and the clients a `Link` dials to it, for every implementation's test; `Delivery` is what the link says it keeps of what is sent |

Hidden plumbing: none. The private fields of every type are the implementation's to
reshape. The `loom` feature builds the loom models of the interpolation slot's sequence lock
and changes nothing the crate ships.

## What each consumer needs, and where this surface gives it

| Consumer | Needs | Where |
|---|---|---|
| `lactose-net` (milestone 4) | A transport to drive, a handshake to check, handles and packets to encode | `transport::Transport`, `handshake::Handshake::{to_bytes, from_bytes, check}`, `packet::*` |
| | Per-client state the packer keeps against the gather's frame, and the mirror it packs from | `interest::ClientInterest`, `StagingFrame::region` per relevant region, `PacketRing`, `ClientInterest::{sent, acknowledge}`; the mirror and region rules under "Interest and the packer" |
| | The receiver on the network thread: handles mirrored, positions dequantised, states into the buffer, frames staged | `ConnectionHandles::{insert, release, clear}`, `QuantisedPosition::dequantise`, `InterpolationWriter::{allocate, push, release}`, `lactose_net_api::StagedFrame`; the receiver rules under "Handles and packets" |
| | The client's clock estimate to publish | `clock::ClockEstimate` |
| | The bytes of every datagram and message, and the caps both ends keep | `wire`'s text and constants |
| | One suite for its three transports | `conformance::{Link, run, refuses_a_dial}` |
| | When a region opens to a client, and what of it left before | `interest::RegionInterest`, `ClientInterest::{owe, settle}`; "What opens a region" and "What leaves a region before it opens" |
| `app` (server, milestone 4) | Whose seat a connection asks for; whether a player's region is ready, for the hold at a border | `Transport::player_key` and `RegionInterest::is_ready`, both reported by `lactose-net` as events |
| `app` (client) | The player, its entity and the start tick on join; why a connection ended; the estimate to pace by | `message::{JoinAccepted, EndReason}`; `clock::ClockEstimate` |
| The milestone 1 spike | Everything above over a throwaway transport | `tests/consumers.rs`: the loopback `Transport`, the packer, the receiver, the sampler, the handshake, the join |
| `lactose-presentation` (milestone 2) | One batch sample per frame, render space | `InterpolationReader::sample_batch` into a caller's slice, by the `RemoteSlot` rows extract read; `RemoteSample::position` into `RenderPosition::from_sim` |
| `lactose-predict` | A claimed entity whole in every frame that carries a row of it, and a frame staged whole or not at all | The whole-send rule under "Interest and the packer" and the receiver rules under "Handles and packets" |
| `lactose-input-host` | Nothing: the input packets carry `lactose_input::SampleHistory` windows, which `net` encodes | - |

## Behaviour the signatures cannot express

**Quantisation** (architecture section 9.3)

- `POSITION_UNITS_PER_METRE` is 1024, a power of two, about one millimetre.
  `QuantisedPosition::quantise(relative)` takes a simulation position with the region
  origin already subtracted (the region's world origin is a cook-time fact the packer looks
  up; the table is not in this crate) and computes, per coordinate, `(c *
  Scalar::from_i32(1024)).round().to_i32()`: nearest with ties away from zero, saturating,
  zero for NaN. `dequantise` computes `Scalar::from_i32(q) / Scalar::from_i32(1024)`, an
  exact division. Under the 64-bit scalar `quantise(dequantise(q)) == q` for every `q`;
  under a 32-bit scalar only for integers within 2^24 units (sixteen kilometres) of the
  origin, beyond which the scalar cannot hold the integer. The same bits come out on every
  target; both go through `lactose_math` only.
- `ROTATION_SCALE` is `i16::MAX`. `QuantisedRotation::quantise(q)` divides `q` by its
  largest component's magnitude and then normalises it, so a quaternion of any finite
  length normalises without overflow or underflow; it quantises each component as the
  position does with the scale 32767, clamped to `-32767..=32767` so the value never holds
  `i16::MIN`; and it makes the sign canonical on the integers, negating all four unless the
  first nonzero of `w`, `x`, `y`, `z` is positive, so `q` and `-q` quantise alike even when
  a component rounds to zero. `dequantise` divides each component by the scale (one true
  division each) and normalises. Rotations do not round-trip exactly, and these are
  measurements, not guarantees: over four million uniformly distributed rotations, one trip
  (`quantise(dequantise(q1))` for `q1 = quantise(q)`) moved 1.53 percent of values
  (61,101), each moving component by one unit: one component for 60,816, two for 285, three
  or four for none, and no value moved again on a second trip. Values built near half-unit
  boundaries do worse (review r1's search): of two million, 2,018 moved in three components
  and 3 moved again on the second trip before settling, for example `(-19250, -18758,
  -18706, 1131)` to `(-19251, -18759, -18707, 1131)` to `(-19250, -18759, -18707, 1131)`.
  Nothing relies on a value being stable. A zero, NaN or infinite quaternion quantises to
  the all-zero value and nothing else does; the all-zero value dequantises to
  `Quat::IDENTITY`. `IDENTITY` is `(0, 0, 0, 32767)` and the type's `Default`.
- What is quantised and what is not: the packer quantises the translation and rotation of
  entities the receiving player has not claimed; every other field of theirs and every
  field of claimed entities travels as the component's bytes. A quantised position is
  relative to the origin of the region the receiver's mirror has the entity in once the
  packet's own spawns and moves are counted. A spawn and a move state a region; a row
  states none, so the packer sends an entity's move in the packet that carries its first
  row from the region it moved to, which the whole send beside every move already does
  ("Moves"). Which component holds the transform is `physics-api`'s to say; this crate names
  no component of another crate.

**The handshake** (architecture section 9.1)

- `Handshake { protocol, build, cooked }` is what each side sends first, twenty-four bytes:
  the three hashes as little-endian `u64`s in field order (`to_bytes`); every byte string
  of that length decodes (`from_bytes`). `check(peer)` compares in field order and reports
  the first difference as a `HandshakeMismatch`, which converts into an `Error` of kind
  `VersionMismatch`; either side refuses the connection on an error, and a datagram that is
  not twenty-four bytes is refused before `check`.
- `ProtocolHash::of(registry)` is xxh64, seed zero, over one byte stream: first the
  protocol constants, `PROTOCOL_VERSION` as `u32`, `TICK_RATE_HZ` as `u32`,
  `POSITION_UNITS_PER_METRE` as `i32`, `ROTATION_SCALE` as `i32` and `MAX_DATAGRAM_BYTES`
  as `u32`, every integer little-endian; then, for every registered type `covers` accepts,
  in ascending component key order, `TypeInfo::write_schema`, the per-type encoding
  `lactose-reflect` states byte for byte and pins with a golden test. The covered-set rule
  is this crate's; the encoding is `reflect`'s. `tests/handshake.rs` pins the hash of the
  engine types of the crates it depends on (`TypeTable::new` with the types of `lactose-net-api`,
  `lactose-input` and `lactose-physics-api`). That is not every engine type a game's
  registry holds: `lactose-anim`'s and `lactose-predict`'s are there too. The pin that sees
  a change to any engine type that crosses the wire or is hashed as a protocol break is
  `lactose-app`'s, over `Game::types` of a game with no crates of its own
  (`tests/proof/registration.rs`).
- `covers(info)` is: `tracking().replicated`, or `persistence()` is `Persistent` or
  `Transient`. Replicated types cross the wire; persistent and transient types are what the
  world hash and a desync digest compare, so a client whose hashed layout differs cannot
  explain a mismatch. A `derived` type that is not replicated never crosses and is never
  compared, whatever crate declares it. Hence the rule every crate obeys: a type registered
  on one side only (a presentation type the server does not register) is `derived` and
  unreplicated, or the handshake refuses every connection. The input sample (`transient`)
  and `TimeScale` (`derived, replicated`) are covered; `ClaimedBy`, `StreamingAnchor`,
  `RemoteSlot` and `RegionPolicy` are not.
- `BoundaryBuildId` and `CookedDataHash` are values `app` supplies: the first from the
  build tooling (the `Cargo.lock` entries, resolved feature set and source hash of the
  boundary crates, section 8.3, which now include `lactose-net-api`), the second from the
  asset store over the pack index entries of every `SimulationAsset` kind. Neither is
  computed here.

**The transport** (architecture sections 5.1 and 9.2)

- A `Transport` is owned and driven by one thread, the dedicated network thread or whoever
  drives the end it serves; it is `Send` and nothing in it blocks. It reads no clock: its
  time is the `now` of its latest `poll`, never earlier than the one before, and its
  timeout, its handshake's resends and what a link that delays holds back are counted from
  the instants given and from their differences alone. So what a transport does is a
  function of its calls and of the datagrams that reach it, and a recorded test drives one
  by instants a fixed step apart (D200). `send` hands one payload to the link as one
  datagram or drops it and never waits for delivery; it fails with `InvalidData` for an
  empty payload and for one over `MAX_DATAGRAM_BYTES` (1200, under the usual path MTU) and
  nothing is sent, `NotFound` for a connection that is not established, `Network` for a
  failed socket. `poll(now, events)` appends the events ready at `now` and returns at
  once: those of one connection in the order they happened, and the order across
  connections is the implementation's, which states it. A transport that reads a socket
  reads a bounded number of datagrams a call, and the rest come at the next.
- A datagram arrives whole or not at all, possibly reordered or duplicated, never
  corrupted; `net` builds reliability, ordering and acknowledgement on top. For one
  connection, `Connected` is the first event, `Received` comes only between it and
  `Disconnected`, `Disconnected` is the last, and the transport never reuses the ID: each
  new connection's is greater than every earlier one's, so an ID orders connections by
  when they were made and a closed one names nothing again. A datagram is reported under
  the connection it arrived on and no other, and one connection's close ends that
  connection alone. A dial
  the peer refuses yields `Disconnected` with `Refused(Refusal)` alone, with no `Connected`
  before it: `Mismatch` with the first hash that differed and the server's value, `Full`,
  or `AddressFull`. `disconnect` closes an established connection from that call on (`send`
  to it fails with `NotFound`, `stats` and `player_key` answer `None`), and the next `poll`
  yields `Disconnected` with `Local` for it, once and last; for an unknown connection, or
  one already closed, it does nothing. The peer's end yields `Remote` if the transport's
  word of the close reaches it, and `TimedOut` if not, after `CONNECTION_TIMEOUT`: ten
  seconds, longer than the five after which a cut-off client asks for a resync
  (`docs/plans/milestone-4.md`, section 1), so a client that recovers by a resync keeps its
  seat. The word of a close travels behind every datagram the closing end sent before it:
  on a link that
  loses nothing and keeps order the peer is handed those datagrams and then the close, in
  that order, whichever end closed; on any link a close discards nothing that was sent.
  That is what lets an end say why it closes (`message::EndReason`) in its last datagrams.
  A transport that wraps another (a link that delays) keeps it both ways: a `Disconnected`
  from below waits behind the datagrams it still holds for that connection, and a
  `disconnect` reaches the transport below after the sends it still holds.
- `player_key(connection)` is the key the peer presented in the transport's own handshake:
  on a server's transport the player's `PlayerKey`, from `Connected` until `Disconnected`;
  `None` on a client's transport, whose peer is the server, and for a connection that is
  not established. The key travels in no message above the transport, knowing it is being
  the player, and its `Debug` prints none of it. Which seat a key holds is `app`'s table
  (milestone 4's plan, decision 5.8).
- How connections are established (listening, dialling) is a transport's constructor's; the
  trait sees connections as events, which is what lets a loopback be one page
  (`tests/consumers.rs`). `stats` is `None` for a connection that is not established, `rtt:
  None` for a transport that does not measure (then `net` estimates from its
  acknowledgements), `Some(Duration::ZERO)` for a loopback. Its counts are of the caller's
  datagrams, one for each `send` that returned `Ok` and one for each `Received`; what a
  transport sends for itself (a handshake, a close) is not counted.
- `conformance::run` is this contract as checks, over a server's end and the clients a
  `Link` dials to it, whose time the `Link` passes; `conformance::refuses_a_dial` is the
  check for a pair made so that the server refuses. A `Link` says what it keeps of what
  is sent (`Delivery`): `Ordered`, every datagram and in order; `Unordered`, every
  datagram; `Lossy`, neither. The suite expects of a link exactly what it says, so a
  transport that ships is tested over a link that answers `Ordered` or `Unordered`, and a
  run over a `Lossy` one proves only what arrives. Its checks: a connection is established
  and each end learns of it once; datagrams of the least size and the greatest arrive
  whole, in both directions, and under `Ordered` in order; an empty payload, one over the
  limit and one to no connection are refused and send nothing; either end's close ends
  the connection at both, a send after it fails, and a second close does nothing; the
  datagrams sent before a close are handed over before it (under `Ordered`); four bursts of 48
  small datagrams each way, with no poll within one, arrive as the link says; and with two
  clients, each has its own ID in ascending order and its own key, each one's datagrams
  come under its connection, one's close leaves the other, a client that dials after
  a close gets a new ID, the newest connection's close included, and the server's close of one
  connection leaves the others, which still receive what it sends them. Two live connections of
  one key are two: each receives what is sent to it, and the older's close leaves the newer.
  The test of every implementation runs them, and the loopback sketch of
  `tests/consumers.rs` does, with five loopbacks that are
  wrong in one way each (a close that drops what was sent, a server's close nobody
  hears, connections crossed, a server's close that ends every connection, one that
  mutes the others), which the suite fails. What it does not reach is the
  implementation's own test's: a timeout, and what a link that loses datagrams delivers
  beyond "whole, and sent".

**Handles and packets** (architecture section 9.3)

- `EntityHandle` is a sixteen-bit slot index and a sixteen-bit generation, four bytes;
  generation zero is `NONE`. `ConnectionHandles` is kept identically by the server, which
  `assign`s, and the client, which mirrors and never assigns: every spawn on the wire
  carries its handle, the client records it with `insert(handle, key)`, and a tombstone
  releases it with `release`. `assign(key)` returns the handle of an already-assigned key,
  else the most recently released slot, else the next never-used slot, at the slot's
  current generation (from one), and fails with `ResourceExhausted` at
  `EntityHandle::CAPACITY` (65536) assigned; `insert` takes the handle's generation for the
  slot (a slot the mirror never recorded accepts any), is a no-op for the same (handle,
  key) again, and fails with `InvalidData` for `NONE`, if the slot holds another live key,
  if the slot's generation is newer than the handle's (a spawn reordered after the
  tombstone that released it; the comparison is wrapping, since generations wrap from
  `u16::MAX` to one, so "newer" is `slot.wrapping_sub(handle)` in `1..=32767`), or if the
  key has a different handle already; `release(handle)` returns the key and advances the
  slot's generation (wrapping from `u16::MAX` to one), so the released handle never names
  the slot's next entity; `clear` forgets every assignment and every generation, what the
  client does when it stages a full frame and only then; `key_of` and `release` give `None`
  for a stale or unassigned handle. `iter` is in ascending key order. After `clear` a
  handle from before it may name a slot the full frame's inserts reused, and the tick of a
  packet does not say which table its handles are of; the epoch does (the next bullet), so
  the receiver never looks such a handle up.
- The receiver's rules, which keep the mirror equal to the server's table and the inbox's
  newest-ever-accepted rule true by construction: the receiver stages a server packet only
  if its header tick is after the newest frame it has staged; any other packet (a late one,
  a reordered one, a duplicate) it drops whole and does not acknowledge, so the server
  resends what the packet carried, and no tombstone is applied before its spawn, no row
  before the row it would replace. A full frame is staged whenever it arrives, asked for
  or not (a join's, a resync's, or one the server cut because its own gather started
  over): the receiver clears its handle mirror and its interpolation slots when it stages
  the frame, not when it asks, and drops every pending change the frame subsumes. Each full
  frame and each state packet carries an epoch, the count of full frames the server has cut
  for the connection (`ClientInterest::epoch`, a byte that wraps), and the receiver stages
  a state packet only under the epoch of the last full frame it staged: one of another
  epoch names the handles of another table, the frame before or the frame to come, and is
  dropped whole, counted and not acknowledged. So a packet packed after a cut waits for its
  frame however the link orders them (the full frame travels on the reliable channel, and
  packets sent after it overtake it), and a client that asked twice, or was sent a frame
  it did not ask for, stages nothing against the wrong table. From a `ResyncRequest` it
  sent until a full frame is staged a receiver stages no state packet, and its network
  half sends no second request. At a full frame's cut the server replaces that client's
  interest in one call (`ClientInterest::resync`), so the frame's spawns carry fresh
  handles and no handle from before names anything after it. Hence the frames the receiver
  hands `app` ascend strictly by tick, and `StagedInbox::push` never refuses one. A re-join's
  `JoinAccepted` restarts the newest staged tick: the receiver forgets it and drops what it
  has not handed `app`, and `app` resets each client world's inbox (`StagedInbox::reset`).
- The receiver stages a packet whole or not at all. Before it changes anything it checks
  the whole packet against a copy of its handle mirror and the registry: each spawn's
  `insert`, then each row's, move's and removal's handle (a spawn in the same packet
  counts), and the length of each row and of each spawn's component against the component's
  size in the registry, and each key of a transient statement against the registry (a
  component that is transient and not replicated) (`push_row` refuses a length other than
  the row it holds, and nothing else checks the first row's), and those bytes, as the
  receiver decoded them, for a value of the component
  (`lactose_reflect::TypeInfo::validate`): the hooks leave that to the world, which refuses
  such a value at every write, and a claim it cannot write sends the predictor back to it at
  every frame (`crates/predict/README.md`, "What follows from that rule"). The model receiver
  checks the lengths alone, since the model packer copies the bytes from a world, and the
  receiver of `lactose-net` owes the whole. A packet that fails any check
  is dropped whole as malformed and not acknowledged, and leaves the mirror, the
  interpolation slots and the newest staged tick as they were. A staged packet stages every
  row it carries: a row equal to one an earlier frame staged is no defect, since a claimed
  entity is sent whole in every packet that carries it and an unacknowledged row is sent
  again. A tombstone for a handle the mirror does not hold (a resend of one already staged,
  or one for an entity whose spawn never arrived) is ignored, but for one rule: the receiver
  keeps the key of each handle a staged `Left` tombstone released, with that tombstone,
  until a spawn reuses the handle's slot or a full frame clears the mirror, and stages a
  tombstone under that handle other than the one it staged for that key (one after a
  `Destroyed` tombstone it ignores). The hook may have kept the entity for the `Left`
  tombstone, and the server, which releases the handle only once it sees the tombstone
  acknowledged, sends the entity's next departure under the same handle (review r2, N1); the
  generation keeps the handle unambiguous, and a packet older than the newest staged is
  dropped. The receiver allocates an interpolation slot for each spawn of an entity the
  player has not claimed (keeping the slot it holds for a live one) and releases it at the
  entity's tombstone or claim. A spawn is never staged without a slot for want of one: a
  missing slot is the statement of a claim and of nothing else (the project review's
  finding 20). A server names at most `wire::MAX_ENTITIES_PER_CLIENT` entities to one client
  at once (`ClientInterest::enter` refuses one more and remembers its key in `unnamed`,
  and the packer tries again when a handle is released: "Interest and the packer", the
  cap), a receiver's buffer holds that many slots, and the server releases a
  handle only once the client has staged the tombstone that released its slot; so a spawn
  the receiver has no slot for is a peer that broke the protocol, and it ends the
  connection (`EndReason::Protocol`).
- A tombstone by key. The packer sends an owed tombstone under the entity's key, not its
  handle, while no state sent under the entity's present handle is acknowledged
  (`EntityInterest::tombstone_by_key`): the client may then hold no handle for it, its spawn
  lost or still to arrive, or never sent because a region's document placed it, and a
  tombstone under a handle the client never recorded would be dropped as unknown and the
  entity would stand for good. The receiver never finds one malformed and stages it in
  every case, a resend too, as a despawn of that key: the hook's rule for a `Left`
  tombstone then settles an entity a load has placed since. To the receiver's tables it
  does what the same tombstone would under the handle the mirror holds for the key, or
  under the one a staged `Left` tombstone released for it. A handle the mirror holds is
  released, and its slot's generation advances; that handle, or else the released one, is
  recorded as released by this tombstone if it is `Left`, and forgotten if it is
  `Destroyed`; the key's interpolation slot is released. With neither handle the tables
  are as they were. On the server the tombstone travels in the packet ring under the
  handle the interest holds for the entity (`ClientInterest::owe` assigns one to an entity
  that had none), which is released at the tombstone's acknowledgement as any is, and an
  entity entering again waits for that: the old handle is released on both ends before the
  entity has a new one.
- Region changes arrive on the reliable channel, each stamped with the server tick it
  applies from, and the receiver puts each into the first frame it stages at or after that
  tick, once the change has arrived, in channel order. When one frame would hold two
  changes of one region (an `Irrelevant` and a `Relevant` both pending when a packet
  arrives), it stages a frame for the packet's tick holding only the changes before the
  second, and drops the packet unacknowledged: the second change goes into the next frame,
  and the fold applies the pair as an unload then a load. A full frame drops every pending
  change stamped at or before its tick, which it subsumes. A failure the server stamped and
  a time scale travel and wait the same way, into `StagedFrame::failures` and
  `StagedFrame::time_scale` of the first frame staged at or after their tick.
- `PacketSequence` wraps at sixteen bits; `after` is the wrapping difference being positive
  and below 32768, so two sequences in play are less than that apart. `AckField { latest,
  bits }` acknowledges `latest` and, for bit `n` set, `latest - (n + 1)`, a window of 32
  before it; `covers` says so. `TickHeader { sequence, tick, ack }` begins every packet:
  `tick` is the server tick the rows are no newer than, or on a client the newest input
  tick carried. Every entity entry a server packet carries names its handle; a spawn and a
  move name a region as well, and a row names none ("Quantisation"). `TickHeader::ack` is `None` until the
  sender has received a packet, since a field always acknowledges its `latest`; a
  receiver acknowledges only packets it staged. The field is built one staged packet at a
  time (`AckField::received`): the first gives `latest` and no bits; a sequence after
  `latest` becomes `latest`, the bits shifted by the distance with the old `latest` set
  among them (none kept past 32); one within the 32 behind sets its bit; any other is
  ignored. The bits so name only packets of the current lap: a field built from a set of
  every sequence ever received would, after 65536 packets, acknowledge a packet of this
  lap that was lost because the same sequence arrived a lap earlier.
- `PacketRing` keeps the last `capacity` (`DEFAULT_CAPACITY` 64) `PacketRecord`s in
  sequence order: `record` pushes and, when full, evicts and returns the oldest, treated as
  lost; `acknowledge(sequence)` takes the record if held; `expire(oldest_live)` takes every
  record before it, treated as lost. A record lists the entity states a packet carried,
  each with the tick it was packed at, and apart from them the tombstones, each as it
  was sent. An acknowledgement therefore advances exactly the entities a packet carried, and a
  loss re-queues exactly them.

**Interest and the packer** (architecture sections 9.3, 9.4 and 14)

- `ClientInterest` is everything the server keeps per connected client. `enter(key)` makes
  an entity relevant: a handle from `handles` and an `EntityInterest` with `acked: None`,
  so the entity is sent whole until one state of it is acknowledged, then by the rows
  changed since `acked`, less what the packer's configuration leaves out of an unclaimed
  entity's updates (D204). An entity the receiving player has claimed (`set_claimed`) is sent
  whole in every packet that carries it (section 9.4: every simulation-read field at full
  precision on each update), whatever `acked` says; `sends_whole` says which. `leave(key,
  tombstone)` owes the client that `lactose_net_api::Tombstone`, with its region, tick and
  cause, which the packer sends as it is (for a key held `unnamed` it assigns the handle
  that carries the tombstone, as `owe` does, and so can fail as `assign` does); the entity
  stays until the tombstone is
  acknowledged, then is forgotten and its handle released, so the client's mirror releases
  the same slot at the same point. A tombstone already owed is kept, unless it is `Left`
  and the new one `Destroyed`, which replaces it (see "Region leave" below). An entity entered again while its tombstone is owed is marked
  `reentering` and keeps its old handle until the tombstone is acknowledged, then re-enters
  under a new one: the client released the old handle when it staged the tombstone, so
  cancelling the tombstone instead would leave the two tables apart. `set_claimed` and
  `resend_whole(key)` void what was acknowledged of the entity, including every record
  already in the ring, so a late acknowledgement of an earlier packet never marks it
  acknowledged again. `sent(record)` records a packet: each entity and tombstone it carried
  is in flight in it and its priority resets. `acknowledge(ack)` applies the peer's field:
  every packet it covers is taken from the ring and each entity it carried advances `acked`
  to the carried tick if newer and clears `in_flight` if it names that packet; a tombstone
  it carried releases the handle if it is the one still owed; records older than `latest - 32`
  are expired and their entities' `in_flight` cleared, so they are sent again.
  `resync(tick, regions, entities)` is the server's side of a full frame's cut, in one
  call that cannot be put in a wrong order: the handles, the ring and `unnamed` start
  over, `epoch` goes up by one, the regions become exactly `regions`, each stamped `tick`,
  open and not ready, with every set of departures ended, and the entities become exactly
  `entities`, each with the claim given, under a fresh handle assigned in the order
  given, with `acked` at `tick`, the tick of the full frame that carries each of them
  whole. What the interest held before is gone, a tombstone owed included: the frame
  replaces what the client holds, so an entity it does not name is one the client does
  not have. Past the cap the first `MAX_ENTITIES_PER_CLIENT` given are named and the rest
  are held `unnamed`. `Priority` accumulates each frame from distance and staleness (the weights are
  `net`'s) and resets when the entity is sent, so an entity starved by the cap rises until
  it goes.
- The packer keeps a mirror of every replicated row of every relevant region, built from
  the first (full) `StagingFrame` and every later one: rows replace, `Despawned` removes
  the entity's rows, `Removed` of a replicated component drops that row, `Moved` re-homes;
  a full frame replaces the mirror outright, since it carries no structural entries and an
  entity despawned in the gap would otherwise stay and be resent as a spawn on the resync.
  Whole sends when an entity enters, resends of lost rows that have not changed since, and
  the every-field updates of claimed entities all read the mirror; a delta frame holds only
  changed rows and is never enough on its own. A `Removed` entry becomes
  `StagedFrame::removed` for every client to whom the entity is relevant, and a `Despawned`
  entry the tombstone. The mirror also keeps, for each entity, the set of its unreplicated
  transient components from `StagingFrame::transient` (D141): an entity it first meets has
  none until a frame states one, `Despawned` forgets the set with the entity, and a frame's
  structural entries apply before its statements.
- What a packet carries for each entity of the client's set: the tombstone, if one is owed,
  and nothing else of it; else, while nothing of it is acknowledged, a whole send: every
  replicated component from the mirror as a spawn, with a statement of its transient
  components (`StagedFrame::transient`, the empty set for an entity that has none) when the
  receiving player has it claimed, beside a move to the region it resides in, since the
  hook's upsert of a live entity does not move it, and a removal of every replicated
  component the mirror records as removed from it, since the upsert removes nothing and the
  client may still hold one (review r1, B1: a removal not yet acknowledged when a move
  between named regions, a claim or a resend puts the entity back on this path would
  otherwise stay on the client until a full frame); else, for a claimed entity, an exact row
  of every replicated component it has, a statement of its transient components and the
  components removed since its `acked` tick, in every packet, so a frame that holds an exact
  row of an entity holds every replicated component the server's entity has at the frame's
  tick; else the rows changed and the components removed since its `acked` tick, if any, less
  each row of a component the packer's configuration leaves out of an unclaimed entity's
  updates, unless the entity gained that component since the tick (D204): a change of such a
  row's value alone is not sent and makes no entity due, and a whole send carries the row. A
  row is sent stamped with the tick of the gathered frame that last changed it. The mirror
  keeps each removed component until the entity has a row of it again or is despawned.
- The cap. `enter` fails with `ResourceExhausted` for one entity more than
  `wire::MAX_ENTITIES_PER_CLIENT` and records the key in `unnamed`: the client may hold the
  entity all the same, placed by a region's document, and is then owed its end. `leave`
  for a key in `unnamed` owes the tombstone under a handle assigned for it, by key ("Rule
  3"), and takes the key out; a tombstone takes no place under the cap, since it names
  nothing the client keeps. `settle` records an entity it cannot enter the same way and
  does not fail for the cap. The packer enters the keys of `unnamed` that reside in an
  open region as handles come free, in ascending key order, and gives `leave` a key whose
  region leaves the client's relevance, or that moves to a region not open to it, as it
  does a named entity: the tombstone, by key, names the region the server has the entity
  in, and the client's copy may stand in another. Dropped from the set instead, a key
  whose entity moved between two open regions while it was unnamed stood on the client
  for good once the second left: the unload takes nothing the client holds elsewhere
  (the second review of milestone 4's facade). So a
  server past the cap still converges: what is unnamed is stale on the client, as old as
  its region's document, never a ghost. Without `unnamed` an entity refused at the cap and
  then destroyed stood on the client for good (review S7 of milestone 4's facade).
- `regions` is the client's `RegionInterest`: the regions relevant to it under
  `RelevancePolicy` (region membership within `radius` regions of the player's; the set of
  entities relevant everywhere that milestone 1 named went with D200, since no row of
  milestone 4 fills it), each with the stamp of its current relevance, whether it is open to the
  packer, and whether the client has acknowledged it. A region entering is sent as a
  `RegionRelevance` on the reliable channel, stamped with the tick its document was cut at;
  the packer names no entity of it (no spawn, row or move into it) until the region opens,
  and then every entity residing in it enters. "What opens a region" states when: at the
  client's acknowledgement, not at the message's delivery, and for a full frame's regions
  with the frame. With the receiver's rule for region changes, a frame outside a full frame
  names an entity in a region only if the client has loaded that region from the document
  the packer holds it under, and has said so.
- Region leave. A region leaving is sent as `Irrelevant`, stamped with the tick it leaves
  at. If it was open (`RegionLeft::Open`), every entity of the client's set residing in it
  leaves with a `Left` tombstone naming that region at that tick (D121, the decision on
  region leave, and its addendum). If it had not opened (`RegionLeft::Unopened`), no
  tombstone is owed at the leave: the packer named none of its entities under this
  relevance, and the client's unload takes what its load placed.
  The unload despawns them on the client; the tombstones release their handles and slots on
  both ends, which nothing else does; and when the step that pops the frames folds a
  region's `Relevant` and then `Irrelevant` into no load, the tombstone takes out an entity
  the frames moved into the region, which resides in the region it came from and would
  otherwise stay there in both client worlds until a full frame. A `Despawned` entry is a
  `Destroyed` tombstone naming the region the entity was destroyed in. A later tombstone of
  the entity replaces a `Left` one still owed, and the acknowledgement of a packet carrying
  the replaced one releases nothing (review r2, N1); with the moves below, an owed `Left`
  tombstone names the region the server has the entity in. The hook skips a `Left` tombstone
  of an entity residing in the region it names (`crates/net-api/README.md`, "The staged
  frame"), which settles the entity: that region's unload is still to come, or the packer
  names the region and the entity enters again; a load of the region after the entity left
  holds the entity with its cooked rows, which the stream never sends and a despawn would
  lose (review r1, B2). An entity destroyed, or moved to a region the client does not hold,
  before the server saw its `Left` tombstone acknowledged is despawned even where the hook
  kept it, since the receiver stages the later tombstone under the key the `Left` one
  released.
- Moves. A region the packer may name is one open to the client ("What opens a region").
  An entity of the client's set that owes no tombstone, moving from a region the
  packer may name into one it may not, leaves with a `Left` tombstone at the move's tick
  naming the region it moved into, so the hook, which finds the entity in the region it
  left, despawns it; one moving between two regions the packer names is sent whole beside
  its move (`resend_whole`), since the client may not hold it to move: the step that applies
  the move may unload the region it left first. An entity that owes a tombstone, re-entering
  or not, leaves again at every move with a `Left` tombstone naming the region it moved
  into, which replaces an owed `Left` one (an owed `Destroyed` one is kept), and enters that
  region if the packer names it, its whole send and move following the tombstone's
  acknowledgement (review r2, N1 and N2; review r3, N5). Any other entity moving into a
  region the packer names enters. The invariant these rules keep: an owed `Left` tombstone
  names the region the server has the entity in, at every tick. A region leave names the
  region left, where the entity resides; a move out of the client's set names the region
  moved into; a move of an entity owing a tombstone, held (re-entering) or not, into a named
  region or an unnameable one, names the region moved into; a region named again moves
  nothing, and a resync starts the interest over; a destruction replaces it with a
  `Destroyed` tombstone. The model packer asserts the invariant every tick (`tests/common`).
  With it, a client that kept the entity for an earlier tombstone and holds it in the region
  the entity came back to skips the new one too, and despawns it where the entity is not.
  An entity a set of departures holds is outside these rules while the set stands: it
  enters nowhere and nothing of it is sent, and a tombstone it owes still follows it at
  every move, unsent, so the invariant holds when the set ends ("What leaves a region
  before it opens").
- With these rules and the two sections below, the client converges to the server's relevant
  regions under region toggling, loss, reordering, joins, resyncs, claims, a store that
  answers late, and regions that flap while their entities change, depart and come back
  (`tests/replication.rs`, `tests/readiness.rs`, `tests/departures.rs`, `tests/clumps.rs`),
  and every cooked entity the server has in a region keeps its unreplicated rows on the
  client unless its departure reached the client, or one step of the client pops both its
  move into the region and the leave of the region it moved from: that step's unload takes
  it before the hook could move it, and the whole send beside the move brings back its
  replicated components alone. Milestone 1 left one case open here: an entity a region's
  load placed on the client, for which the client holds no handle, stood until the region
  unloaded or a full frame came if the server destroyed it or moved it away. It is closed
  (D200). A tombstone names the key while no state under the entity's present handle is
  acknowledged, and what left a region between its document's cut and its opening is kept
  and settled at the opening. What is left is of the client's step, not of the packer:
  - A load naming a key still live elsewhere on the client is refused, and the client asks
    for a resync. The models reach it by two orders and count each apart from every other
    refusal, of which there is none: an entity moves from an open region into one sent in
    the same tick, so that the region's document holds it and its `Left` tombstone travels
    beside the `Relevant`, and a store that answers at once loads in the step that pops
    both, before the hook applies the tombstone; and two documents of different stamps
    place one entity, a full frame's that the client holds back for its store and a later
    region's that the entity moved into meanwhile. Each costs one resync, and a client
    counts it as any refusal (D201; `crates/app/README.md`, *Every refusal counts*).
  - A step that pops several frames applies an entry of an earlier one after the step's
    loads. `crates/net-api/README.md`, "A step that pops several frames", states the rule
    that keeps such an entry from raising a ghost or overwriting what a newer document
    placed, and the hooks of both client worlds keep it.
  - A proxy a prediction system moved into a region the packer has not named is despawned
    by the `Left` tombstone naming that region, as the replicated world's copy is, since
    `lactose-predict`'s hook compares the tombstone's region with where the proxy resided
    after the frames last placed it (`StagedRegion`, D122's addendum) as well as where it
    resides; a row a region's load placed, before the packer names the region again, is
    still settled by where it resides, so one a prediction system moved into the region a
    later `Left` tombstone names is kept (`lactose-predict`'s accepted residual).
- What this costs, accepted: a spawn or a move into a region that the step popping it folds
  into no load (its `Relevant` and `Irrelevant` together, or a full frame's unload) is left
  out by the hook of either world, since a later frame of the step changes the region; it
  happens under region toggling and is harmless, since the region's own changes settle the
  entity, and it is logged at debug. A claimed entity whose region leaves the client's set
  gets a tombstone, which `lactose-predict` reconciles as its destruction
  (`Fact::Destroyed`). So does a claimed entity that moves into a region the packer may not
  name yet (an object the player claimed crossing into a region the client has not
  acknowledged; the player's own character is held at the border of a region that is not
  ready, milestone 4's plan,
  decision 5.9): the prediction world destroys it until the region opens, which is the
  client's load and its acknowledgement, and the claimed re-entry spawn re-creates it from
  its replicated components (review r2, N3). An entity of a set of departures is not shown
  where it went until the set ends, which for a client whose store answers `Pending` has no
  bound but the region's leave or a full frame. A cooked entity whose departure reached
  the client (a `Left` tombstone naming a region other than the one the client holds it in,
  staged and applied) comes back, when it returns to a region the packer names, by its
  re-entry spawn with its replicated components alone; its unreplicated cooked rows return
  with its region's next load or a full frame. That includes an entity re-entering under an
  owed `Left` tombstone that moves between two named regions before the server sees the
  tombstone acknowledged, which a client holding it in the old region despawns. One that
  moves out and back before the client stages its departure keeps them, since the tombstone
  owed names the region it came back to (review r3, N5).
- Whether a region is ready is `RegionInterest::is_ready`: set at the `ClientReady` that
  echoes the region's current stamp, cleared when the region leaves and at a full frame,
  and gone with the connection ("What opens a region"). It is the network's copy, which
  `lactose-net` reports as it changes; the hold itself moves simulation state and enters
  the server tick through `TickInput`'s readiness field (milestone 4's plan, decision 5.9).

**What opens a region** (milestone 4's plan, decisions 5.2 and 5.15; D200)

- `RegionInterest` holds a `RegionState { stamp, open, ready }` for each region relevant to
  one client. The stamp is the server tick the region's document was cut at, which its
  `Relevant` carries; for a region of a full frame it is the frame's tick. `open` is
  whether the packer may name the region's entities to the client, and `ready` whether the
  client has acknowledged the region under this stamp.
- A region enters in one of two ways. Outside a full frame, `send(region, stamp)` when its
  `Relevant` is queued: unopened, not ready, with an empty set of departures; `false`, and
  nothing changed, for a region relevant already. By a full frame,
  `ClientInterest::resync(tick, regions, entities)`: the frame's regions and no other,
  each stamped `tick`, open, and ready at none. A region the interest held that the frame
  does not hold (its document could not be cut, or it did not fit) is out of the interest
  from that call, named nothing of, and enters again as any region does.
- Outside a full frame a region opens, and becomes ready, at
  `acknowledge(ClientReady { region, tick })` with `tick` its current stamp, and at nothing
  else. Not at the delivery of its `Relevant`: a client whose store has not answered holds
  the document and has loaded nothing, and a spawn or a move into the region would be
  refused by its world and never sent again (the project review's finding 18). The outcome
  is `Opened(keys)`: every entity residing in the region that no set of departures holds
  enters, and each of `keys`, the region's set, is settled as the next section says.
- An acknowledgement that echoes another stamp answers a document the client no longer
  holds (the region left and came back, or a full frame restamped it); one for a region
  that is not relevant answers nothing; one for a region ready already repeats. Each is
  `Ignored` and adds no state, so a peer cannot grow the interest by what it sends.
- A full frame's regions are open with the frame: its spawns name their entities, and a
  client applies nothing of a full frame before every region of it has answered, documents
  and spawns together. They are ready at none of them until the client acknowledges each
  under the frame's tick (`Readied`), so a resync withdraws the readiness of every region.
  The server keeps no frame back for a client's load.
- A region stops being ready when it leaves and at a full frame, and a region that leaves
  and returns is not ready, and not open, until its new stamp is acknowledged. So `ready`
  is filled by an acknowledgement, pruned by a leave, a full frame and the connection's
  end, and dated by the stamp (the project review's finding 19).
- A client sends `ClientReady` once for each load, on the reliable channel, once the region
  is loaded in both of its worlds and its asset table is pinned; never for a region whose
  load failed or is still pending.
- The reliable channel's report of a delivery opens nothing. It ends the set of a region
  that left unopened, below, and gives back a place in the join budget.

**What leaves a region before it opens** (milestone 4's plan, decision 5.2; D200)

Outside a full frame a region's document is cut at one tick and the region opens at a later
one. In between the client holds, or will hold, what the document placed, and the packer
has named none of it. An entity the server destroys or moves out in that time is one the
client holds with no handle; left alone it would stand for good, and one that walked into
an open region would be spawned there and the load of the region it left then refused.

- **The set.** For each region sent and not open, `RegionInterest` keeps a `DepartureSet`
  from `send`: the keys of the entities that resided in the region at the stamp and have
  left it since, destroyed or moved. The packer calls `departed(key, from, since)` for
  every despawn and every move out of `from` it absorbs, where `since` is the tick since
  which the entity resided in `from`, its spawn's or its last move's, which the mirror
  keeps for each entity. The key joins every standing set of `from` whose stamp is not
  before `since`: every document that placed it. An entity that enters the region after the
  cut joins no set, and one that leaves and comes back stays in the set: it still counts as
  one that was there at the cut.
- **The order the packer keeps.** It calls `send(region, stamp)` when it has absorbed the
  gathered frame of `stamp` and before it absorbs a later one, so no departure after the
  cut is missed and none before it is counted. A document is therefore cut at a tick the
  packer knows before it moves on (`lactose-net`'s cut request).
- **Rule 1: silence.** While a set holds a key (`withholds`), the packer names nothing of
  that entity to that client, in whatever region the server now has it: no spawn, row,
  move, removal or tombstone, and it enters nowhere. That includes a tombstone the entity
  owed already under an older handle, from a region that flapped: it stays owed, follows
  the entity ("Moves"), and is sent when the set ends.
- **Rule 2: the opening.** `acknowledge` ends the set of the relevance it answers, and no
  other: a set of the same region whose leave is not yet delivered stands. (The "no
  other" is caution and no rule of convergence: the channel is ordered, so a client that
  answers a document has taken every earlier `Irrelevant` of the region, and the other
  sets belong to documents it has let go. It holds only while a region's messages are
  queued in the order of their stamps, which `lactose-net`'s rule for a document that
  arrives stale keeps. `departed`'s `since` is the same: without it a set only holds more
  keys, and what it guards is the bound below.) Each key of the
  ended set that no other set holds is settled (`ClientInterest::settle`): one that
  resides in an open region enters there and is sent whole beside its move; one that was
  destroyed is owed a `Destroyed` tombstone, and one that resides in a region not open to
  the client a `Left` tombstone naming that region, which "Moves" keeps true from then on.
  One that came back is a resident and enters with the others. One that another set holds
  waits for that set. An entity that owes a tombstone under an older handle and now enters
  is marked `reentering`: it enters once that tombstone is acknowledged, so the old handle
  is released on both ends before the entity has a new one.
- **Rule 3: the key.** A tombstone settled for an entity the interest held no state of is
  owed through `ClientInterest::owe`, which assigns a handle to carry it in the packet
  ring with nothing acknowledged, so it travels by key; so does the tombstone of any entity
  whose whole send is not yet acknowledged ("Handles and packets", a tombstone by key). A
  tombstone for an entity the client does not hold does nothing.
- **Rule 4: the end.** A set ends at its region's opening; at the report that the region's
  `Irrelevant` was delivered (`leave(region, message)` marks the set with the message, and
  `delivered(message)` ends it and returns its keys to settle); at a full frame, which
  names every entity it holds whole; and with the connection. A region that leaves
  unopened is owed no tombstone at its leave. Its set stands until the leave is delivered
  because a datagram can overtake a region change: an entity of the set named in an open
  region before the client had let go of the document would meet the load after all.
- **The bound.** A set is no larger than the number of entities its document placed. A
  client has one set for each region sent and unopened, and one for each leave of such a
  region not yet reported delivered. `wire::MAX_MESSAGES_IN_FLIGHT` bounds the leaves
  begun on the channel, not those queued behind them, which `wire::MAX_UNREPORTED_BYTES`
  alone bounds: a connection that reports nothing is ended at that cap or at
  `wire::UNREPORTED_STALL_SECONDS`, and its sets go with it.
- The model packer asserts every tick that no entity of a standing set is held under a
  handle it would send state by, and the model's link that no packet names one
  (`tests/common`).

**The interpolation buffer** (architecture sections 5.3 and 9.3)

- `InterpolationBuffer::split(capacity)` makes one buffer of `capacity` slots, allocating
  once, and hands out its one `InterpolationWriter` and an `InterpolationReader`, which
  clones. The writer is the network thread's; a reader is the `net-host` resource of section
  5.3 that the presentation schedule holds. The buffer never feeds a simulation row:
  `Replicated` rows get the same states through the staged frame.
- Each slot is a sequence lock over a ring of the `STATES_PER_SLOT` (8) newest states by
  tick, every word an atomic, so the lock needs no `unsafe`. The orderings, exactly: the
  writer stores the odd sequence (`Relaxed`), issues `fence(Release)`, stores the words
  (`Relaxed`), and stores the even sequence with `Release`; a reader loads the sequence
  with `Acquire`, loads the words with `Relaxed`, issues `fence(Acquire)`, and reloads the
  sequence, retrying when the first load was odd or the two differ. A first load left
  `Relaxed` admits torn reads (the first design review measured 3 to 84 per three-second
  aarch64 run); `Acquire` admits none in 2.3 billion. The slot's `generation` and `count`
  are words read inside that window, and `allocate` and `release` bump the sequence as
  `push` does. No mutex and no allocation on either side; a reader never observes a
  half-written ring, a writer is never delayed by readers, and readers never wait on one
  another. A reader whose sample overlaps a write of the slot spins until the write ends:
  a write stores at most the slot's 72 state words and its count, but a network thread
  preempted inside one stalls that slot's samples for as long as it is preempted.
  `InterpolationReader::retried_reads` counts the reads so retried, each once however long
  it spun, by every reader since the split, for `remote-upload-5k`'s rate: added to only by
  a retried read, with no ordering; and `InterpolationReader::bytes` is the slots'
  footprint, for the same file. Both retry paths, an odd first load and a reload that
  moved, are counted by unit tests; the stress test holds the count to at most one a read,
  and a writer racing one reader over 2,000,000 pushes to more than none.
- `allocate` takes the most recently released slot, else the next never-used, at a new
  generation (never zero, wrapping past `u32::MAX` to one), empty; `ResourceExhausted` when
  every slot is allocated. `push(slot, state)` keeps the eight newest states by tick: a
  state older than the oldest kept is dropped, one with the tick of a kept state replaces
  it, so arrival order does not matter. `release(slot)` makes the slot read as missing
  under the old generation from then on. `push` and `release` fail with `NotFound` for a
  stale or unallocated slot. Each state is the tick and the teleport tick packed in one
  word, the position's three scalars and the rotation's four, each as canonical bits
  widened to 64, and the phase with what it is of packed in one; the network thread hands
  the writer world-space values (the wire position dequantised plus the region origin).
- `ReceivedState::teleported` is the `Teleported` value of the entity's row (D119: the last
  tick the entity was placed without a sweep, zero for never), a tick rather than a flag so
  a teleport is told from its states whatever order they arrive in. `sample(slot, at)`:
  `Interpolated` when two kept states bracket `at` (the earlier's tick not after `at`, the
  later's after it), position by `Vec3::lerp` and rotation by `Quat::nlerp` with the
  parameter `(at - earlier.tick) / (later.tick - earlier.tick)`, `at` taken as `tick +
  fraction / 65536`; `Held` at the newest state when `at` is not before it (the entity's
  updates are late), at the oldest when `at` is before every kept state, and around a
  teleport: with `later.teleported` in `(earlier.tick, later.tick]`, at `earlier` while
  `at` is before `later.teleported` and at `later` from then on, so nothing blends across a
  teleport; `Missing` when the slot holds no state or `slot`'s generation is not the
  slot's, in which case the caller keeps what it showed last. `sample_batch(slots, at,
  out)` is `sample` for each `slots[i]` into `out[i]`, `out` at least as long, allocating
  nothing; the presentation schedule computes `at` from the client's clock, about three
  send intervals behind the server time of the states then arriving (D204).
- `ReceivedState::phase` is a `ReceivedPhase { of, phase }`: a cyclic phase in 2^32 units a
  cycle, wrapping, and what it is a phase of. Both are opaque here and the network thread's
  to fill from the entity's rows, by a parameter `lactose-net` is given; an entity with
  nothing cyclic carries `ReceivedPhase::NONE`. Where `sample` interpolates the transform,
  the phase advances from the earlier state's toward the later's by the same part of the
  way, the advance taken forward and as less than one cycle, in integers
  (`ReceivedPhase::toward`), so no float decides it and it is the same on every target.
  The limit: two states more than one cycle apart blend as if less than one had passed, so
  a cycle no longer than the gap between two updates of an entity plays at a wrong rate
  between them. An entity updated once a second, as a far one of a crowd is, shows it for
  any cycle of a second or less; what such an entity is sent is `lactose-net`'s and the
  game's to choose.
  Where the two states are phases of different things (`of` differs), and wherever the
  transform is held, the sample carries the phase of the state held, or of the earlier of
  the two: nothing blends across a change of what is playing. `Missing` carries `NONE`.
- The presentation schedule learns which slot to sample from the `RemoteSlot` rows (through
  extract or the renderer's slot table), not from a lookup by key: there is no key-to-slot
  directory to lock, and a reused slot reads as missing under the old value. A slot is
  about 590 bytes (nine words a state, eight states, a count, a generation and a
  sequence); five thousand remote entities are about 3 MB.

**Clock sync and control messages** (architecture sections 9.2, 9.3 and 14)

- `ClockEstimate` is what `net` publishes to the timer root: the server's tick now, the
  lead (half the round trip plus the jitter margin, in ticks under the replicated time
  scale), the rate adjustment clamped to `1000 ± MAX_RATE_ADJUST_THOUSANDTHS` (30, three
  percent), and `snap` when the drift exceeds what the catch-up cap can recover. The
  estimator is `net`'s; how the value reaches the timer root is `app`'s.
- Control messages (`JoinAccepted`, the full frame, a region's change, a failure the
  server stamped, the time scale; `ClientReady`, `ResyncRequest`) travel on the reliable
  ordered channel `lactose-net` builds over the transport's datagrams, whose rules and
  bytes are `wire`'s text. A full frame and an overlay exceed one datagram, so the channel
  fragments, and a server compresses each message first. A message's place is its
  `MessageSequence`, sixteen bits, wrapping; at most `wire::MAX_MESSAGES_IN_FLIGHT` are
  begun and unreported at once, and a sender keeps at most `wire::MAX_UNREPORTED_BYTES`
  queued, so two sequences in play are never half the range apart.
- The channel reports a message delivered to its sender when a receipt's `next` has passed
  it: the peer's consumer has then taken that message and every one before it. Two things
  wait on the report and nothing else does: the set of departures of a region that left
  unopened (`RegionInterest::delivered`), and a place in the join budget. A region's
  opening does not: it waits on `ClientReady`.
- `JoinAccepted { player, tick, entity }` is the first message a connection is sent and
  the full frame of the join it answers the second:
  the client builds its worlds at `tick`, so the full frame for `tick` is due at their
  first sync point; `player` is what the prediction world's hook and the input datagrams
  name; and `entity` is the player's own entity by origin key, as the session applier
  spawned or re-claimed it (D122), which the full frame names whole and claimed and
  `lactose-predict`'s `LocalPlayer::entity` takes. A server accepts no join that leaves its
  player without an entity. A connection that takes a held seat is answered as a join is,
  so a re-join names the entity again and needs no other message.
- `ClientReady { region, tick }` is the readiness acknowledgement; `tick` echoes the stamp
  of the `RegionRelevance` the client loaded the region from ("What opens a region").
  `ResyncRequest { tick, reason }` asks for a full frame, for an `AssetFailure` (the
  tick-stamped event of section 14, from `RegionLifecycle::take_asset_failures`),
  `BehindCatchUp` (section 11) or `Divergence`. `OverlayRequest` is named and not sent:
  no digest travels at milestone 4 (the plan's decision 5.2), so no client has one to
  answer, and its kind on the wire is reserved.
- `EndReason` is why one end closes a connection, sent as the connection's last datagrams,
  `wire::CLOSE_REPEATS` times and unacknowledged, before the transport's `disconnect`:
  `Left`, `SeatTaken`, `JoinEnded`, `Protocol`. A client told `SeatTaken` or `JoinEnded`
  does not reconnect by itself; one whose transport reports the connection over with no
  reason heard was cut off, and may.
- The sequencing of a join or a resync is the receiver rule above: no state packet staged
  from the request until the full frame, every packet of another epoch than the frame's
  dropped, the mirror and slots cleared at the full frame, the server's interest for the
  client replaced at the frame's cut.

## Not in this crate yet

- A control message that names another entity for a connected player. A join and a
  re-join name it in `JoinAccepted::entity`; no lane of milestone 4 changes a seated
  player's entity otherwise, so `Predictor::set_local` is called once a join.
- The packer and the receiver themselves: filling each packet by priority up to
  `SendBudget`, delta coding, the encoders and the parsers of `wire`'s text, the jitter
  window and the per-client input queue of `lactose_input::SampleHistory` windows, the
  reliable ordered channel, the clock-sync estimator, the region-origin table the packer
  subtracts and the receiver adds: `lactose-net`, milestone 4, whose facade names each.
  `tests/replication.rs`, `tests/readiness.rs`, `tests/departures.rs` and `tests/clumps.rs`
  hold models of the packer and the receiver that keep the rules above, which
  `lactose-net`'s must keep as well. A state datagram is staged as one frame and a client
  stages at most one for a tick, so what does not fit one datagram waits for a later tick's
  by its priority.
- The sender's rule for `substituted` (`crates/net-api/README.md`, "The staged frame"):
  every state datagram whose tick is at or after a substituted input tick of the receiving
  player, and less than `SUBSTITUTED_WINDOW_TICKS` after it, names it until an
  acknowledgement covers a datagram that named it, and none names it later. The owed ticks
  are kept per client, with what tells that a datagram that named each was acknowledged;
  every datagram from the first that named a tick names it until then, so no more than
  that first one need be recorded beside `PacketRecord`: `lactose-net`, milestone 4. The
  wire's form has a bit for every owed tick in every datagram, four bytes that
  `STATE_FIXED_BYTES_MAX` counts, so no budget defers one. The receiver rules above already
  give what it needs: a packet is acknowledged only once staged, and `AckField::covers` and
  the packet sequence are public.
- The interpolation of a scale: added to `ReceivedState` and the slot's words when
  presentation needs it, as the phase was.
- A digest in place of a region's overlay, the client's cache and `OverlayRequest`'s
  answer: no lane of milestone 4 builds them (the plan's decision 5.2).
- The server's hold of a player at a region boundary until `ClientReady`: `TickInput`'s
  readiness field in `lactose-sim` (milestone 4's plan, decision 5.9), with
  `RegionInterest::is_ready` as the network's copy.

## Proof for milestone 1

| What | How |
|---|---|
| Quantisation | `tests/quant.rs`: `quantise(dequantise(q)) == q` for positions over a sweep under the 64-bit scalar, ties away from zero; saturation at the `i32` and `i16` limits; NaN to zero; `q` and `-q` quantise alike, a component rounding to zero included; the rate at which one trip moves a uniform rotation measured (one unit per moving component, none in four components, at most one value in a thousand in three and one in ten thousand moving again), and the worst case found near half-unit boundaries, three components moved and settling only on a second trip; the zero, NaN and infinite quaternions to all-zero and back to `IDENTITY`; golden bits of `dequantise` for a small table. `tests/sour.rs` records the quantised and dequantised wire values of every entity of a replication under SOUR, whose architecture mode compares them between x86-64 and aarch64 |
| The handshake | `tests/handshake.rs`: the hash is xxh64 of the stated stream; golden `ProtocolHash` for the empty registry, a small one and the engine's own, pinned; adding a replicated, persistent or transient type, raising a version, changing a field's ID, offset, size, tag or kind each change it; adding a derived unreplicated type does not; the constants block changes it; `check` reports the first difference in field order and converts to `VersionMismatch`; `from_bytes(to_bytes(h)) == h` |
| Handles and packets | `tests/handles.rs`: a released slot is reused with the next generation and the old handle is stale, across the generation wrap; 65536 assignments then `ResourceExhausted`; `insert`'s refusals; a client mirror driven by the receiver rules equals the server's table after spawns and tombstones delivered in any order under loss, delay and duplication, a tombstone overtaking its spawn included, with the reordered spawn dropped and resent; `clear` at the full frame then its inserts, with a pre-resync handle naming nothing; a full frame overtaken by later deltas is staged first and the deltas dropped and resent; `after` and `covers` across the wrap; `AckField::received` one arrival at a time, across the wrap and at the window's edge, and over three laps of reordered, lossy arrivals equal to the field computed from absolute packet numbers; the ring evicts the oldest when full, `acknowledge` takes exactly one record, `expire` takes exactly the older ones. `tests/replication.rs`: a malformed packet (a row of another length, a row of an unknown handle, a spawn component of another length) changes nothing and is not acknowledged, and a claimed entity's rows are staged all or none; the model receiver stages a later tombstone under a handle a staged `Left` one released, ignores a resend of the staged one, and ignores the handle after a `Destroyed` tombstone, a spawn reusing its slot and a full frame |
| Interest | `tests/interest.rs`: `enter` sends whole until an acknowledgement; a claimed entity is whole in every packet; `acknowledge` advances exactly the carried entities and clears exactly the acknowledged `in_flight`; a lost, expired or evicted packet re-queues its entities; an acknowledged tombstone releases the handle and a re-entry waits for it; a later tombstone, `Left` or `Destroyed`, replaces an owed `Left` one, and the acknowledgement of the replaced one then releases nothing; a header with no field acknowledges nothing; `resend_whole` is not undone by an older acknowledgement; a resync clears and refills the client's handles. `tests/replication.rs`: the mirror after a sequence of gathered frames equals the server's replicated rows, a removed component gone, and a full gather replaces it with an entity despawned in the gap gone; every frame holding an exact row of an entity holds every replicated component the server's entity has at the frame's tick; the client world converges to the server's relevant regions under churn, loss, reordering, duplication, resyncs and claims, with a cooked region that flaps while its entities change, depart wherever a tombstone of them reaches the client and come back, with equal handle tables, a slot holding a state for every unclaimed entity and none for a claimed one, no region load refused and the hook skipping only spawns and moves refused with `NotFound`; an entity moved into a region made relevant and irrelevant again in one step leaves with the region, its `Left` tombstone applied; an entity moved out of a region that unloads in the same step arrives whole; two changes of one region due for one frame are staged in two; review r1's schedules: a removal beside a move between named regions, beside a claim, and lost before a move reaches the client (B1); a region flap over a cooked entity, staged in two frames, popped in one step and over separate steps, keeps the entity's unreplicated cooked row (B2); an entity destroyed while its `Left` tombstone is owed leaves no ghost; the model receiver acknowledges no lost packet after the sequence wraps (M8); review r2's schedules: an entity destroyed after the client's hook kept it for its `Left` tombstone, a reentering entity that moves on to a region the client does not hold, and an entity owing a tombstone that moves before its region is named again leave no ghost (N1, N2); review r3's schedules: a reentering entity, a held one and one the hook kept for its `Left` tombstone, each moving out to a region the client does not hold and back before the client stages anything, keep the cooked `Mover`, and a reentering entity moving into a named region owes a tombstone naming it (N5); in the convergence test, every cooked entity the server has in the cooked region and whose departure did not reach the client (no staged `Left` tombstone naming the region the server had it in when its packet was sent) has `Mover` on the client, and the model packer asserts every tick that an owed `Left` tombstone names the region the server has the entity in (N6) |
| The interpolation buffer | `tests/interpolation.rs`: a stress test with words derived from one counter, one writer and three readers, sampling single and batched while slots are reallocated: every sample is a state that was pushed, never a mix, with the stated orderings, and the same at 150 pushes for Miri, whose weak-memory emulation gives torn samples there for a reader's first load left `Relaxed` and for its `Acquire` fence dropped (review r1, M3), which the hardware variant misses; `sample` cases: bracketed, held newest, held oldest, held on either side of a teleport by `teleported`, missing after release and under a stale generation; a push older than the ring is dropped and an equal tick replaces; out-of-order pushes give the same ring; `sample_batch` equals `sample` per slot, and a reader no write overlaps counts no retry. `tests/interpolation_alloc.rs`: `sample` and `sample_batch` allocate nothing, counted by the tagged global allocator. `src/models.rs` (`cargo test -p lactose-net-host --features loom --release`): the shipped slot functions (`reset`, `push`, `read` of `src/seqlock.rs`) over loom's atomics at a ring of two states of two words, a writer against a reader reading twice at preemption bound 2: across the ring's wrap, across a release, a reallocation and a push, and across a push at the ring's front and one past it, every read equals the slot's contents after one of the writes, never older than the read before it; the same three models with each of the four orderings weakened in turn (the writer's `fence(Release)` and even-sequence `Release`, the reader's first `Acquire` and its `fence(Acquire)`) find a torn read. `src/seqlock.rs`: a read counts each retry, by a first load that reads a write in progress; each of the four orderings occurs at one site, and no other ordering stronger than `Relaxed` occurs, counted over the calls of `reset`, `push`, `read` and `generation` on one thread and over the sites in the code, the reader's retry paths included |
| The transport | `tests/consumers.rs`: the loopback sketch under the trait's contract, by the conformance suite: event order per connection, the size limit, `NotFound` after `disconnect`, `rtt` zero |

## Proof for milestone 4's additions

| What | How |
|---|---|
| The suite | `tests/consumers.rs`: each check of `conformance` over the loopback sketch of many clients, whose `poll` takes its time as a parameter; `refuses_a_dial` over a pair made to refuse; `run` over a link that loses every datagram and says so, which holds what arrives to the contract and expects no arrival, and over the same link saying it loses nothing, which fails; and `run` over five loopbacks wrong in one way each (a close that drops what was sent before it, a server's close nobody hears, a server that crosses its connections, a server whose close of one connection ends them all, one whose close mutes the others), each of which fails at the check that names it |
| What opens a region | `tests/interest.rs`: a region sent opens and is ready at the acknowledgement of its stamp alone; one that leaves and returns is ready at none until acknowledged again; a full frame replaces the regions by its own, readies none, ends every set and counts one epoch. `tests/readiness.rs`, over the model packer, the model receiver and a real client world whose store answers `Pending` for a seeded number of ticks: a region opens at the acknowledgement and not at the delivery, and nothing is named in it before (finding 18); a full frame and every frame behind it wait for its regions; an acknowledgement of another stamp or of no relevant region changes nothing, and one in flight does not open the region sent again; a `Relevant` kept for its store is cancelled by a full frame |
| What leaves a region before it opens | `tests/interest.rs`: an entity joins the sets of the documents that placed it and stays; a set of a region that left unopened stands until its leave is delivered; what an entity of a set that ended is sent; one settled while a tombstone is owed under its handle re-enters after it. `tests/readiness.rs`: what left is settled at the opening, and at the delivery of the leave of a region that never opened. `tests/departures.rs`, each order the plan's reviewer found, written out: a tombstone that must name a key; an entity two documents placed; a full frame held back with a region that left and returned behind it; the two orders of a load refused for an entity the client still holds, each one resync |
| The whole, under seeds | `tests/readiness.rs`: 64 short runs with regions that flap and stores that answer up to five ticks late, half over a link that loses, delays and reorders, and three long runs with churn, loss, resyncs and late loads; `tests/replication.rs` as at milestone 1 with the new rules. Each run ends with the client equal to the server, each relevant region's asset table equal too, no entity of a standing set named, and no load refused but for an entity the client still held. The entries the hook refused on the way are counted apart from convergence |
| Full frames and late documents (D200's fix round) | `tests/full_frames.rs`, 48 seeds a test over the same model with a document reaching the packer up to nine ticks after its cut and a full frame waiting up to eight for its place; each rule is a field a test unsets, and the test beside it asserts that some run then fails: a document that arrives stale is dropped; a request while a full frame is awaited is dropped; a second full frame in flight, and a gather that starts over under a joined client, are survived by the epoch and not without it; a table replaced after a cut waits behind the document and does not overtake it; a packer that carries ten to sixty hundredths of what is owed converges with every delay at once; 300 seeds more converge with the refused entries counted. By hand: a predicted spawn is staged under its `NetId` with its origin and named by the origin after; a packet of another epoch is dropped and not acknowledged, and a full frame moves the epoch. The second review's rules the same way, each beside a run without it: the first request after a join is cut at once, where a spacing that counts the join's frame leaves the client standing four seconds, and a client that asks without end is cut one frame a spacing; a connection whose request waits is sent its state datagrams, where a silent one starves the clock, and a request that crosses a gather's frame silences nobody; frames dropped unread ask once the session reads again, no frame while a window is held for ten minutes and one when it is let go, where asking at the drop asks in a loop; a key held unnamed whose region leaves is given to `leave`, by hand and over 200 runs with the cap at five, where dropping it keeps a ghost in some; a full frame too large for its message is cut again without its farthest region, at most as often as allowed and the last time of the player's own region alone, and a connection whose own region does not fit ends at the bound. Of the third review: a gather's frame answers a request that waits, at once, and does not count for the next, each rule beside a run without it; a gather's frame read after frames were dropped unread leaves nothing to ask for, where a request owed whatever was staged costs a frame; and 150 of that review's runs with frames cut again under every kind of change at once, which found two faults of the model (a region changed more than once behind a frame cut again, which entered, left and entered in the tick the frame was queued; a connection ended for size while a run settles) and none of the rules |
| The resend clock and the receipt | `tests/channel.rs`, a model of `wire`'s text for one message under a join budget: no fragment is sent twice on a link that loses nothing, at any round trip from none to 100 ms, and a delay of the round trip alone sends each three times over a loopback; the sender's estimate settles between the round trip and that with the receipt interval; the largest message arrives under loss without the receiver standing still; a receipt that leaves out the message `next` names never finishes a message of 47 fragments; the text's example receipt is its fourteen bytes; and a receipt of everything a receiver may hold is at most `RECEIPT_BYTES_MAX`. Of the second review: a round trip of 450 ms, longer than the first delay, is learnt and no fragment in ten is sent twice, where a measure of the fragments sent once alone learns nothing and sends nearly all of them twice; a link that slows from 50 to 250 ms is followed, and one that recovers is followed back down; and under a loss of half the estimate reads long and the cap bounds it |
| A step that pops several frames | `tests/departures.rs`, over frames built by hand, in a replicated world and in a prediction world, each with the hook it ships with: a spawn and a move into a region a later frame of the step takes out leave no ghost; a frame before a full frame of the same step writes nothing, nor does one that names a region the full frame alone takes out, which is left out and not refused, its predicted key unbound; a row and a tombstone of an earlier frame do not reach what a later frame of the step loaded. Each case runs with every frame popped in its own step and with all popped in one, and the two worlds are equal, with no entry refused and no full frame asked for. `tests/clumps.rs`, over the model: a client whose frames wait unread up to fourteen ticks at a time and are then popped in one step, over both worlds, with churn, claims, predicted spawns and their binds, moves, regions that flap, full frames, loss, and stores and documents that answer late, in half the runs a prediction world that runs ahead of the server, and in a quarter a server that puts an entity claimed for the player in each region it opens, releases it a tick later and ends, moves or writes it the tick after; and, in runs of their own, a server that hands an entity through two regions it opens a tick apart and then releases it, to a client that reads the last of it in one step; each run ends with the client equal to the server, its claims and its binds too, and a prediction world makes corrections through such steps all the while. Seeds are named that are red without the rule of `lactose-predict` for a tombstone from before a full frame of the step (336, 366, 462, 482, 558), without the one for a statement of a tick older than the region's load (11, 43, 95, 103, 131) and without the one for a release its own step went on from (41, 273, 641, 661) or of an entity whose claim the step left out (453) or in the last frame of a step replayed (738), or of an entity handed through two regions, of which an earlier step kept something (491, 551), one more is red where the model packer holds a region's asset table behind a document that a full frame of the same tick replaced (3697), and 1,000 seeds of each script over each world run by hand. Frames that wait longer than the predictor's ring is deep make it ask for a full frame, once, which the model sends. The orders of the row "What leaves a region before it opens" run over both worlds too |
| Stamped failures | `tests/failures.rs`, over the model packer, the model receiver and a real client world: a failure that arrives in time enters in the frame and the step of its tick; one six ticks late enters once, in the next frame staged, under the server's tick; of failures stamped on both sides of a full frame's cut, that frame carries none, those at or before its tick are never carried and those after it follow in the order stamped |
| A client's entities | `tests/interest.rs`: `enter` refuses the entity past `MAX_ENTITIES_PER_CLIENT`, changes nothing else and remembers the key; an entity so refused is owed its end by key when it is destroyed or leaves, is named when a handle comes free, and a full frame past the cap names the first it is given and holds the rest. `src/lib.rs` and `src/wire.rs` assert the cap is no more than the handles a connection has, and the other relations between the caps of `wire` |
| The phase | `tests/interpolation.rs`: a phase blends forward between two states of the same thing, across the wrap, and nothing blends across a change of what it is of; the stress test derives the phase's word from its counter as it does the others, so a sample torn in that word is caught |
