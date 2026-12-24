//! The wire of milestone 4 (architecture section 9; milestone 4's plan, decisions 5.2, 5.7
//! and 5.8): every named cap, every datagram and message kind, and the byte form of every
//! wire type, field by field with its bound. `lactose-net` writes the encoders and the
//! parsers to this text and its harness mutates what this text allows; nothing here
//! encodes or parses.
//!
//! # Rules every parser keeps
//!
//! - Integers are little-endian. A `Tick` is a `u32`, a `RegionId`, a `NetId`, a
//!   `ComponentKey` and an asset ID a `u64`, a `PlayerId` a `u32`, an `EntityHandle` its
//!   index then its generation, a `u16` each.
//! - A parser never panics, never reads past its datagram or its message, and never
//!   allocates for a count before it has checked the count against the bytes that remain:
//!   every list entry below has a least size, and a count that could not fit in what is
//!   left is a parse error. So no allocation exceeds a constant times the length of the
//!   datagram or the message that sized it, and a message is at most
//!   [`MAX_EXPANDED_MESSAGE_BYTES`].
//! - A reserved bit that is set, a tag that is not listed, a `NetId` of zero, a length a
//!   component's registered size contradicts, and bytes left over after the last field are
//!   each a parse error.
//! - A datagram that fails to parse is dropped whole, changes nothing, is not acknowledged
//!   and is counted. A reliable message that fails to parse, a cap of this module
//!   exceeded, and a spawn the receiver has no slot for end the connection with
//!   [`EndReason::Protocol`](crate::message::EndReason::Protocol): the channel is ordered,
//!   so nothing after a message that cannot be read can be applied.
//!
//! # A key
//!
//! A `StableKey` is a tag byte, then: `0`, a `NetId` (9 bytes in all); `1`, a
//! `PredictionKey` as its player, its input tick and its ordinal, a `u32` each (13 bytes).
//! A `Placeholder` never travels.
//!
//! # The engine's own transport
//!
//! What `lactose-net`'s UDP transport puts in one UDP payload, of at most
//! [`MAX_DATAGRAM_BYTES`](crate::transport::MAX_DATAGRAM_BYTES) +
//! [`TRANSPORT_HEADROOM_BYTES`]. Another backend defines its own; nothing above
//! [`Transport`](crate::transport::Transport) reads these.
//!
//! | First byte | Name, direction | After it | Bound |
//! |---|---|---|---|
//! | `0x01` | hello, to the server | nonce `u64`; zeroes | exactly [`HELLO_BYTES`], or dropped unanswered |
//! | `0x02` | cookie, to the client | the nonce; the cookie, [`COOKIE_BYTES`] | exactly [`COOKIE_REPLY_BYTES`] |
//! | `0x03` | connect, to the server | the nonce; the cookie; the `Handshake`, 24 bytes; credential length `u8`; the credential | the length at most [`MAX_CREDENTIAL_BYTES`]; at most [`CONNECT_BYTES_MAX`] |
//! | `0x04` | accept, to the client | the nonce; the connection token `u64` | exactly 17 |
//! | `0x05` | refuse, to the client | the nonce; reason `u8`: `1` mismatch, then the server's `Handshake`; `2` full; `3` the address is full | 10 or 34 |
//! | `0x06` | data, both ways | the token; a datagram of the wire above | 1 to `MAX_DATAGRAM_BYTES` after the token |
//! | `0x07` | close, both ways | the token | exactly 9 |
//!
//! - The server keeps nothing for an address before a connect returns its cookie. The
//!   cookie is HMAC-SHA-256, under a key the server draws from its source of randomness
//!   when it starts, over the sender's address (sixteen address bytes, an IPv4 address
//!   mapped, then the port) and a count of [`COOKIE_SECONDS`] since the server started; a
//!   connect is honoured under the current count and the one before, compared in constant
//!   time. A connect with another cookie is dropped unanswered.
//! - Before the cookie returns the server sends only the cookie reply, which is no larger
//!   than the hello it answers. A refusal answers a connect, which is larger than it.
//! - A connect the server accepts creates the connection and draws its token from the
//!   source of randomness. A connect repeated for a connection that exists (the same
//!   address and nonce) is answered with the same accept and creates nothing. For this
//!   backend the credential is the sixteen bytes of the
//!   [`PlayerKey`](crate::transport::PlayerKey), and a connect with another length is
//!   dropped.
//! - Data and close from a connection's address without its token change nothing and are
//!   counted. `disconnect` sends close [`CLOSE_REPEATS`] times and forgets the connection;
//!   the peer reports `Remote` at the first it hears, and `TimedOut` after
//!   [`CONNECTION_TIMEOUT`](crate::transport::CONNECTION_TIMEOUT) of silence if it hears
//!   none. The wire above sends at least one datagram each way every
//!   [`IDLE_RECEIPT_MILLIS`] (state and input every send interval while both ends tick, a
//!   receipt from an end that has sent nothing else), so the transport has no keep-alive
//!   of its own.
//!
//! # The datagrams above the transport
//!
//! Each is at most `MAX_DATAGRAM_BYTES` and begins with its kind.
//!
//! **State, [`DATAGRAM_STATE`], to the client.** One per send interval, staged whole as
//! one `StagedFrame` or dropped whole.
//!
//! | Field | Form | Bound |
//! |---|---|---|
//! | header | `TickHeader`: sequence `u16`; tick `u32`; flag `u8`; if the flag is `1`, the `AckField` of the input datagrams received, latest `u16` then bits `u32` | the flag `0` or `1` |
//! | applied input | `u32`: the newest input tick of the receiving player the server has applied (`StagedFrame::acked_input`) | |
//! | margin | `i8`: by how many ticks the newest sample received was ahead of the tick that will consume it, clamped; what the client's clock estimator steers its lead by | |
//! | held | `u8`: milliseconds from the arrival of the acknowledged input datagram to this send, saturating; taken off the round trip | |
//! | substituted | count `u8`, then a `u32` each: the input ticks substituted and not yet acknowledged, oldest first; a server keeps the newest [`MAX_SUBSTITUTED_OWED`] and forgets older ones | at most [`MAX_SUBSTITUTED_TICKS`] |
//! | sections | until the datagram ends: tag `u8`, count `u16`, the entries | each tag at most once, in ascending order |
//!
//! | Section | Entry | Least size |
//! |---|---|---|
//! | `1` spawns | handle; key; region; flags `u8` (bit 0 claimed, bit 1 a predicted origin follows as a `PredictionKey`); component count `u8`; each component as below | 23 |
//! | `2` moves | handle; the region the entity resides in now | 12 |
//! | `3` removals | handle; component key | 12 |
//! | `4` rows | handle; the component as below; the tick of the gathered frame that last changed the row, `u32` | 17 |
//! | `5` tombstones by handle | handle; region; tick; cause `u8`: `1` destroyed, `2` left | 17 |
//! | `6` tombstones by key | key; region; tick; cause | 22 |
//! | `7` transient statements | handle; count `u8`; each component key | 5 |
//!
//! A component is its key, a form byte, and its value. Form `0` is exact: the
//! component's bytes as the registry lays them out, whose length the registry gives, so
//! the wire carries none; every component of an entity the receiving player has claimed,
//! and every component but the one that holds the transform, travels so, and such a row
//! is staged exact. Form `1` is the quantised transform of an entity the receiving player
//! has not claimed: a `QuantisedPosition` relative to the origin of the entity's region at
//! the datagram's tick, three `i32`; a `QuantisedRotation`, four `i16`; then the
//! component's remaining bytes in layout order. Which component holds the transform, and
//! where its translation and rotation lie, is a parameter of both ends that the protocol
//! hash covers through the registry. A key the registry lacks or holds as unreplicated is
//! a parse error, since its length is then unknown.
//!
//! A spawn's handle must be free in the receiver's mirror or name the same key, and a row,
//! a move, a removal and a statement must name a handle the mirror holds, counting the
//! datagram's own spawns: otherwise the datagram is malformed. A tombstone under a handle
//! the mirror does not hold, and that no staged `Left` tombstone released, is skipped and
//! counted. A tombstone by key is never malformed.
//!
//! **Input, [`DATAGRAM_INPUT`], to the server.** One per send interval.
//!
//! | Field | Form | Bound |
//! |---|---|---|
//! | header | `TickHeader`, as above: the tick is the newest input tick carried, the field acknowledges state datagrams | |
//! | samples | count `u8`, then each sample as `PlayerInput::to_sample_bytes`, newest first, for consecutive ticks down from the header's | 1 to `lactose_input::REDUNDANT_SAMPLES` |
//!
//! Every sample is validated as `lactose-input` validates a received image; one that
//! fails makes the datagram malformed.
//!
//! **Fragment, [`DATAGRAM_FRAGMENT`], both ways.** One piece of one message of the
//! reliable ordered channel: message sequence `u16`; fragment index `u16`; fragment count
//! `u16`; the piece. The count is 1 to [`MAX_FRAGMENTS_PER_MESSAGE`] to a client and
//! exactly [`MAX_CLIENT_FRAGMENTS_PER_MESSAGE`] to a server; the index is below the
//! count; every piece but the last is exactly [`FRAGMENT_PAYLOAD_BYTES`] and the last is 1
//! to that many.
//!
//! **Receipt, [`DATAGRAM_RECEIPT`], both ways.** What the receiver of fragments holds:
//! next `u16`, the sequence of the first message it has not handed on, every message
//! before which it has handed to its consumer in order; count `u8`, at most
//! [`MAX_MESSAGES_IN_FLIGHT`]; then for each later message it holds part of, its sequence
//! `u16` and thirty-two bytes, bit `i` of which is set if it holds fragment `i`. Sent
//! after any fragment arrives, at most once a send interval, and by an end that has sent
//! its peer no datagram for [`IDLE_RECEIPT_MILLIS`], so that a connection stays alive
//! while an end does not tick (a client that holds a full frame for its loads, a server
//! whose time scale is zero).
//!
//! **End, [`DATAGRAM_END`], both ways.** One byte after the kind, the
//! [`EndReason`](crate::message::EndReason): `1` left, `2` seat taken, `3` join ended,
//! `4` protocol. Sent [`CLOSE_REPEATS`] times, unacknowledged, as a connection's last
//! datagrams before the transport's `disconnect`.
//!
//! # The reliable ordered channel
//!
//! - A sender numbers its messages with a
//!   [`MessageSequence`](crate::message::MessageSequence) from zero. It begins no message
//!   while [`MAX_MESSAGES_IN_FLIGHT`] before it are unreported, and none whose fragments,
//!   added to those of every unreported message before it, would pass
//!   [`MAX_REASSEMBLY_BYTES`] counted at `FRAGMENT_PAYLOAD_BYTES` a fragment. It keeps at
//!   most [`MAX_UNREPORTED_BYTES`] of messages queued and not reported, counted the same
//!   way, and ends the connection at one more: its peer has stopped reporting. A server
//!   compresses each message before it fragments it, as one zstd frame at level 3 that
//!   states its content size and carries no checksum and no dictionary; a client
//!   compresses nothing, and each of its messages is one fragment.
//! - A receiver hands messages to its consumer whole, once each, in sequence order. It
//!   drops a fragment of a message it has handed on, and one whose sequence is not within
//!   `MAX_MESSAGES_IN_FLIGHT` after the next it awaits, and counts both. A fragment within
//!   that window whose count differs from an earlier fragment's of the same message, or
//!   that takes what the receiver holds past `MAX_REASSEMBLY_BYTES`, ends the connection.
//!   So does a message that is still incomplete, or waits behind an incomplete one,
//!   [`PARTIAL_MESSAGE_SECONDS`] after its first fragment arrived.
//! - A client expands a message only if its frame states a content size of at most
//!   [`MAX_EXPANDED_MESSAGE_BYTES`], into exactly that many bytes; a frame that states
//!   none, states more, or expands to another length ends the connection.
//! - The channel reports a message delivered to its sender when a receipt's `next` has
//!   passed it: the peer's consumer has then taken that message and every one before it.
//!   A receiver hands a message on before it sends the receipt that says so. The report
//!   is what ends a set of departures whose region left unopened
//!   ([`RegionInterest::delivered`](crate::interest::RegionInterest::delivered)) and what
//!   gives back a place in the join budget; nothing else waits on it.
//! - A sender resends a fragment no receipt has covered after a round trip and a half,
//!   within the connection's send budget, and keeps a message until it is reported.
//!
//! # The messages
//!
//! Each begins with its kind. To a client:
//!
//! | Kind | Message | After the kind |
//! |---|---|---|
//! | `0x01` | `JoinAccepted` | player `u32`; tick `u32`; the player's entity, a key |
//! | `0x02` | the full frame | tick `u32`; time scale, thousandths `u32`; applied input `u32`; region count `u16`, each a region then a relevance as below, stamped with the frame's tick; spawn count `u16`, at most [`MAX_ENTITIES_PER_CLIENT`], each a spawn entry of the state datagram's form; statement count `u16`, each a transient statement entry |
//! | `0x03` | a region change | stamp `u32`; region `u64`; change `u8`: `1` relevant, then a relevance; `2` irrelevant; `3` assets, then a version table; `4` mode, then a mode byte |
//! | `0x04` | a failure the server stamped | tick `u32`; then `AssetFailure::to_bytes`, 17 bytes |
//! | `0x05` | the time scale | the tick it holds from `u32`; thousandths `u32` |
//!
//! To a server:
//!
//! | Kind | Message | After the kind |
//! |---|---|---|
//! | `0x21` | `ClientReady` | region `u64`; the stamp answered `u32` |
//! | `0x22` | `ResyncRequest` | tick `u32`; reason `u8`: `1` an asset failure, then tick `u32` and `AssetFailure::to_bytes`; `2` behind the catch-up cap; `3` divergence, then region `u64` |
//!
//! Kind `0x23` is reserved for `OverlayRequest` and is a parse error: no digest is sent at
//! milestone 4 (decision 5.2), so no client has one to answer.
//!
//! A relevance (`lactose_net_api::RegionRelevance`, whose region and stamp its message
//! gives) is: seed `u64`; baseline hash `u64`; mode `u8`, `0` simulated or `1` frozen;
//! overlay tag `u8`: `0` cooked, `1` full, then length `u32` and `Overlay::encode`'s
//! bytes (tag `2` is reserved for a digest and is a parse error, and an encoder refuses an
//! `OverlayPayload::Digest`); resource count `u16`, each a component key, length `u16` and
//! bytes; transient resource count `u16`, each a component key; table flag `u8`, then if
//! `1` a version table. A version table is count `u32`, then an asset ID and a version, a
//! `u64` each, in ascending ID order; a version of zero is a parse error.

