# lactose-net

Networking: the server end and the client end, the network thread and its staging queues,
the packer and the receiver, the reliable ordered channel, input queues, clock sync, and the
UDP, loopback and impaired transports (MILKMAN; log target `milkman`).

| | |
|---|---|
| Tier | backend |
| Determinism boundary | outside; no `#[system]`, no `impl StagedState`, nothing a world registers |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: facade.** Every signature is final and every body is `todo!()`. Every sentence
under "Behaviour the signatures cannot express" is one a dependent crate may rely on and the
implementation must meet. Architecture sections 5.1, 9, 11 and 14 are the design, and
milestone 4's plan (decisions 5.1, 5.2, 5.7, 5.8 and 5.15) fixes what this file does not
reopen; where this file and the architecture disagree, the architecture wins and this file
is wrong. Decision D200 records the choices they left open. The wire's bytes are
`lactose_net_host::wire`'s text, the rules of interest and of the handles are
`crates/net-host/README.md`'s, and what a staged frame means is `crates/net-api/README.md`'s;
none of the three is restated here.

Amending a signature is allowed in the change that needs it. Say so in the change
description and list what changed. `tests/consumers.rs` is a compile-only sketch of what
each lane and caller below writes: a change that breaks it is a signature change to list.

## Surface

| Module | Items | What it is |
|---|---|---|
| root | `Ended` | How a connection ended: the transport's reason, the peer's, or this end's |
| `server` | `server`, `ServerNetwork<T>`, `ServerSession`, `PackerTask`, `ServerEvent`, `ServerNetworkCounters` | The server end: a network half, a session half and the packer with its mailbox |
| `client` | `client`, `ClientConfig`, `ClientNetwork<T>`, `ClientSession`, `ClientEvent`, `ClientNetworkCounters` | The client end: a network half and a session half, with the interpolation buffer's reader |
| `thread` | `NetworkThread<H>`, `NetworkHalf` (sealed), `MAX_WAIT` | The dedicated thread that pumps one network half |
| `pack` | `Packer`, `PackerConfig`, `JoinBudget`, `PackerInput`, `PackerOutput`, `CutRequest`, `CutId`, `PackerCounters`, `CUT_RETRY_TICKS` | The server's sender as a plain value |
| `receive` | `Receiver`, `Received`, `ReceiverCounters` | The client's receiver as a plain value |
| `channel` | `ChannelSender`, `ChannelReceiver`, `Direction`, `ChannelCounters` | The reliable ordered channel, one direction at a time |
| `input` | `InputSender`, `InputQueue`, `TakenInput` | The client's sender of samples and the server's queue for one connection |
| `clock` | `ClockEstimator`, `ClockConfig`, `ClockSample` | The client's clock estimator |
| `wire` | `WireSchema`, `WireForm`, `TransformForm`, `PhaseForm`; `StateDatagram`, `InputDatagram`, `Fragment`, `Receipt`, `FullFrame`, `ServerMessage`, `ClientMessage`, `FromServer`, `FromClient`, `WireSpawn`, `WireRow`, `WireComponent`, `WireValue`; `parse_from_client`, `encode_input`, `encode_fragment`, `encode_receipt`, `encode_end`, `encode_relevance`, `compress`, `expand` | Every datagram and message as a value, with its encoder and its parser |
| `transport` | `UdpServer`, `UdpClient`, `UdpServerConfig`, `UdpCounters`, `UdpPacket`; `LoopbackServer`, `LoopbackDialer`, `LoopbackClient`, `LoopbackConfig`; `Impaired<T>`, `ImpairedConfig`, `Impairment`; `Wait` | The three transports |
| `random` | `Entropy`, `SystemEntropy`, `SeededEntropy`, `player_key` | The source of randomness, a parameter of both ends |

No iterator and no handle is returned as `impl Trait`. Hidden plumbing: none; the one
changeable item is the private trait behind `NetworkHalf`.

## Who builds what

