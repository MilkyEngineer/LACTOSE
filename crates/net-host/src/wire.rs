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
//! - A reserved bit that is set, a tag that is not listed, a `NetId` of zero, a handle of
//!   generation zero, which names nobody, a length a component's registered size
//!   contradicts, bytes that are no value of the component they are under
//!   (`lactose_reflect::TypeInfo::validate`), and bytes left over after the last field are
//!   each a parse error. So is whatever else the text says never travels: a value has one
//!   encoding, and an encoder refuses what a parser would.
//! - Every list has one order, and an entry out of it or given twice is a parse error, so
//!   that two decoders accept the same bytes. A section's entries ascend by handle index,
//!   and no index is named twice in one section; rows and removals ascend by handle index
//!   and then by component key, and no pair is named twice; tombstones by key ascend by
//!   key, tag `0` before tag `1`, then by the key's fields in the order written, each
//!   compared as a number. A spawn's components ascend by component key. A full frame's
//!   regions ascend by region, and its spawns and its statements by handle index. A
//!   relevance's resources ascend by component key, and so do its transient resources. Two
//!   spawns of one datagram or one message never carry one `NetId` or one origin. A
//!   statement's component keys ascend. The substituted ticks are the bits of one `u32`,
//!   with no order to keep and one value for each set.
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
//! [`MAX_DATAGRAM_BYTES`] +
//! [`TRANSPORT_HEADROOM_BYTES`]. Another backend defines its own; nothing above
//! [`Transport`](crate::transport::Transport) reads these.
//!
//! | First byte | Name, direction | After it | Bound |
//! |---|---|---|---|
//! | `0x01` | hello, to the server | nonce `u64`; zeroes | exactly [`HELLO_BYTES`], or dropped unanswered |
//! | `0x02` | cookie, to the client | the nonce; the cookie, [`COOKIE_BYTES`] | exactly [`COOKIE_REPLY_BYTES`] |
//! | `0x03` | connect, to the server | the nonce; the cookie; the `Handshake`, 24 bytes; credential length `u8`; the credential | the length at most [`MAX_CREDENTIAL_BYTES`]; at most [`CONNECT_BYTES_MAX`] |
//! | `0x04` | accept, to the client | the nonce; the connection token `u64` | exactly 17 |
//! | `0x05` | refuse, to the client | the nonce; reason `u8`: `1` mismatch, then the server's `Handshake`, all 24 bytes; `2` full; `3` the address is full | 10 or 34 |
//! | `0x06` | data, both ways | the token; a datagram of the wire above | 1 to `MAX_DATAGRAM_BYTES` after the token |
//! | `0x07` | close, both ways | the token | exactly 9 |
//!
//! **The server.**
//!
//! - It keeps nothing for an address before a connect returns its cookie. The cookie is
//!   HMAC-SHA-256, under a key the server draws from its source of randomness when it
//!   starts, over the sender's address (sixteen address bytes, an IPv4 address mapped,
//!   then the port) and a count of [`COOKIE_SECONDS`] since the server started; a connect
//!   is honoured under the current count and the one before, compared in constant time. A
//!   connect with another cookie is dropped unanswered.
//! - Before the cookie returns the server sends only the cookie reply, which is no larger
//!   than the hello it answers. A refusal answers a connect, which is larger than it. The
//!   server answers at most [`MAX_HELLOS_PER_POLL`] hellos in one `poll`, and drops and
//!   counts the rest: a client says hello again until it is answered.
//! - A connect is checked in this order, and the first check that fails decides: the
//!   cookie; the credential's length; whether it repeats a connect the server has
//!   answered; the handshake; the caps. For this backend the credential is the sixteen
//!   bytes of the [`PlayerKey`](crate::transport::PlayerKey), and a connect with another
//!   length is dropped.
//! - A repeat is a connect from the address, the port and the nonce of a connection. For
//!   one that is live it is answered with the same accept and creates nothing, whatever
//!   the caps say by then: its accept was lost. For one that has ended it is dropped
//!   unanswered: the server remembers the address, the port and the nonce of each
//!   connection that ended in the last two [`COOKIE_SECONDS`], the newest
//!   [`MAX_CLOSED_REMEMBERED`] of them, so that a connect the link duplicated or delayed
//!   past its connection's end makes no connection nobody holds, which would take the
//!   player's seat from the connection that followed it.
//! - A connect from an address and a port that hold a live connection, under another
//!   nonce, is a new connect like any other. The two connections are told apart by their
//!   tokens, and the older ends by its own close or its timeout.
//! - The caps. The caps count keys: two live connections of one key count as one, and a
//!   third is refused `2`. A connect whose key no live connection has is refused `2` if
//!   the server's live connections have as many keys as its cap, and else `3` if those
//!   from its address have as many as the cap for one address; a connect whose key a live
//!   connection from its address has is refused by neither; and one whose key is live from
//!   another address alone is refused `3` if its own address is full, and never `2` for
//!   the server's cap. An address is an IPv4 address whole, or the first 64 bits of an
//!   IPv6 address, since a host that holds a /64 holds every address in it; the port is
//!   not part of it. An IPv4 address mapped into an IPv6 one (`::ffff:0:0/96`) is that
//!   IPv4 address, since a socket that serves both families reports every IPv4 peer so;
//!   no other IPv6 address that holds an IPv4 one is told apart from its neighbours. So
//!   the player whose link dropped takes the seat back on a full server, where the dead
//!   connection still stands until its timeout (decision 5.8), unless its address has spent
//!   what it may end (below), and an address gains nothing by dialling twice with each of
//!   its keys: its second connections take nobody's place. A server holds at most twice its
//!   cap of connections, and the second of a key is one a seat's trade ends within a timeout.
//! - What an address may end. A connect those caps let pass is refused `3` all the same,
//!   whatever its key, if the server remembers [`CLOSED_PER_ADDRESS_CAP`] times the cap
//!   for one address of ended connections from the connect's address. So once that many
//!   have ended in two [`COOKIE_SECONDS`], sixteen at the default cap, the address makes no
//!   more, where it could else make and end thousands a second inside its caps, hand the
//!   server's owner two events for each, and push what the server remembers of every other
//!   address out. They are the address's together and no player's own: a neighbour that
//!   connects and leaves can spend them, and a player of that address whose link dropped is
//!   then refused, the trade of its own seat with it, until enough of them expire. A host
//!   whose players share an address raises the cap for one address, and this rises with it.
//! - Where that bound ends. It holds while at most [`MAX_CLOSED_REMEMBERED`] divided by
//!   [`CLOSED_PER_ADDRESS_CAP`] times the cap for one address do this, 64 addresses at the
//!   default. When more take turns, each address's ended connections are forgotten before
//!   they count, none is refused for them, and all that the last rule keeps out is back,
//!   with a connect replayed for a forgotten connection, which makes one nobody holds. So
//!   many addresses need not be many hosts: a home line may hold 256 of IPv6, a /64 each. The
//!   server does not refuse connects while it remembers as many as it can, since whoever kept
//!   it so would then keep every other address out.
//! - A connect the server accepts creates the connection and draws its token from the
//!   source of randomness. If the source gives none, or one that a connection from the
//!   same address and port has, the connect is dropped unanswered and counted, and the
//!   client sends it again.
//! - A connection ID is never given twice, so a server that has given every one of them,
//!   some four thousand million, refuses each connect `2` until it is started again.
//!
//! **The client.**
//!
//! - It drops, and counts, a cookie, an accept and a refuse that carry another nonce than
//!   its dial's or come from another address or port than the one it dialled; every one
//!   of the three once it has heard its accept; and a refuse `1` whose handshake equals
//!   its own, which says nothing.
//! - A refuse `1` carries the server's whole handshake, and the client compares it with
//!   its own (`Handshake::check`) to report the first hash that differs.
//!
//! **Both.**
//!
//! - Data and close from a connection's address without its token change nothing and are
//!   counted. Data with nothing after the token is dropped and counted, and
//!   `Transport::send` refuses an empty payload.
//! - `disconnect` sends close [`CLOSE_REPEATS`] times and forgets the connection; the peer
//!   reports `Remote` at the first it hears, and `TimedOut` after
//!   [`CONNECTION_TIMEOUT`](crate::transport::CONNECTION_TIMEOUT) of silence if it hears
//!   none. The wire above sends at least one datagram each way every
//!   [`IDLE_RECEIPT_MILLIS`] (state and input every send interval while both ends tick, a
//!   receipt from an end that has sent nothing else), so the transport has no keep-alive
//!   of its own.
//! - One `poll` reads at most [`MAX_DATAGRAMS_PER_POLL`] datagrams from its socket,
//!   whatever they hold. The rest stay in the socket, a wait on it returns at once, and
//!   the next `poll` goes on, so a flood cannot hold one `poll` open. A timeout counts from
//!   the last datagram read and not from one that waits in the socket: a peer unheard for
//!   the whole of `CONNECTION_TIMEOUT` has timed out, though its next datagram be ready
//!   behind that bound. Were it spared while datagrams are unread, a flood would keep every
//!   dead connection.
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
//! | epoch | `u8`: how many full frames the server has cut for this connection, modulo 256 | |
//! | applied input | `u32`: the newest input tick the server has applied from a sample received on this connection (`StagedFrame::acked_input`); before it has applied one, the tick of the connection's last full frame | |
//! | margin | `i8`: by how many ticks the newest sample received was ahead of the tick that will consume it, clamped; what the client's clock estimator steers its lead by | |
//! | held | `u8`: milliseconds from the arrival of the acknowledged input datagram to this send, saturating; taken off the round trip | |
//! | substituted | `u32`: bit `i` (the least significant is bit 0) is set if the input tick `i` before the header's tick, by wrapping subtraction, was substituted and no state datagram that named it has been acknowledged; a server names a tick in every state datagram whose tick is at or after it and less than [`SUBSTITUTED_WINDOW_TICKS`] after it, and in none later | |
//! | sections | until the datagram ends: tag `u8`, count `u16`, the entries | each tag at most once, in ascending order, and only with an entry: a count of zero is a parse error |
//!
//! The fields before the sections are at most [`STATE_FIXED_BYTES_MAX`] with the kind.
//!
//! | Section | Entry | Least size |
//! |---|---|---|
//! | `1` spawns | handle; the entity's `NetId`; region; flags `u8` (bit 0 the receiving player has claimed it, bit 1 its origin was a predicted spawn); if bit 1, the origin, a `PredictionKey`, 12 bytes; component count `u8`; each component as below | 22 |
//! | `2` moves | handle; the region the entity resides in now | 12 |
//! | `3` removals | handle; component key | 12 |
//! | `4` rows | handle; the component as below; the tick of the gathered frame that last changed the row, `u32` | 17 |
//! | `5` tombstones by handle | handle; region; tick; cause `u8`: `1` destroyed, `2` left | 17 |
//! | `6` tombstones by key | key; region; tick; cause | 22 |
//! | `7` transient statements | handle; count `u8`; each component key | 5 |
//!
//! A spawn names its entity twice over, and neither name is the other's: the `NetId` the
//! server bound to it, which every entity has and `StagedFrame::spawns` is keyed by, and,
//! for an entity whose origin was a predicted spawn, that origin, whoever the player was.
//! The entity's key, which rows, moves and tombstones are staged under, is the origin if
//! the spawn carries one and the `NetId` if not. The origin travels to every client, not
//! to its player alone: the key orders commands and keys randomness on every machine.
//!
//! A component is its key, a form byte, and its value. Form `0` is exact: the
//! component's bytes as the registry lays them out, whose length the registry gives, so
//! the wire carries none; every component of an entity the receiving player has claimed,
//! and every component but the one that holds the transform, travels so, and such a row
//! is staged exact. Form `1` is the quantised transform of an entity the receiving player
//! has not claimed: a `QuantisedPosition` relative to the origin of the region the
//! receiver's mirror has the entity in once the datagram's own spawns and moves are
//! counted, three `i32`; a `QuantisedRotation`, four `i16`; then the component's remaining
//! bytes in layout order. A spawn states whether the receiving player has claimed its
//! entity, so a transform in the other form is a parse error in one. A row does not state
//! it, and its form is the receiver's to judge, against its mirror. Nor does a row carry a
//! region. Which component holds the transform, and where its translation and rotation lie,
//! is a parameter of both ends that the protocol hash covers:
//! `lactose_net::wire::WireSchema::protocol` folds it into the registry's. A key the
//! registry lacks or holds as unreplicated is a parse error, since its length is then
//! unknown. A transient statement names components of the other kind, which no row carries:
//! a key the registry lacks, or holds as replicated or as not transient, is a parse error
//! in one.
//!
//! A state datagram is staged only if its epoch is that of the last full frame the
//! receiver staged: one of another epoch names handles of another table, and is dropped
//! whole, counted and not acknowledged. A datagram a whole lap of the epoch old is not
//! after the newest tick staged and is dropped for that.
//!
//! A spawn's handle must be free in the receiver's mirror or name the same key, and a row,
//! a move, a removal and a statement must name a handle the mirror holds, counting the
//! datagram's own spawns: otherwise the datagram is malformed. A tombstone under a handle
//! the mirror does not hold, and that no staged `Left` tombstone released, is skipped and
//! counted. A tombstone by key is never malformed.
//!
//! **What must fit.** Whatever the rules ask the packer to send of one entity in one
//! datagram travels in one: a whole send (its spawn, its move, its removals and its
//! statement) or its rows of one tick. An entity whose largest such send does not fit
//! the connection's `SendBudget::bytes_per_packet` less [`STATE_FIXED_BYTES_MAX`] is named
//! in no datagram and in no full frame. That send is the larger of two, each with the
//! sections' tags, its removals and its statement: its spawn and its move, and every
//! replicated component as a row. Then the packer holds it unnamed
//! ([`ClientInterest::unnamed`](crate::interest::ClientInterest::unnamed)) and counts it.
//! The client keeps what a region's document placed, as old as the document, and is sent
//! the entity's destruction or its leaving by key. An entity that comes to exceed the
//! limit while named, by a component added, is sent a `Left` tombstone that names the
//! region it resides in, which releases its handle and its slot and leaves the client's
//! copy standing as it was last sent, and is held unnamed from then. It is a
//! registration to mend, which the count shows; nothing of the wire splits an entity.
//!
//! **Input, [`DATAGRAM_INPUT`], to the server.** One per send interval.
//!
//! | Field | Form | Bound |
//! |---|---|---|
//! | header | `TickHeader`, as above: the tick is the newest input tick carried, the field acknowledges state datagrams | |
//! | samples | count `u8`, then each sample as `PlayerInput::to_sample_bytes`, newest first, for consecutive ticks down from the header's | 1 to `lactose_input::REDUNDANT_SAMPLES` |
//!
//! Every sample is validated as `lactose-input` validates a received image; one that
//! fails makes the datagram malformed, and its other samples with it: a client that wrote
//! one wrong is not believed on the rest.
//!
//! **Fragment, [`DATAGRAM_FRAGMENT`], both ways.** One piece of one message of the
//! reliable ordered channel: message sequence `u16`; fragment index `u16`; fragment count
//! `u16`; the piece. The count is 1 to [`MAX_FRAGMENTS_PER_MESSAGE`] to a client and
//! exactly [`MAX_CLIENT_FRAGMENTS_PER_MESSAGE`] to a server; the index is below the
//! count; every piece but the last is exactly [`FRAGMENT_PAYLOAD_BYTES`] and the last is 1
//! to that many.
//!
//! **Receipt, [`DATAGRAM_RECEIPT`], both ways.** What the receiver of fragments holds.
//!
//! | Field | Form | Bound |
//! |---|---|---|
//! | next | `u16`: the sequence of the first message it has not handed on; every message before it has gone to its consumer, in order | |
//! | count | `u8`: how many entries follow | at most [`MAX_MESSAGES_IN_FLIGHT`] |
//! | entries | each: a message's sequence `u16`; that message's fragment count `u16`, as its fragments state it; then one bit for each fragment, in as few bytes as hold them, bit `i % 8` of byte `i / 8` (the least significant is bit 0) set if the receiver holds fragment `i` | below |
//!
//! - There is one entry for each message from `next` to `next +`
//!   `MAX_MESSAGES_IN_FLIGHT - 1` that the receiver holds any fragment of, the message
//!   `next` included, since it is the one a sender most needs to hear of, and no entry for
//!   any other. A message held whole behind one that is not has every bit set.
//! - The entries ascend by their distance from `next`. An entry outside that window, out
//!   of order or given twice; a fragment count of zero, over `MAX_FRAGMENTS_PER_MESSAGE`,
//!   or in a receipt from a server other than `MAX_CLIENT_FRAGMENTS_PER_MESSAGE`; an entry
//!   with no bit set; a bit set at or past the fragment count; and entries that together
//!   describe more than `MAX_REASSEMBLY_BYTES` of fragments are each a parse error.
//! - An example. A receiver has handed on messages 0 to 6. It holds fragments 0, 1 and 3
//!   of message 7, whose fragments state a count of 5, nothing of message 8, and message
//!   9, of one fragment, whole. Its receipt is the kind, then `07 00`, `02`, then
//!   `07 00`, `05 00`, `0b`, then `09 00`, `01 00`, `01`: 14 bytes.
//! - A receiver's entries describe at most `MAX_REASSEMBLY_BYTES` of fragments, so a
//!   receipt is at most [`RECEIPT_BYTES_MAX`] and always fits one datagram.
//! - An end that has received a fragment since its last receipt, a duplicate too, or has
//!   handed a message on since, sends one at its first pass at least
//!   [`RECEIPT_INTERVAL_MILLIS`] after that receipt: a message whose consumer had no room
//!   for it when its last fragment came is reported when it is taken. An end
//!   that has sent its peer no datagram for [`IDLE_RECEIPT_MILLIS`] sends one, so that a
//!   connection stays alive while an end does not tick (a client that holds a full frame
//!   for its loads, a server whose time scale is zero).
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
//!   drops a fragment of a message it has handed on, and one whose sequence is not from
//!   the next it awaits to `MAX_MESSAGES_IN_FLIGHT - 1` after it, and counts both, and a
//!   fragment it already holds with the first. What a
//!   receiver holds is counted as a sender counts it: every fragment of each message it
//!   holds any part of, as that message's fragments state their count, at
//!   `FRAGMENT_PAYLOAD_BYTES` a fragment. A fragment within that window whose count
//!   differs from an earlier fragment's of the same message, or that takes that count past
//!   `MAX_REASSEMBLY_BYTES`, ends the connection: a sender that keeps the rule above never
//!   sends one. So does a receiver that holds part of a message, or a message behind one it
//!   holds nothing of, and has been sent no
//!   fragment it lacked for [`PARTIAL_MESSAGE_SECONDS`]: the limit is on standing still
//!   and not on a message's length, since the largest message takes about seventeen
//!   seconds at sixty fragments a second.
//! - A client expands a message only if its frame states a content size of at most
//!   [`MAX_EXPANDED_MESSAGE_BYTES`], into exactly that many bytes; a frame that states
//!   none, states more, or expands to another length ends the connection.
//! - The channel reports a message delivered to its sender when a receipt's `next` has
//!   passed it: the peer's consumer has then taken that message and every one before it.
//!   A receiver hands a message on before it sends the receipt that says so. The report
//!   is what ends a set of departures whose region left unopened
//!   ([`RegionInterest::delivered`](crate::interest::RegionInterest::delivered)) and what
//!   gives back a place in the join budget; nothing else waits on it.
//! - What a sender does with a receipt. One whose `next` is before the first message the
//!   sender has not had reported is old, a datagram the link delayed, and is ignored and
//!   counted. One whose `next` is past the sequence after the last message begun or past a
//!   message with a fragment not yet sent, one with an entry for a message not begun, one
//!   whose entry states another fragment count than the message has, and one that states a
//!   fragment not yet sent are a peer that broke the protocol, and end the connection. An
//!   idle peer's `next` is the sequence after the last message begun, which names nothing
//!   and is no error. Any other receipt covers the fragments its bits name and reports
//!   every message before `next`.
//! - A sender's round trip is its own measure, since only a client's clock has another:
//!   the time from the first send of a fragment to the first receipt that covers it, the
//!   newest measure taken an eighth into the estimate, which is
//!   [`INITIAL_ROUND_TRIP_MILLIS`] until the first and never more than
//!   [`MAX_ROUND_TRIP_MILLIS`]. A fragment sent again is measured from its first send,
//!   which reads long and, under the cap, never short. Left out, a link whose round trip
//!   passes the resend delay would have every fragment sent again before its receipt, and
//!   the sender would never learn it. The measure includes the peer's wait for its receipt
//!   interval. What it costs: a fragment the link lost is measured to the receipt of a
//!   later send, at least a resend delay too long, so under loss the estimate stands above
//!   the link's round trip and a lost fragment waits longer for its resend; the cap bounds
//!   that, and without it heavy loss would feed each long measure into the next delay. A
//!   round trip above the cap reads short. Up to a second and a half the delay still
//!   covers it; above that each fragment is sent twice or more, once more for each resend
//!   delay in the round trip, for as long as the link stays so, and the message still
//!   arrives. Before its first receipt a sender knows nothing of the link and resends at its
//!   first delay.
//! - A sender resends a fragment no receipt has covered once a round trip and a half and
//!   one `RECEIPT_INTERVAL_MILLIS` have passed since it last sent it, never sooner, so the
//!   delay is never zero and a fragment is not sent again before the receipt that would
//!   have covered it could arrive. A fragment due again goes before one never sent.
//!   Fragments leave at the rate `lactose-net` gives the connection (its join budget, or
//!   its send rate), which is apart from `SendBudget::bytes_per_packet`: that is the state
//!   datagram's. A sender keeps a message until it is reported.
//! - A message whose every fragment is covered and that no `next` has passed is held by a
//!   peer that has not handed it on, or that has and whose receipt was lost, after which it
//!   owes none. So a sender asks after its oldest unreported message: it sends the last
//!   fragment again, covered as it is, once [`IDLE_RECEIPT_MILLIS`] and the resend delay
//!   have both passed since it last sent it, and the duplicate is answered with a receipt.
//!   Without it one lost receipt would stop the reports of a channel that has nothing else
//!   to send, and [`UNREPORTED_STALL_SECONDS`] would end a connection that is well.
//! - A sender ends the connection when a message is begun and unreported and no receipt
//!   has covered a fragment anew or passed a message for [`UNREPORTED_STALL_SECONDS`]: a
//!   peer that keeps its connection alive and reports nothing holds no place and no
//!   memory for longer.
//!
//! # The messages
//!
//! Each begins with its kind. To a client:
//!
//! | Kind | Message | After the kind |
//! |---|---|---|
//! | `0x01` | `JoinAccepted` | player `u32`; tick `u32`; the player's entity, a key |
//! | `0x02` | the full frame | tick `u32`; epoch `u8`, which the state datagrams packed from this frame's interest carry; time scale, thousandths `u32`; applied input `u32`; region count `u16`, each a region then a relevance as below, stamped with the frame's tick; spawn count `u16`, at most [`MAX_ENTITIES_PER_CLIENT`], each a spawn entry of the state datagram's form; statement count `u16`, each a transient statement entry |
//! | `0x03` | a region change | stamp `u32`; region `u64`; change `u8`: `1` relevant, then a relevance; `2` irrelevant; `3` assets, then a version table; `4` mode, then a mode byte |
//! | `0x04` | a failure the server stamped | tick `u32`; then `AssetFailure::to_bytes`, 17 bytes |
//! | `0x05` | the time scale | the tick it holds from `u32`; thousandths `u32` |
//!
//! `JoinAccepted` is the first message a connection is sent and its first full frame the
//! second. A full frame is staged whenever it arrives, asked for or not: it replaces what
//! the client holds, and its epoch is from then the one a state datagram must carry.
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
//! `u64` each, in ascending ID order; an ID of zero, which names no asset, and a version of
//! zero are each a parse error.
//!
//! # The caps against one another
//!
//! - **An entity and a datagram.** "What must fit", above.
//! - **The entities named and a message.** [`MAX_ENTITIES_PER_CLIENT`] is 4,096 and
//!   [`MAX_MESSAGE_BYTES`] is 1,221,632 as compressed, [`MAX_EXPANDED_MESSAGE_BYTES`]
//!   16 MiB as expanded. The reviewer's probe of D200's fix round built full frames of
//!   sixteen regions from the shipped encoders: 4,096 bodies with random pose and
//!   velocity, the worst rows it tried, are 861,928 bytes compressed (723 fragments) and
//!   4,501,411 expanded; 4,096 entities like milestone 4's are 417,190 and 3,934,787. The
//!   one frame read from a running session, 274 entities, was 26,752 and 513,014, which
//!   at 4,096 would be about 400,000 and 7,700,000. So the frames the cap allows fit with
//!   three tenths to spare as compressed and half as expanded, on those rows. No cap on a
//!   count bounds a size, since a game chooses its components: a frame that still does
//!   not fit has a fate that `lactose-net` states (the frame holds the regions that fit,
//!   and the rest follow as regions of their own), and it ends no connection but one
//!   whose own region alone does not fit.
//! - **A message and the channel.** A message is at most `MAX_FRAGMENTS_PER_MESSAGE`
//!   fragments; a receiver holds at most `MAX_REASSEMBLY_BYTES`, 2 MiB, which is one
//!   message of the largest size and 733 fragments more; a sender keeps at most
//!   `MAX_UNREPORTED_BYTES`, 4 MiB.
//! - **The channel and a receipt.** `RECEIPT_BYTES_MAX`.