/// What a transport's backend may add to a datagram of the wire above: 1,200 under the
/// 1,232 bytes that cross an IPv6 path of the least size without fragmenting. The engine's
/// own backend uses nine; an encrypted backend has the rest for its tag (decision 5.7).
pub const TRANSPORT_HEADROOM_BYTES: usize = 32;

/// The length of a cookie: one HMAC-SHA-256 output.
pub const COOKIE_BYTES: usize = 32;

/// The length of the server's cookie reply: its kind, the nonce and the cookie.
pub const COOKIE_REPLY_BYTES: usize = 1 + 8 + COOKIE_BYTES;

/// The exact length of a client's first datagram, padded, so that the reply to an
/// unverified address is never larger than what it answers.
pub const HELLO_BYTES: usize = 48;

/// The most bytes of a join's credential, which is opaque above the backend that defines
/// it (decision 5.7). The engine's own backend's is the sixteen bytes of the player key.
pub const MAX_CREDENTIAL_BYTES: usize = 64;

/// The most bytes of a connect: its kind, the nonce, the cookie, the handshake, the
/// credential's length and the credential.
pub const CONNECT_BYTES_MAX: usize = 1 + 8 + COOKIE_BYTES + 24 + 1 + MAX_CREDENTIAL_BYTES;

/// The coarse time a cookie is made under, in seconds: a cookie is honoured for one to
/// two of these.
pub const COOKIE_SECONDS: u64 = 8;