| Lane | Builds |
|---|---|
| `net-transport` | `transport`, `random`, `thread` |
| `net-wire` | `wire`, `channel` |
| `net-pack` | `pack`; `server::{server, PackerTask}`; `ServerNetwork::pump` but for inputs; `ServerSession` but for `inputs` |
| `net-client` | `receive`; `client::client`; `ClientNetwork::pump` but for inputs and the clock; `ClientSession` but for `input` and `clock` |
| `net-input` | `input`, `clock`; `ServerSession::inputs` and the network half's hand-over of input datagrams; `ClientSession::{input, clock}` and the network half's sends of input and its observations |

## What each consumer needs

| Consumer | Needs | Given by |
|---|---|---|
| `net-transport` | The suite run over each transport; the handshake's parser reached with no socket; a server that keeps and sends nothing before the cookie returns, read from counters; the thread over each half | `Link` implemented for the three (sketch 1); `UdpPacket::{parse, encode}`; `UdpCounters`; `NetworkThread::{spawn, stop}` |
| `net-wire` | Every type's round trip; two entries the mutation harness feeds; compression apart from parsing, so "refused before it is expanded" and "a server expands nothing" are testable; the channel with no transport | `WireSchema::{encode_state, encode_message, parse_from_server, parse_message}`, `parse_from_client`, `compress`, `expand`; `ChannelSender`, `ChannelReceiver` |
| `net-pack` | The models of `crates/net-host/tests` ported over the real packer with no thread and no socket; an interest read by a proof; who holds a place | `Packer::{handle, pack, interest, joining, counters}` |
| `net-client` | The receiver against a model packer's values; a buffer filled until the connection ends | `Receiver::{message, state, take, request_full, counters}`; `client` |
| `net-input` | A sample to the tick it names or substituted, never twice; row 97's measurements of the estimator with instants of the test's choosing | `InputSender`, `InputQueue`, `ClockEstimator` |
| `server-net` (`lactose-app`) | Connections with their keys; a seat taken; inputs by tick for `TickInput::inputs`; the gathered frame handed over; documents cut at a tick of its choosing and shared; a client told why it ends; the join cap and the cap for one address; readiness for the hold | `ServerEvent`, `ServerSession::{admit, inputs, gathered, cut, document, refuse, end}`, `UdpServerConfig`, `PackerTask::run` |
| `client-worlds` (`lactose-app`) | Frames for both inboxes in order, each `Relevant` with its stamp and each stamped failure in its frame; `JoinAccepted`; the clock at an instant; `ClientReady` and `ResyncRequest` sent; why a connection ended | `ClientEvent`, `ClientSession::{poll, clock, input, ready, resync, leave}` |
| `swarm` and the recorded `session` | Thirty-two client ends in one process with no thread of their own and nothing global; a link injected at the client's end; a run that is a function of its seeds | `client` over `Impaired<LoopbackClient>`, `ClientNetwork::pump(now)`, `SeededEntropy` |
| `client-bin`, `server-bin` | The network thread; the deployment's parameters; a reconnect after a drop and none after a seat was taken | `NetworkThread`, `PackerConfig`, `UdpServerConfig`, `Ended` |

`client-worlds` reads a `Relevant`'s stamp from `RegionRelevance::stamp` and a stamped
failure from `StagedFrame::failures`, which lane `net-api-m4` adds to `lactose-net-api`
(D200). No signature here changes when they land: the receiver's body fills them.

## Behaviour the signatures cannot express

### Time and randomness

- Every call that needs the time takes an `Instant`, and what it does depends on the
  differences between the instants it was given and on nothing else. No type of this crate
  reads a clock but `NetworkThread`, whose loop reads one to give its half a `now`.
- Nothing is random but what an `Entropy` gave: a server's cookie key and connection tokens,
  a client's nonce, a player key. An `Impaired` link draws from its own seed.
- Nothing of an end is global to a process: no static, no thread-local, no registry of ends.
  Two ends share only what their transports share.
- So an end driven from one thread, in a fixed order of calls, by instants a fixed step
  apart, over the loopback, seeded links and `SeededEntropy`, sends the same datagrams in
  every run and on every target. With a network thread the order in which the mailboxes
  interleave is the scheduler's, and a run is not a function of its seeds.