use crate::transport::MAX_DATAGRAM_BYTES;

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
/// otherwise (decision 5.8): a host whose players share an address raises it. An address
/// is an IPv4 address whole, mapped into an IPv6 one or not, or the first 64 bits of any
/// other IPv6 address, without the port.
pub const DEFAULT_CONNECTIONS_PER_ADDRESS: usize = 4;

/// How many ended connections a server remembers the address, the port and the nonce of,
/// each for two [`COOKIE_SECONDS`], to drop a connect that repeats one. A server that
/// ends more than this many in that time forgets the oldest, and a connect replayed for a
/// forgotten one makes a connection nobody holds, which takes its key's seat and ends at
/// its timeout.
pub const MAX_CLOSED_REMEMBERED: usize = 1024;

/// How many ended connections of one address, for each connection the cap for one address
/// allows, a server remembers before it refuses that address's next connect `3`: at
/// [`DEFAULT_CONNECTIONS_PER_ADDRESS`], sixteen ended in two [`COOKIE_SECONDS`]. That is as if
/// each of an address's players dropped and came back four times in that time, but the sixteen
/// are the address's together, and one of its players can spend them all. It bounds what is made
/// and ended while at most [`MAX_CLOSED_REMEMBERED`] divided by this times the cap for one
/// address do so, 64 addresses at the default; above a cap for one address of 256 it bounds
/// nothing.
pub const CLOSED_PER_ADDRESS_CAP: usize = 4;