/// How many connections a server accepts from one address unless its host says
/// otherwise (decision 5.8): a host whose players share an address raises it.
pub const DEFAULT_CONNECTIONS_PER_ADDRESS: usize = 4;

/// How many times a connection's last datagrams are sent, the end's reason and the
/// transport's close, since nothing acknowledges them. Under an independent loss of one
/// datagram in ten a reason goes unheard once in a thousand ends, and an unheard reason
/// costs one more trade of a seat (decision 5.8), never a wrong state.
pub const CLOSE_REPEATS: usize = 3;

/// The state datagram.
pub const DATAGRAM_STATE: u8 = 0x10;
/// The input datagram.
pub const DATAGRAM_INPUT: u8 = 0x11;
/// One fragment of a reliable message.
pub const DATAGRAM_FRAGMENT: u8 = 0x12;
/// What a receiver of fragments holds.
pub const DATAGRAM_RECEIPT: u8 = 0x13;
/// The reason a connection ends.
pub const DATAGRAM_END: u8 = 0x14;

/// The bytes of a fragment before its piece: the kind, the message's sequence, the
/// fragment's index and the message's fragment count.
pub const FRAGMENT_HEADER_BYTES: usize = 7;

/// The bytes of every piece of a message but its last.
pub const FRAGMENT_PAYLOAD_BYTES: usize = 1200 - FRAGMENT_HEADER_BYTES;