### What the parts share

- A server end's three parts share one allocation that holds three mailboxes. A mailbox is
  a vector behind a mutex: a sender appends to it under the lock, and its one receiver
  takes the whole vector under the lock and reads it after releasing. No lock is held
  across a parse, a send, a pack or a call out of the crate, and no part holds two locks
  at once.

  | Mailbox | Appended by | Taken by | Holds |
  |---|---|---|---|
  | To the session | the network half; the packer task | `ServerSession::{poll, inputs}` | connection events, parsed input datagrams; cut requests, readiness, resync notes |
  | To the packer | the network half; the session half | `PackerTask::run` | every `PackerInput` |
  | To the network half | the packer task; the session half | `ServerNetwork::pump` | finished datagrams, ends, the shutdown |

- One sender's entries are taken in the order it appended them. Two senders' entries are
  taken in the order their appends took the lock. The rules below depend on no order
  between two senders but these, which hold by construction: the network half appends a
  connection's `Connected` to the packer before it appends the event to the session, so
  an `Admit` follows its `Connected`; and a `Disconnected` is the last entry the network
  half appends for a connection, so the packer ignores what the session says of it later.
- An entry is freed by the part that took it, on that part's thread, after it has acted on
  it: a datagram's buffer is allocated by the packer task and freed by the network half
  after `send`; a gathered frame is allocated by the tick and freed by the packer task; a
  document's `Arc` is dropped by the packer when the last connection it was cut for has
  its message reported delivered, or ends. The allocation of the mailboxes is freed by the
  last part dropped.
- Each mailbox also holds, under its lock, the count of entries waiting from each
  connection's datagrams, and whether the part that reads it was dropped.
- Nothing else is shared. The transport and every connection's channel receiver are the
  network half's alone; the mirror, every interest and every channel sender the packer's;
  every input queue the session half's.
- A client end's two parts share one allocation: a mailbox to the session (events, each
  frame an `Arc<StagedFrame>` nobody changes after it is built), a mailbox to the network
  half (samples, `ClientReady`, `ResyncRequest`, the leave), and one slot that holds a
  clone of the clock estimator, overwritten by the network half after each observation and
  cloned by `ClientSession::clock`. All three are behind mutexes, held as above. The
  interpolation buffer is `lactose-net-host`'s: its writer is the network half's and its
  reader is given to the caller.
- A `NetworkThread` shares with its thread a flag (an `AtomicBool` stored once, `Release`,
  by `stop` or by drop, and loaded with `Acquire` after every pump) and a slot (a mutex
  over an `Option`) the thread puts the half in as its last act. `stop` joins the thread
  and then takes the slot. Nothing parks: the thread learns of the flag, and of what was
  handed to its half, within `MAX_WAIT`.
- Dropping a part closes the end. When the session half or the packer task of a server end
  is dropped, the network half's next pump ends every connection with `EndReason::Left`
  and it is `closed`; when the network half is dropped, `ServerSession::closed` is true
  and nothing more is reported. A client end's parts behave the same way.

### The network thread

- `NetworkThread::spawn` starts one thread through `Platform::spawn_thread` at
  `ThreadClass::Network`. Its loop is: read the clock; `pump(now)`; end if the half is
  closed or the flag is set; else `Wait::wait` for the lesser of `MAX_WAIT` and the time
  to the instant the pump returned. Nothing else runs on it.
- A datagram is parsed at the first pump after it arrives, and a UDP transport's `wait`
  returns when one arrives. What another part handed the half leaves at the first pump
  after it was appended, so within `MAX_WAIT` and the length of a pump.
- A network half needs no thread: its owner calls `pump(now)` as often as it wants
  datagrams parsed and sent, from whichever thread owns the half at that time.

### The transports

- Each passes `lactose_net_host::conformance::run` and keeps `Transport`'s contract, of
  which `poll(now)` is the only source of time.