/// The most hellos a server answers in one `poll`. A hello it answers is the dearest
/// datagram a stranger can send, a cookie to make and a datagram to send, so a flood of
/// them is answered in part. A client whose hello was dropped is answered at a later one.
pub const MAX_HELLOS_PER_POLL: usize = 32;

/// The most datagrams one `poll` of the engine's own transport reads from its socket,
/// whatever they hold: 256, which at 1,200 bytes each is about 300 kB a pass, far above
/// what thirty-two clients send and a bound on a pass under a flood.
pub const MAX_DATAGRAMS_PER_POLL: usize = 256;

/// How many times a connection's last datagrams are sent, the end's reason and the
/// transport's close, since nothing acknowledges them. They leave in one burst, so their
/// losses are not independent: on a link that loses one datagram in ten independently a
/// reason goes unheard once in a thousand ends, and a burst of loss takes all three. An
/// unheard reason costs one more trade of a seat (decision 5.8), never a wrong state, and
/// an unheard close is a timeout.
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

/// The most bytes of a state datagram before its sections: the kind; the header with its
/// field, 13; the epoch; the applied input, 4; the margin; `held`; and the substituted
/// ticks' bits, [`SUBSTITUTED_WINDOW_TICKS`] / 8. 25.
pub const STATE_FIXED_BYTES_MAX: usize = 1 + 13 + 1 + 4 + 1 + 1 + SUBSTITUTED_WINDOW_TICKS / 8;