/// The most fragments of one message to a client. With [`FRAGMENT_PAYLOAD_BYTES`] it
/// gives [`MAX_MESSAGE_BYTES`].
pub const MAX_FRAGMENTS_PER_MESSAGE: usize = 256;

/// The fragments of one message to a server: a client's messages are a few dozen bytes,
/// so a server reassembles nothing and a client can make it hold no partial message.
pub const MAX_CLIENT_FRAGMENTS_PER_MESSAGE: usize = 1;

/// The most bytes of one message as it is fragmented, which for a message to a client is
/// its compressed form: 305,408, eleven times the full frame of milestone 4's session as
/// the probe of D200 read it and three times the size at which the plan stops.
pub const MAX_MESSAGE_BYTES: usize = MAX_FRAGMENTS_PER_MESSAGE * FRAGMENT_PAYLOAD_BYTES;

/// The most bytes a connection holds in messages it has not handed on, counted at
/// [`FRAGMENT_PAYLOAD_BYTES`] a fragment of each message it holds any part of.
pub const MAX_REASSEMBLY_BYTES: usize = 1 << 20;

/// The most messages of one direction that are sent and not reported delivered. Below a
/// quarter of the sequence's range, so two sequences in play compare one way; and small
/// enough that a receipt naming every one of them fits a datagram.
pub const MAX_MESSAGES_IN_FLIGHT: usize = 32;