- **UDP.** The datagrams, the handshake, the cookie, the token and every cap are
  `lactose_net_host::wire`'s ("The engine's own transport"). A server keeps nothing for an
  address before a connect returns its cookie and until then sends that address nothing
  larger than the datagram it answers. A connect over `connections` is refused `Full`, over
  `per_address` `AddressFull`, with another handshake `Mismatch`. A connect is checked in
  that order: the cookie, then the credential's length, then the handshake, then the caps.
  A connect whose token cannot be drawn because `Entropy::fill` failed is dropped
  unanswered. `player_key` answers the credential of the connect. A dial resends its
  current step every 250 ms of the instants given and gives up, `TimedOut`, after
  `CONNECTION_TIMEOUT`. `UdpPacket::parse` is the only parser of what a socket yields.
- **Loopback.** No socket and no handshake's datagrams. A dial is accepted or refused at
  the server's next `poll`: refused `Mismatch` for another handshake and `Full` over
  `connections`. Every datagram arrives once, whole, in the order sent, at the first
  `poll` of the receiving end after its `send`. It has no timeout: a connection ends when
  an end calls `disconnect` or is dropped, which the other end reports `Remote`. Each end
  is `Send`, and the two directions of a connection are queues behind one mutex each.
- **Impaired.** Wraps either end of either transport. What it does to a datagram is drawn
  from its seed in the order of the calls made on it; see its type's text. It is the only
  place a recorded test's loss and delay come from (decision 5.1).
- **What a later backend is owed** (decision 5.7). A join's credential is opaque bytes a
  backend defines, at most `MAX_CREDENTIAL_BYTES`, given to the client's constructor. The
  player key travels in the backend's own handshake and is read through
  `Transport::player_key`; no message above the transport carries it. A datagram above the
  transport is at most `MAX_DATAGRAM_BYTES`, 1,200, which leaves a backend
  `TRANSPORT_HEADROOM_BYTES`, 32, under 1,232.

### The wire

- An encoder writes exactly the bytes `lactose_net_host::wire` states, the same on every
  target, and a parser accepts exactly what that text allows. `parse(encode(x)) == x` for
  every value an encoder accepts, and an encoder refuses every value its parser would.
- A parser never panics, in any profile; never reads outside the slice it was given;
  allocates nothing for a count before it has checked the count against the bytes that
  remain; and changes nothing but its result.
- `WireSchema` is the only thing a parser of a server's datagrams needs beside the bytes:
  the registry's replicated components with their lengths, and the form. Both ends build
  it from the same registration and put `WireSchema::protocol` in their handshake, so two
  builds that disagree on a length, a key or the form refuse each other before a datagram
  above the transport is parsed.
- Only a server compresses and only a client expands. `compress` gives the same bytes on
  every target for the same message. `expand` reads the frame's stated size before it
  expands anything.
- A quantised position is relative to the origin of the entity's region at the datagram's
  tick, from `WireForm::origins`; a region the map lacks has the origin zero. The origins
  are cooked data and are covered by the handshake's `CookedDataHash`.

### The reliable channel

- `lactose_net_host::wire`, "The reliable ordered channel", is the contract. In this
  crate's terms: a message is *handed on* when `ChannelReceiver::take` returns it, and
  *reported delivered* when `ChannelSender::receipt` appends its sequence.
- A network half parses a message it took, and keeps what the message holds (the client's
  receiver has it pending; the server's half has appended it to the packer's mailbox),
  before it sends a receipt whose `next` is past it. So a server that reads a message
  reported delivered knows that the client's receiver holds it and every message before
  it.
- A server's network half takes a message from a connection's receiver only while that
  connection has fewer than `MAX_QUEUED_DATAGRAMS_PER_CONNECTION` entries waiting; a
  message that is not taken is not reported and is lost by nobody.
- An end that has sent its peer no datagram for `IDLE_RECEIPT_MILLIS` sends its receipt.

### Input

- A client's sample for a tick is given once to `ClientSession::input`, and is the value
  its prediction world simulates. The network half sends an input datagram at the first
  pump after a new sample when `1 / packets_per_second` has passed since the last one, and
  each carries the newest samples held, at most `REDUNDANT_SAMPLES`. A sample that waits
  for the interval travels in the next datagram.