/// The bytes of a fragment before its piece: the kind, the message's sequence, the
/// fragment's index and the message's fragment count.
pub const FRAGMENT_HEADER_BYTES: usize = 7;

/// The bytes of every piece of a message but its last.
pub const FRAGMENT_PAYLOAD_BYTES: usize = 1200 - FRAGMENT_HEADER_BYTES;

/// The most fragments of one message to a client. With [`FRAGMENT_PAYLOAD_BYTES`] it
/// gives [`MAX_MESSAGE_BYTES`]. A receipt's entry sizes its bits by the message's own
/// count, so this cap and [`MAX_MESSAGES_IN_FLIGHT`] do not bound one another.
pub const MAX_FRAGMENTS_PER_MESSAGE: usize = 1024;

/// The fragments of one message to a server: a client's messages are a few dozen bytes,
/// so a server reassembles nothing and a client can make it hold no partial message.
pub const MAX_CLIENT_FRAGMENTS_PER_MESSAGE: usize = 1;

/// The most bytes of one message as it is fragmented, which for a message to a client is
/// its compressed form: 1,221,632. The module's text, "The caps against one another",
/// says what it stands on.
pub const MAX_MESSAGE_BYTES: usize = MAX_FRAGMENTS_PER_MESSAGE * FRAGMENT_PAYLOAD_BYTES;