/// How long a receiver keeps a message that is incomplete or waits behind one, in
/// seconds, before it ends the connection. Longer than the transport's timeout, so on a
/// link that is merely bad the timeout speaks first, and this ends only a peer that keeps
/// its connection alive and never finishes a message.
pub const PARTIAL_MESSAGE_SECONDS: u64 = 20;

/// The most bytes a client expands one message into: 4 MiB, eight times the full frame of
/// milestone 4's session uncompressed.
pub const MAX_EXPANDED_MESSAGE_BYTES: usize = 4 << 20;

/// The most entities a server names to one client at once, and so the slots a client's
/// interpolation buffer holds: [`ClientInterest::enter`](crate::interest::ClientInterest::enter)
/// refuses one more, and a receiver that still finds no slot for a spawn ends the
/// connection and stages nothing of it, since a missing slot is the statement of a claim.
pub const MAX_ENTITIES_PER_CLIENT: usize = 4096;

/// The most substituted input ticks one state datagram names; older ones the server
/// still owes travel in later datagrams.
pub const MAX_SUBSTITUTED_TICKS: usize = 16;

/// The most substituted input ticks a server keeps for one client until a state datagram
/// that named them is acknowledged. A client further behind than this is told of the
/// newest alone, and what it loses is a re-simulation: the state it is sent corrects it
/// all the same.
pub const MAX_SUBSTITUTED_OWED: usize = 256;

/// The most bytes of messages a sender keeps queued and not reported delivered, counted
/// at [`FRAGMENT_PAYLOAD_BYTES`] a fragment: 4 MiB, four times what may be in flight. A
/// sender that would pass it ends the connection.
pub const MAX_UNREPORTED_BYTES: usize = 4 << 20;

/// The most parsed datagrams of one connection that wait for the tick or the packer to
/// take them. One more input datagram or receipt is dropped and counted, as a datagram
/// lost on the link is; a reliable message stays in its channel's receiver, unreported,
/// until there is room.
pub const MAX_QUEUED_DATAGRAMS_PER_CONNECTION: usize = 64;

/// How long an end sends its peer nothing before it sends its receipt, in milliseconds:
/// a tenth of the transport's timeout, so that nine in a row must be lost before a quiet
/// connection times out.
pub const IDLE_RECEIPT_MILLIS: u64 = 1000;