- `ServerSession::inputs(tick, ..)` gives each admitted connection's player the entry
  `InputQueue::take(tick)` yields. A sample reaches the tick it names or is substituted,
  and no sample is applied twice. Until a connection's first received sample has been
  given, a tick with no sample inserts nothing, the player's row reads idle
  (`crates/input/README.md`) and nothing is reported substituted. A connection's queue
  starts empty when it is admitted, also when it takes a held seat: nothing of the old
  connection's samples is applied for the new one.
- Samples of a connection that is not admitted are dropped.
- The client is told of a substituted tick in the state datagrams' `substituted` list
  until a datagram that named it is acknowledged; the server keeps the newest
  `MAX_SUBSTITUTED_OWED`.
- A sample counts as lost when its tick is taken and the queue holds none for it. The
  jitter window is the client's: `ClockConfig::target_margin` ticks, which the estimator
  holds the server's reported margin to.

### The clock

- Every state datagram that parses is observed by the estimator, staged or not: its tick,
  its margin, and the round trip its header measures, which is the time since the input
  datagram it acknowledges was sent less `held`.
- `held` is counted to the instant the packer built the datagram. It leaves within
  `MAX_WAIT` and a pump of that, so a round trip reads long by at most that.
- `ClientSession::clock(now)` evaluates the estimator's state as of the network half's
  last pass at the caller's `now`, so the estimate does not age in a mailbox.

### The server end

- **A connection.** `ServerEvent::Connected` carries the key its handshake presented.
  Nothing is sent to a connection, and its samples are dropped, until
  `ServerSession::admit`. `app` owns the table from key to seat: it admits a connection
  whose key holds a seat at once, and one whose join it applied once the player has its
  entity. A transport that answers no key for a connection it reported is closed by the
  network half and never reported.
- **A seat taken.** `admit` of a player another connection is admitted as ends that
  connection with `EndReason::SeatTaken`: its queue, its interest and its handles go at
  that call's hand-over, with no further event but its `Disconnected` with
  `Ended::Local(SeatTaken)`, and the new connection is answered as a join is. No `Unready`
  is reported for a connection that ends: the readiness of its player is `app`'s to
  withdraw.
- **Order `app` keeps.** Once a tick, ascending: `inputs(t)`, the tick, then between runs
  `gathered(frame of t)` and every `cut(.., t, ..)` it answers at that tick, in either
  order, before `gathered` of a later tick. `document` and `refuse` come whenever the
  background work ends. `PackerTask::run` is called from anywhere, at least once a send
  interval.
- **The packer** is stated below. `PackerTask::run` gives it the mailbox in order, calls
  `pack(now)`, appends the datagrams and ends to the network half's mailbox and the rest
  to the session's.

### The packer

Its rules for an entity (the whole send, the delta against the acknowledged tick, a claimed
entity exact, moves, removals, tombstones by handle and by key, the priority accumulator,
the cap on entities named) and for a region (what opens it, what leaves it before it
opens) are `crates/net-host/README.md`'s, "Interest and the packer", "What opens a region"
and "What leaves a region before it opens". `crates/net-host/tests` runs a model of them.
What this crate adds:

- **The mirror.** Every replicated row of every entity the gathered frames named, by
  origin key, with the region it resides in, the tick since which it has, and its
  transient components. A full gathered frame replaces the mirror, and every admitted
  client then wants a full frame.
- **Who decides relevance.** The packer. At each gathered frame a client *wants* the
  regions within `policy.radius` of the region its own entity resides in by the mirror,
  as `RegionAtlas::within` measures, less the regions answered unavailable within the last
  `CUT_RETRY_TICKS`; the set stands as it was while the entity is not in the mirror or its
  region not in the atlas. A wanted region the client's `RegionInterest` lacks, and that no
  outstanding request names, is asked for: one `CutRequest` a client a frame, `full` unset.
  A region in the interest that is no longer wanted leaves: its `Irrelevant` is queued,
  stamped with the frame's tick, `RegionInterest::leave` is given the message's sequence,
  and `Unready` is reported if it was ready.