/// The most bytes a connection holds in messages it has not handed on, counted at
/// [`FRAGMENT_PAYLOAD_BYTES`] a fragment of each message it holds any part of: 2 MiB.
pub const MAX_REASSEMBLY_BYTES: usize = 2 << 20;

/// The most messages of one direction that are sent and not reported delivered. Below a
/// quarter of the sequence's range, so two sequences in play compare one way.
pub const MAX_MESSAGES_IN_FLIGHT: usize = 32;

/// The most bytes of a receipt: its kind, `next` and its count, 4; a sequence and a
/// fragment count for each of [`MAX_MESSAGES_IN_FLIGHT`] entries, 4 each; and one bit for
/// each fragment a receiver may hold, rounded up to a byte in each entry. 384, so a
/// receipt states every message in flight in one datagram.
pub const RECEIPT_BYTES_MAX: usize =
    4 + 5 * MAX_MESSAGES_IN_FLIGHT + (MAX_REASSEMBLY_BYTES / FRAGMENT_PAYLOAD_BYTES).div_ceil(8);

/// How long a receiver that holds part of a message goes without a fragment it lacked, in
/// seconds, before it ends the connection. Longer than the transport's timeout, so on a
/// link that is merely bad the timeout speaks first, and this ends only a peer that keeps
/// its connection alive and never finishes a message.
pub const PARTIAL_MESSAGE_SECONDS: u64 = 20;

/// How long a sender with a message begun and unreported goes without a receipt that
/// covers a fragment anew or passes a message, in seconds, before it ends the connection.
/// The same length as [`PARTIAL_MESSAGE_SECONDS`], for the same peer seen from the other
/// end; `lactose-net` holds a place in its join budget to the same limit.
pub const UNREPORTED_STALL_SECONDS: u64 = PARTIAL_MESSAGE_SECONDS;

/// The most bytes a client expands one message into: 16 MiB. A client expands one message
/// at a time and a server none.
pub const MAX_EXPANDED_MESSAGE_BYTES: usize = 16 << 20;

/// The most entities a server names to one client at once, and so the slots a client's
/// interpolation buffer holds: [`ClientInterest::enter`](crate::interest::ClientInterest::enter)
/// refuses one more and holds it unnamed, and a receiver that still finds no slot for a
/// spawn ends the connection and stages nothing of it, since a missing slot is the
/// statement of a claim.
pub const MAX_ENTITIES_PER_CLIENT: usize = 4096;

/// How many ticks back from its own a state datagram names an input tick as substituted,
/// a bit each, and so for how long a server owes a client one: a tick is named in every
/// state datagram whose tick is at or after it and less than this after it, until one
/// that named it is acknowledged, and in none later. Every tick owed is in every datagram,
/// so none is first told after a datagram that could have named it. The number is what a
/// prediction ring can take: the tick before one named 31 ticks late is 32 ticks before
/// the datagram's, which a ring of sixty slots, the deepest, holds for a client whose
/// newest tick is up to 27 past the datagram's. An older tick told would cost the client
/// a resync. Untold it rolls nothing back, and the rows the client is sent correct what a
/// row states of what its substitute changed. They do not correct a claim, or a move
/// between regions, that the client predicted from its own sample of the tick: no row
/// states either (`crates/net-api/README.md`, "The staged frame").
pub const SUBSTITUTED_WINDOW_TICKS: usize = 32;