- **A cut.** `Cut { request, tick, .. }` is honoured only if `tick` is the tick of the
  gathered frame given last; otherwise it is void, counted, and asked again under a new
  id. For a region entering, the packer calls `RegionInterest::send(region, tick)` at the
  cut, so before it absorbs a later frame, and queues the region's `Relevant`, stamped
  `tick`, when its document arrives. The region opens at the `ClientReady` that echoes
  that stamp, and `Ready` is reported then.
- **A full frame.** A client wants one when it is admitted, when its `ResyncRequest`
  arrives and at a full gathered frame. The packer asks for its cut (`full` set, every
  wanted region) only while fewer than `JoinBudget::clients` connections have a full frame
  asked for or in flight. At the cut it starts the client's interest over
  (`ClientInterest::resync(tick)`, `RegionInterest::full(tick)`, `include` for each region
  not unavailable), reports `Unready` for each region that was ready, enters every entity
  residing in those regions and every always-relevant one, and takes the frame's spawns
  and statements from the mirror as it stands, at `tick`. When the last document has
  arrived it queues `JoinAccepted { player, tick, entity }`, if the connection has not been
  sent one, and then the full frame. Both are of one tick: documents and spawns are never
  of two.
- **The join budget.** A connection counts against `JoinBudget::clients` from its full
  frame's request to the report of the frame's delivery, and is sent fragments at
  `JoinBudget::packets_per_second` from the frame's first fragment until then. The place
  is given back at that report, at the connection's end, and when a request is void; it is
  held for no client's load. Outside that, a connection's fragments leave at its send
  rate, beside its state datagrams.
- **A document refused after its cut** (`Refused`). For a full frame the request is void
  and is made again without the region. For a region entering, the region leaves as above:
  an `Irrelevant` the client never saw a `Relevant` for unloads nothing.
- **What goes to everyone.** A time scale and a stamped failure are one message to each
  admitted client. A client admitted later learns the time scale from its full frame and
  is not sent earlier failures.
- **A region's other changes.** `Assets` and `Mode` go to each client whose interest holds
  the region, open or not, stamped as given. `Irrelevant` from the session says the server
  no longer holds the region: it leaves every client's relevance as above and is marked
  unavailable for `CUT_RETRY_TICKS`.
- **A send interval.** Each admitted connection is sent at most one state datagram every
  `1 / SendBudget::packets_per_second` of the instants given, and one only when a frame
  was gathered since its last: a state datagram's tick is the tick of the frame given
  last, and a client stages none whose tick is not after the newest it staged. What did
  not fit, and what was lost, goes in a later tick's datagram by its priority. A server
  that does not tick sends no state datagram, and the idle receipt keeps its connections
  (`IDLE_RECEIPT_MILLIS`).
- **What ends a connection.** A full frame that does not fit a message ends it with
  `JoinEnded`. A receipt that names a message never begun, and a sender past
  `MAX_UNREPORTED_BYTES`, end it with `Protocol`.
- `pack` serves connections in ascending `ConnectionId` order and keeps every map by key,
  so its output is a function of its inputs, their order and the instants.

### The client end

- **Events.** `Connected`, then `Accepted`, then frames, then `Ended`, which is last. A
  dial the server refuses yields `Ended(Ended::Transport(Refused(..)))` alone.
- **A resync.** `ClientSession::resync` reaches the receiver at the network half's next
  pass. Frames staged before that are still reported and are ordinary frames; the first
  full frame reported after the call answers it.
- **Leaving.** `ClientSession::leave`, and dropping the session half, send
  `EndReason::Left` and close the end.
- **The receiver** is stated below. The network half gives it each message the channel
  hands on and each state datagram that parses, and reports what it took.

### The receiver

It keeps `crates/net-host/README.md`'s "Handles and packets" and "The interpolation
buffer", which `crates/net-host/tests` runs a model of. What this crate adds:

- It stages nothing from its creation, and from `request_full`, until a full frame
  arrives. A full frame clears the handle mirror and releases every slot, then is staged
  as one frame; reliable content stamped at or before its tick is dropped, being in it.