/// The most bytes of messages a sender keeps queued and not reported delivered, counted
/// at [`FRAGMENT_PAYLOAD_BYTES`] a fragment: 4 MiB, twice what may be in flight. A sender
/// that would pass it ends the connection.
pub const MAX_UNREPORTED_BYTES: usize = 4 << 20;

/// The most parsed datagrams of one connection that wait in one mailbox for its reader,
/// the tick or the packer, each mailbox counted alone. One more input datagram or receipt
/// for a mailbox that holds this many is dropped and counted, as a datagram lost on the
/// link is; a reliable message stays in its channel's receiver, unreported, until there
/// is room.
pub const MAX_QUEUED_DATAGRAMS_PER_CONNECTION: usize = 64;

/// How long an end sends its peer nothing before it sends its receipt, in milliseconds:
/// a tenth of the transport's timeout, so that nine in a row must be lost before a quiet
/// connection times out.
pub const IDLE_RECEIPT_MILLIS: u64 = 1000;

/// The least time between two receipts of one end, in milliseconds, and so the longest a
/// fragment waits to be reported but for a pass: what a sender adds to its resend delay.
pub const RECEIPT_INTERVAL_MILLIS: u64 = 50;

/// A sender's round trip before its first measure, in milliseconds.
pub const INITIAL_ROUND_TRIP_MILLIS: u64 = 250;

/// The most a sender's estimate of its round trip is, in milliseconds. A measure is
/// taken from a fragment's first send, so one of a fragment the link lost holds a resend
/// delay; the cap keeps those from lengthening the delay without end. It puts the
/// longest resend delay at a second and a half and one receipt interval, far inside the
/// twenty seconds either end stands still for.
pub const MAX_ROUND_TRIP_MILLIS: u64 = 1000;

const _: () = {
    assert!(STATE_FIXED_BYTES_MAX == 25);
    assert!(SUBSTITUTED_WINDOW_TICKS == 32);
    assert!(MAX_MESSAGE_BYTES == 1_221_632);
    assert!(RECEIPT_BYTES_MAX == 384);
    assert!(RECEIPT_BYTES_MAX <= MAX_DATAGRAM_BYTES);
    assert!(2 * MAX_REASSEMBLY_BYTES <= MAX_UNREPORTED_BYTES);
    assert!(INITIAL_ROUND_TRIP_MILLIS <= MAX_ROUND_TRIP_MILLIS);
    assert!(MAX_FRAGMENTS_PER_MESSAGE <= u16::MAX as usize);
    assert!(MAX_MESSAGES_IN_FLIGHT <= u8::MAX as usize);
    assert!(RECEIPT_INTERVAL_MILLIS > 0);
};