- A region's change, a stamped failure and a time scale are *pending* from the return of
  `Receiver::message`, in arrival order. A state datagram of tick `T` that is staged
  takes with it every pending entry stamped at or before `T`: changes into
  `StagedFrame::regions`, each `Relevant` with its stamp; failures into
  `StagedFrame::failures`; the last time scale into `StagedFrame::time_scale`. If that
  would put two changes of one region in one frame, the changes before the second are
  staged alone, at `T`, and the datagram is dropped and counted `split`.
- A state datagram is staged only if its tick is after the newest staged and every entry
  keeps the handle rules. Only a staged datagram is acknowledged.
- A spawn of an entity the receiving player has not claimed is given a slot, and a spawn
  is never staged with `slot: None` for want of one: `Receiver::state` fails and the
  connection ends (`MAX_ENTITIES_PER_CLIENT`; the project review's finding 20).
- A tombstone by key is staged in every case and does to the mirror and the released
  handles what `crates/net-host/README.md` states.
- A quantised transform is staged as the component's exact bytes, with the region's
  origin added, and pushed to the entity's slot as a `ReceivedState`, with the phase the
  `PhaseForm` reads from the same entity's phase component as last received.

### What each error does to a connection

| What happens | At | What it does |
|---|---|---|
| A datagram does not parse, or is of a kind its direction does not carry | either network half | Dropped whole and counted; changes nothing; not acknowledged |
| A state datagram breaks a handle rule, or its tick is not after the newest staged | the receiver | Dropped whole and counted; not acknowledged |
| An input datagram or a receipt arrives while its connection has the cap waiting | the server's network half | Dropped and counted, as one lost on the link |
| A fragment the channel refuses; a message partial past `PARTIAL_MESSAGE_SECONDS`; a message that does not expand or parse; a receipt for a message never begun; a sender past `MAX_UNREPORTED_BYTES` | either end | The end sends `EndReason::Protocol` `CLOSE_REPEATS` times, calls `disconnect` and reports `Ended::Local(Protocol)` |
| A spawn with no slot; a full frame nobody asked for | the client | The same |
| A full frame that does not fit a message | the packer | The same, with `EndReason::JoinEnded` |
| `ServerSession::end`; `admit` of a player another connection holds; `shutdown`; `ClientSession::leave` | the caller | The same, with the reason given, `SeatTaken`, `Left`, `Left` |
| An end datagram arrives | either network half | The end calls `disconnect` and reports `Ended::Peer(reason)` |
| The transport reports `Disconnected` and no end datagram was heard | either network half | Reported `Ended::Transport(reason)` |
| The transport's `send` fails | either network half | Counted; the transport reports a connection that is over by itself |

A connection's end is reported once, by `ServerEvent::Disconnected` or `ClientEvent::Ended`,
and is the last event that names it.

## Not in this crate yet

- A digest in place of an overlay, the client's overlay cache and `OverlayRequest`: no lane
  of milestone 4 builds them (decision 5.2). Kind `0x23` and overlay tag `2` are reserved.
- The repeat of a region's document inside a full frame's spawns: D200's probe found it
  makes the compressed frame larger, so a full frame carries each entity once, as a spawn.
- A wake for the network thread: it learns of what was handed to its half within
  `MAX_WAIT`. A buffer pool for datagrams: each is allocated by the packer and freed by
  the network half.
- State datagrams that carry the header alone while a client's full frame is in flight.
  The packer packs for such a client as for any, and the client drops what it is sent
  until the frame is staged.
- Per-region dirty lists shared by co-located clients (architecture section 9.3) are the
  packer's own structure and show in no signature.
- Lag compensation's tick the client saw: a field of `PlayerInput`'s next schema
  (`crates/input/README.md`).
- An encrypted transport: decision 5.7 names what it is owed, above.

## Proof

The facade owes only what compiles: the static assertions at the foot of `src/lib.rs`
(every type that changes threads is `Send`, the dialer and the schema are `Sync`, and
`NetworkHalf` admits the two network halves alone), and `tests/consumers.rs`. The rules of
the packer and the receiver are proved now, over models, in `crates/net-host/tests`; each
lane above owes the proofs the plan's table names for it, over what it builds.
